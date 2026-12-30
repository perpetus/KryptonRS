//! Per-popup WinAppSDK system backdrop host without XAML or child HWNDs.
//!
//! Implements `Microsoft.UI.Composition.ICompositionSupportsSystemBackdrop` so
//! WinAppSDK 2.7's `DesktopAcrylicController` and `MicaController` deliver a
//! `Windows.UI.Composition.CompositionBrush` directly to our callback.
//!
//! When the controller delivers a brush in `SetSystemBackdrop`, we obtain the
//! brush's own `Windows.UI.Composition.Compositor` via `brush.Compositor()` and
//! create the bottom-most `DesktopWindowTarget(hwnd, false)`, `SpriteVisual`,
//! and `RectangleClip` (`Popup.cpp:1970-1982`) on that **same** `Compositor`,
//! beneath GPUI's `topmost = true` DirectComposition swap chain.
//!
//! Every COM/WinRT callback here is strictly infallible: panics are caught,
//! errors are logged once with the failing call and HRESULT, that window's
//! backdrop state is released, and the session falls back to Solid.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{App, Rgba, Window};
use kr_ui::Appearance;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush as SysCompositionBrush, Compositor, RectangleClip, SpriteVisual,
};
use windows::UI::ViewManagement::UISettings;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor};
use windows::core::{BOOL, EventRevoker, HRESULT, Interface as _};

use super::bindings::{
    Color, CompositionBrush as BoundCompositionBrush, DesktopAcrylicController, DesktopAcrylicKind,
    ICompositionSupportsSystemBackdrop, MicaController, MicaKind, SystemBackdropConfiguration,
    SystemBackdropState, SystemBackdropTheme,
};
use super::{
    BackdropFrost, BackdropMaterial, BackdropTint, PopupBackdropConfig, PopupContentRect,
    popup_glass::PopupGlass, runtime,
};

#[derive(Clone, Copy, Debug, Default)]
struct ClipRectSnapshot {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    radius: f32,
}

struct AppliedGeometry {
    visual_offset_px: (f32, f32),
    visual_size_px: (f32, f32),
    clip_snapshot: ClipRectSnapshot,
}

struct CreatedCompositionHost {
    host: CompositionHost,
    geometry: AppliedGeometry,
}

struct WinRtCallError {
    step: &'static str,
    error: windows_core::Error,
}

impl WinRtCallError {
    fn new(step: &'static str, error: windows_core::Error) -> Self {
        Self { step, error }
    }
}

pub(super) struct CompositionHost {
    compositor: Compositor,
    target: DesktopWindowTarget,
    pub(super) visual: SpriteVisual,
    clip: RectangleClip,
}

impl CompositionHost {
    fn close(self) {
        drop(self.visual.SetBrush(None));
        drop(self.visual.SetClip(None));
        drop(self.target.SetRoot(None));
        drop(self.clip.Close());
        drop(self.visual.Close());
        drop(self.target.Close());
    }
}

pub(super) struct TargetState {
    pub(super) hwnd_raw: isize,
    pub(super) content_rect: PopupContentRect,
    pub(super) corner_radius_dip: f32,
    border_thickness_dip: f32,
    /// Glass covers the card up to its edge, border included.
    pub(super) glass: bool,
    pub(super) scale_factor: f32,
    opacity: f32,
    pub(super) host: Option<CompositionHost>,
    brush: Option<BoundCompositionBrush>,
    brush_applied: bool,
    attached_at: Instant,
    brush_applied_at: Option<Instant>,
    root_set: bool,
    visual_size_px: (f32, f32),
    pub(super) visual_offset_px: (f32, f32),
    clip_snapshot: ClipRectSnapshot,
    closed: bool,
    failed: bool,
}

impl TargetState {
    fn release_host(&mut self) {
        self.brush = None;
        self.brush_applied = false;
        self.brush_applied_at = None;
        self.root_set = false;
        self.visual_size_px = (0.0, 0.0);
        self.visual_offset_px = (0.0, 0.0);
        self.clip_snapshot = ClipRectSnapshot::default();
        if let Some(host) = self.host.take() {
            host.close();
        }
    }

    fn clip_inset_dip(&self) -> f32 {
        if self.glass {
            0.0
        } else {
            self.border_thickness_dip
        }
    }

    pub(super) fn apply_geometry_if_hosted(&mut self) {
        let Some(host) = &self.host else {
            return;
        };
        let applied = apply_geometry_to_host(
            host,
            self.content_rect,
            self.corner_radius_dip,
            self.clip_inset_dip(),
            self.scale_factor,
        );
        self.visual_offset_px = applied.visual_offset_px;
        self.visual_size_px = applied.visual_size_px;
        self.clip_snapshot = applied.clip_snapshot;
    }
}

/// Custom `ICompositionSupportsSystemBackdrop` target forwarding WinAppSDK's
/// `Windows.UI.Composition.CompositionBrush` onto a `SpriteVisual` created on
/// that brush's own `Compositor`.
#[expect(
    clippy::inline_always,
    reason = "windows_core::implement generates #[inline(always)] bridge methods"
)]
mod target_impl {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Instant;

    use windows::UI::Composition::CompositionBrush as SysCompositionBrush;
    use windows::core::Interface as _;

    use super::super::bindings::{
        CompositionBrush as BoundCompositionBrush, ICompositionSupportsSystemBackdrop,
        ICompositionSupportsSystemBackdrop_Impl,
    };
    use super::super::runtime;
    use super::{TargetState, apply_brush_on_own_compositor};

    #[windows::core::implement(ICompositionSupportsSystemBackdrop)]
    pub(super) struct SpriteBackdropTarget {
        pub(super) state: Arc<Mutex<TargetState>>,
    }

    impl ICompositionSupportsSystemBackdrop_Impl for SpriteBackdropTarget_Impl {
        fn SystemBackdrop(&self) -> windows_core::Result<BoundCompositionBrush> {
            let result = catch_unwind(AssertUnwindSafe(|| {
                self.state
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .brush
                    .clone()
            }));
            match result {
                Ok(Some(brush)) => Ok(brush),
                Ok(None) => {
                    // `Error::empty()` maps to `HRESULT(0)` (`S_OK`) with a null out-pointer
                    // in `ICompositionSupportsSystemBackdrop_Vtbl::SystemBackdrop`.
                    Err(windows_core::Error::empty())
                }
                Err(_) => {
                    if let Ok(mut guard) = self.state.lock() {
                        guard.failed = true;
                        guard.release_host();
                    }
                    runtime::trip_session_fallback_solid(
                        "panic inside SpriteBackdropTarget::SystemBackdrop",
                    );
                    Err(windows_core::Error::empty())
                }
            }
        }

        fn SetSystemBackdrop(
            &self,
            value: windows_core::Ref<BoundCompositionBrush>,
        ) -> windows_core::Result<()> {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let cloned = value.as_ref().cloned();
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                if state.closed || state.failed || runtime::is_session_fallback_solid() {
                    state.release_host();
                    return;
                }

                let was_applied = state.brush_applied;
                if let Some(brush) = cloned {
                    let raw = brush.as_raw();
                    // SAFETY: `BoundCompositionBrush` and `SysCompositionBrush` are
                    // projections of the identical WinRT runtime class
                    // `Windows.UI.Composition.CompositionBrush` (same IID and ABI).
                    let sys_brush = unsafe { SysCompositionBrush::from_raw_borrowed(&raw) };
                    let Some(sys_brush) = sys_brush else {
                        state.failed = true;
                        state.release_host();
                        drop(state);
                        runtime::trip_session_fallback_solid(
                            "SpriteBackdropTarget::SetSystemBackdrop received null non-empty brush",
                        );
                        return;
                    };

                    if let Err(err) = apply_brush_on_own_compositor(&mut state, sys_brush) {
                        // A target failure belongs to this popup's window (for
                        // example a composition slot already taken), so only
                        // this surface falls back to its solid fill.
                        state.failed = true;
                        state.release_host();
                        drop(state);
                        log::error!(
                            "winappsdk: SpriteBackdropTarget::SetSystemBackdrop -> {} failed with HRESULT 0x{:08x} ({}); this popup falls back to Solid",
                            err.step,
                            err.error.code().0.cast_unsigned(),
                            err.error
                        );
                        crate::system_theme::notify_backdrop_state_changed();
                        return;
                    }

                    state.brush = Some(brush);
                    state.brush_applied = true;
                    state.brush_applied_at.get_or_insert_with(Instant::now);
                    let became_active = !was_applied;
                    drop(state);
                    if became_active {
                        crate::system_theme::notify_backdrop_state_changed();
                    }
                } else {
                    state.brush = None;
                    state.brush_applied = false;
                    if let Some(host) = &state.host
                        && let Err(error) = host.visual.SetBrush(None)
                    {
                        log::warn!(
                            "winappsdk: SpriteVisual::SetBrush(None) failed with HRESULT 0x{:08x} ({error})",
                            error.code().0.cast_unsigned()
                        );
                    }
                    drop(state);
                    if was_applied {
                        crate::system_theme::notify_backdrop_state_changed();
                    }
                }
            }));

            if outcome.is_err() {
                if let Ok(mut state) = self.state.lock() {
                    state.failed = true;
                    state.release_host();
                }
                runtime::trip_session_fallback_solid(
                    "panic inside SpriteBackdropTarget::SetSystemBackdrop",
                );
            }

            // Always return `S_OK` to WinAppSDK / `Windows.System.DispatcherQueue` so a
            // queued backdrop callback never triggers `RoFailFastWithErrorContextInternal2`.
            Ok(())
        }
    }
}

use target_impl::SpriteBackdropTarget;

fn apply_brush_on_own_compositor(
    state: &mut TargetState,
    sys_brush: &SysCompositionBrush,
) -> Result<(), WinRtCallError> {
    let brush_compositor = sys_brush
        .Compositor()
        .map_err(|e| WinRtCallError::new("CompositionBrush::Compositor", e))?;

    let needs_host = state
        .host
        .as_ref()
        .is_none_or(|host| host.compositor != brush_compositor);
    if needs_host {
        if let Some(old) = state.host.take() {
            old.close();
        }
        state.root_set = false;
        let hwnd = HWND(state.hwnd_raw as *mut c_void);
        let created = create_composition_host(
            &brush_compositor,
            hwnd,
            state.content_rect,
            state.corner_radius_dip,
            state.clip_inset_dip(),
            state.scale_factor,
        )?;
        state.host = Some(created.host);
        state.root_set = true;
        state.visual_offset_px = created.geometry.visual_offset_px;
        state.visual_size_px = created.geometry.visual_size_px;
        state.clip_snapshot = created.geometry.clip_snapshot;
    }

    if let Some(host) = &state.host {
        if needs_host {
            host.visual
                .SetOpacity(state.opacity)
                .map_err(|e| WinRtCallError::new("SpriteVisual::SetOpacity", e))?;
        }
        host.visual
            .SetBrush(sys_brush)
            .map_err(|e| WinRtCallError::new("SpriteVisual::SetBrush", e))?;
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct BackdropSurfaceHandle {
    inner: Rc<RefCell<BackdropSurfaceInner>>,
}

impl BackdropSurfaceHandle {
    pub(super) fn attach_exit(
        &self,
        raw_hwnd: isize,
    ) -> windows::core::Result<Option<Box<dyn gpui::PopupExitBackdrop>>> {
        let (source, visual) = {
            let inner = self.inner.borrow();
            let state = inner
                .target_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(host) = state.host.as_ref().filter(|_| state.brush_applied) else {
                return Ok(None);
            };
            let handles = (host.target.clone(), host.visual.clone());
            drop(state);
            drop(inner);
            handles
        };
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let _host_backdrop = configure_dwm_popup_chrome(hwnd);
        let lease = super::backdrop_motion::ExitBackdrop::attach(hwnd, source, visual)?;
        Ok(Some(Box::new(lease)))
    }

    pub(super) fn motion_target(&self) -> Option<super::backdrop_motion::Target> {
        let inner = self.inner.borrow();
        let state = inner
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let host = state.host.as_ref()?;
        state.brush_applied.then(|| super::backdrop_motion::Target {
            visual: host.visual.clone(),
            origin: state.visual_offset_px,
            dpi: state.scale_factor,
        })
    }

    pub(crate) fn is_backdrop_active(&self) -> bool {
        self.inner.borrow().is_backdrop_active()
    }

    pub(crate) fn expects_backdrop(&self, cx: &App) -> bool {
        self.inner.borrow().expects_backdrop(cx)
    }

    pub(crate) fn set_content_rect(&self, rect: PopupContentRect, scale_factor: f32) {
        let inner = self.inner.borrow();
        inner.set_content_rect(rect, scale_factor);
        inner.place_glass();
    }

    /// Not for popups, whose entrance has the visual's opacity.
    pub(super) fn set_opacity(&self, opacity: f32) {
        let inner = self.inner.borrow();
        let mut state = inner
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.opacity.to_bits() == opacity.to_bits() {
            return;
        }
        state.opacity = opacity;
        if let Some(host) = &state.host {
            drop(host.visual.SetOpacity(opacity));
        }
    }

    pub(crate) fn set_config(&self, config: PopupBackdropConfig, cx: &mut App) {
        let needs_runtime = config.material.uses_winappsdk()
            && !kr_ui::theme_for_window(self.inner.borrow().theme_owner, cx)
                .system
                .high_contrast
            && !runtime::is_session_fallback_solid();
        let ready = if needs_runtime {
            runtime::ensure_dispatcher_ready(cx)
        } else {
            false
        };
        let mut inner = self.inner.borrow_mut();
        inner.set_config(config, ready, cx);
        inner.sync_glass(cx);
    }

    pub(crate) fn close(&self) {
        self.inner.borrow_mut().close_inner();
    }

    pub(crate) fn set_on_change(&self, callback: impl Fn(&mut App) + 'static) {
        self.inner.borrow_mut().on_change = Some(BackdropChangeCallback(Rc::new(callback)));
    }

    pub(crate) fn brush_applied_elapsed_from(&self, since: Instant) -> Option<f64> {
        let inner = self.inner.borrow();
        let state = inner
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state
            .brush_applied_at
            .map(|applied| applied.saturating_duration_since(since).as_secs_f64() * 1000.0)
    }
}

enum ActiveController {
    Acrylic {
        controller: DesktopAcrylicController,
        _state_revoker: Option<EventRevoker>,
    },
    Mica {
        controller: MicaController,
        _state_revoker: Option<EventRevoker>,
    },
}

impl ActiveController {
    fn state(&self) -> windows_core::Result<SystemBackdropState> {
        match self {
            Self::Acrylic { controller, .. } => controller.State(),
            Self::Mica { controller, .. } => controller.State(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct BackdropChangeCallback(Rc<dyn Fn(&mut App)>);

impl BackdropChangeCallback {
    pub(crate) fn invoke(&self, cx: &mut App) {
        (self.0)(cx);
    }
}

pub(crate) struct BackdropSurfaceInner {
    pub(crate) theme_owner: Option<gpui::EntityId>,
    pub(super) config: PopupBackdropConfig,
    pub(super) target_state: Arc<Mutex<TargetState>>,
    pub(super) glass: Option<PopupGlass>,
    backdrop_target: ICompositionSupportsSystemBackdrop,
    configuration: Option<SystemBackdropConfiguration>,
    controller: Option<ActiveController>,
    use_host_backdrop_hr: HRESULT,
    attached_at: Instant,
    logged_attach_diag: bool,
    logged_missing_brush: bool,
    on_change: Option<BackdropChangeCallback>,
    closed: bool,
}

impl BackdropSurfaceInner {
    /// True only when a live controller is attached and `SetSystemBackdrop`
    /// has applied a brush onto a non-zero-sized `SpriteVisual` under a rooted
    /// `DesktopWindowTarget`.
    pub(crate) fn is_backdrop_active(&self) -> bool {
        if self.closed || self.controller.is_none() || runtime::is_session_fallback_solid() {
            return false;
        }
        let state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.brush_applied
            && state.root_set
            && state.visual_size_px.0 > 0.0
            && state.visual_size_px.1 > 0.0
            && !state.failed
            && !state.closed
    }

    /// True only when a WinAppSDK backdrop brush has actually been applied onto
    /// a live target and the controller reports `Active` (not `Fallback`,
    /// `HighContrast`, Solid, target failure, or session fallback). Until then
    /// popups keep their solid `theme.menu.background`.
    pub(crate) fn expects_backdrop(&self, cx: &App) -> bool {
        self.needs_runtime_for_current_theme(cx)
            && self.is_backdrop_active()
            && self.controller.as_ref().is_some_and(|controller| {
                matches!(controller.state(), Ok(SystemBackdropState::Active))
            })
    }

    pub(crate) fn has_target_failed(&self) -> bool {
        self.target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .failed
    }

    pub(crate) fn needs_runtime_for_current_theme(&self, cx: &App) -> bool {
        !self.closed
            && !runtime::is_session_fallback_solid()
            && !self.has_target_failed()
            && self.config.material.uses_winappsdk()
            && !kr_ui::theme_for_window(self.theme_owner, cx)
                .system
                .high_contrast
    }

    pub(crate) fn on_change_callback(&self) -> Option<BackdropChangeCallback> {
        self.on_change.clone()
    }

    pub(crate) fn emit_pending_applied_diagnostics(&mut self) {
        if self.logged_attach_diag || !self.is_backdrop_active() {
            return;
        }
        let Some(configuration) = &self.configuration else {
            return;
        };
        self.logged_attach_diag = true;
        self.log_applied_diagnostics(configuration);
    }

    pub(crate) fn release_after_failure(&mut self) {
        self.detach_controller("failure");
        let mut state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.release_host();
    }

    pub(crate) fn close_inner(&mut self) {
        if self.closed {
            return;
        }
        self.log_missing_brush_if_delayed("close");
        self.closed = true;
        self.glass = None;
        {
            let mut state = self
                .target_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.closed = true;
        }
        self.detach_controller("close");
        self.configuration = None;
        self.on_change = None;
        let mut state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.release_host();
    }

    fn detach_controller(&mut self, event: &str) {
        self.glass = None;
        self.log_missing_brush_if_delayed(event);
        if let Some(controller) = self.controller.take() {
            match controller {
                ActiveController::Acrylic { controller, .. } => {
                    drop(controller.RemoveAllSystemBackdropTargets());
                    drop(controller.Close());
                }
                ActiveController::Mica { controller, .. } => {
                    drop(controller.RemoveAllSystemBackdropTargets());
                    drop(controller.Close());
                }
            }
        }
        let mut state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.brush = None;
        state.brush_applied = false;
        state.brush_applied_at = None;
        if let Some(host) = &state.host {
            drop(host.visual.SetBrush(None));
        }
    }

    fn set_config(&mut self, config: PopupBackdropConfig, dispatcher_ready: bool, cx: &App) {
        if self.closed {
            return;
        }
        let material_changed = self.config.material != config.material;
        let clip_changed = (self.config.corner_radius_dip - config.corner_radius_dip).abs()
            > f32::EPSILON
            || (self.config.border_thickness_dip - config.border_thickness_dip).abs()
                > f32::EPSILON;
        self.config = config;

        {
            let mut state = self
                .target_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.corner_radius_dip = config.corner_radius_dip;
            state.border_thickness_dip = config.border_thickness_dip;
            if clip_changed {
                state.apply_geometry_if_hosted();
            }
        }

        if material_changed {
            self.detach_controller("material-change");
            self.attached_at = Instant::now();
            self.logged_attach_diag = false;
            self.logged_missing_brush = false;
            let mut state = self
                .target_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.attached_at = self.attached_at;
        }
        self.sync_theme(dispatcher_ready, cx);
    }

    fn set_content_rect(&self, rect: PopupContentRect, scale_factor: f32) {
        if self.closed {
            return;
        }
        let mut state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.content_rect == rect && (state.scale_factor - scale_factor).abs() <= f32::EPSILON {
            return;
        }
        state.content_rect = rect;
        state.scale_factor = scale_factor;
        state.apply_geometry_if_hosted();
    }

    pub(crate) fn sync_theme(&mut self, dispatcher_ready: bool, cx: &App) {
        if self.closed {
            return;
        }
        let theme = kr_ui::theme_for_window(self.theme_owner, cx);
        let is_dark = theme.appearance == Appearance::Dark;
        let high_contrast = theme.system.high_contrast;

        // KryptonUI rule (`native_theme.cpp:125-127`): High Contrast forces Solid.
        let Some(winappsdk_material) = WinAppSdkMaterial::from_backdrop(self.config.material)
        else {
            self.detach_controller("theme-sync");
            return;
        };
        if high_contrast
            || !dispatcher_ready
            || runtime::is_session_fallback_solid()
            || self.has_target_failed()
        {
            self.detach_controller("theme-sync");
            return;
        }

        let configuration = match &self.configuration {
            Some(cfg) => cfg.clone(),
            None => match SystemBackdropConfiguration::new() {
                Ok(cfg) => {
                    drop(cfg.SetIsInputActive(true));
                    self.configuration = Some(cfg.clone());
                    cfg
                }
                Err(error) => {
                    runtime::trip_session_fallback_solid(&format!(
                        "SystemBackdropConfiguration::new failed with HRESULT 0x{:08x} ({error})",
                        error.code().0.cast_unsigned()
                    ));
                    return;
                }
            },
        };

        let backdrop_theme = if is_dark {
            SystemBackdropTheme::Dark
        } else {
            SystemBackdropTheme::Light
        };
        drop(configuration.SetIsInputActive(true));
        drop(configuration.SetTheme(backdrop_theme));
        drop(configuration.SetIsHighContrast(false));
        let hc_bg = theme.system.background.map(rgba_to_winrt_color);
        drop(configuration.SetHighContrastBackgroundColor(hc_bg));

        if self.controller.is_none() {
            match attach_controller(
                winappsdk_material,
                self.config,
                &self.backdrop_target,
                &configuration,
                is_dark,
            ) {
                Ok(controller) => {
                    self.controller = Some(controller);
                    self.emit_pending_applied_diagnostics();
                }
                Err(err) => {
                    self.release_after_failure();
                    runtime::trip_session_fallback_solid(&format!(
                        "attach_controller({:?}) -> {} failed with HRESULT 0x{:08x} ({})",
                        self.config.material,
                        err.step,
                        err.error.code().0.cast_unsigned(),
                        err.error
                    ));
                }
            }
        } else if let Some(controller) = &self.controller {
            match (controller, self.config.tint) {
                (ActiveController::Acrylic { controller, .. }, Some(tint)) => {
                    apply_acrylic_tint(controller, tint);
                }
                (ActiveController::Acrylic { controller, .. }, None) => {
                    apply_acrylic_frost(controller, self.config.frost, is_dark, true);
                }
                (ActiveController::Mica { controller, .. }, Some(tint)) => {
                    apply_mica_tint(controller, tint);
                }
                (ActiveController::Mica { .. }, None) => {}
            }
        }
    }

    fn log_applied_diagnostics(&self, configuration: &SystemBackdropConfiguration) {
        let (brush_received, root_set, size_px, offset_px, clip, attach_to_brush_ms) = {
            let state = self
                .target_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let elapsed_ms = state.brush_applied_at.map_or(0.0, |applied| {
                applied
                    .saturating_duration_since(state.attached_at)
                    .as_secs_f64()
                    * 1000.0
            });
            (
                state.brush_applied,
                state.root_set,
                state.visual_size_px,
                state.visual_offset_px,
                state.clip_snapshot,
                elapsed_ms,
            )
        };
        let controller_state = self
            .controller
            .as_ref()
            .map_or_else(|| "None".to_owned(), |c| format_backdrop_state(c.state()));
        let is_input_active = configuration.IsInputActive().ok();
        let advanced_effects = query_advanced_effects_enabled();
        log::info!(
            "winappsdk: popup backdrop applied (material={:?}, brush_received={}, root_set={}, \
             visual_size={:.0}x{:.0}, visual_offset=({:.0},{:.0}), \
             clip=[{:.1},{:.1},{:.1},{:.1}] r={:.1}, state={}, is_input_active={:?}, \
             advanced_effects_enabled={:?}, use_host_backdrop_hr=0x{:08x}, \
             attach_to_brush_ms={:.2})",
            self.config.material,
            brush_received,
            root_set,
            size_px.0,
            size_px.1,
            offset_px.0,
            offset_px.1,
            clip.left,
            clip.top,
            clip.right,
            clip.bottom,
            clip.radius,
            controller_state,
            is_input_active,
            advanced_effects,
            self.use_host_backdrop_hr.0.cast_unsigned(),
            attach_to_brush_ms,
        );
    }

    fn log_missing_brush_if_delayed(&mut self, event: &str) {
        if self.logged_attach_diag
            || self.logged_missing_brush
            || !self.config.material.uses_winappsdk()
            || self.controller.is_none()
            || self.is_backdrop_active()
        {
            return;
        }
        let elapsed = self.attached_at.elapsed();
        if elapsed < Duration::from_secs(1) {
            return;
        }
        self.logged_missing_brush = true;
        let controller_state = self
            .controller
            .as_ref()
            .map_or_else(|| "None".to_owned(), |c| format_backdrop_state(c.state()));
        let is_input_active = self
            .configuration
            .as_ref()
            .and_then(|cfg| cfg.IsInputActive().ok());
        let advanced_effects = query_advanced_effects_enabled();
        log::warn!(
            "winappsdk: popup backdrop brush still missing after {:.2} ms at {event} \
             (material={:?}, state={}, is_input_active={:?}, advanced_effects_enabled={:?}, \
             use_host_backdrop_hr=0x{:08x})",
            elapsed.as_secs_f64() * 1000.0,
            self.config.material,
            controller_state,
            is_input_active,
            advanced_effects,
            self.use_host_backdrop_hr.0.cast_unsigned(),
        );
    }
}

pub(crate) fn attach(
    window: &Window,
    content_rect: PopupContentRect,
    config: PopupBackdropConfig,
    cx: &mut App,
) -> Option<BackdropSurfaceHandle> {
    if runtime::is_shut_down(cx) {
        return None;
    }
    let hwnd = extract_hwnd(window)?;
    let use_host_backdrop_hr = configure_dwm_popup_chrome(hwnd);

    let scale_factor = window.scale_factor();
    let dispatcher_ready = if config.material.uses_winappsdk()
        && !kr_ui::theme_for_window(window.context_entity(), cx)
            .system
            .high_contrast
        && !runtime::is_session_fallback_solid()
    {
        runtime::ensure_dispatcher_ready(cx)
    } else {
        false
    };

    let attached_at = Instant::now();
    let target_state = Arc::new(Mutex::new(TargetState {
        hwnd_raw: hwnd.0 as isize,
        content_rect,
        corner_radius_dip: config.corner_radius_dip,
        border_thickness_dip: config.border_thickness_dip,
        glass: false,
        scale_factor,
        opacity: 1.0,
        host: None,
        brush: None,
        brush_applied: false,
        attached_at,
        brush_applied_at: None,
        root_set: false,
        visual_size_px: (0.0, 0.0),
        visual_offset_px: (0.0, 0.0),
        clip_snapshot: ClipRectSnapshot::default(),
        closed: false,
        failed: false,
    }));
    let backdrop_target: ICompositionSupportsSystemBackdrop = SpriteBackdropTarget {
        state: target_state.clone(),
    }
    .into();

    let mut inner = BackdropSurfaceInner {
        theme_owner: window.context_entity(),
        config,
        target_state,
        glass: None,
        backdrop_target,
        configuration: None,
        controller: None,
        use_host_backdrop_hr,
        attached_at,
        logged_attach_diag: false,
        logged_missing_brush: false,
        on_change: None,
        closed: false,
    };
    inner.sync_theme(dispatcher_ready, cx);
    inner.sync_glass(cx);

    let rc = Rc::new(RefCell::new(inner));
    runtime::register_surface(&rc, cx);
    Some(BackdropSurfaceHandle { inner: rc })
}

fn create_composition_host(
    compositor: &Compositor,
    hwnd: HWND,
    content_rect: PopupContentRect,
    corner_radius_dip: f32,
    border_thickness_dip: f32,
    scale_factor: f32,
) -> Result<CreatedCompositionHost, WinRtCallError> {
    let interop: ICompositorDesktopInterop = compositor
        .cast()
        .map_err(|e| WinRtCallError::new("Compositor::cast::<ICompositorDesktopInterop>", e))?;
    // SAFETY: `hwnd` is a live HWND on this UI thread; `false`
    // binds to the bottom composition target slot beneath GPUI's `topmost = true`
    // DirectComposition swap chain.
    let target = unsafe {
        interop
            .CreateDesktopWindowTarget(hwnd, false)
            .map_err(|e| {
                WinRtCallError::new("ICompositorDesktopInterop::CreateDesktopWindowTarget", e)
            })?
    };

    let visual = compositor
        .CreateSpriteVisual()
        .map_err(|e| WinRtCallError::new("Compositor::CreateSpriteVisual", e))?;
    let clip = compositor
        .CreateRectangleClip()
        .map_err(|e| WinRtCallError::new("Compositor::CreateRectangleClip", e))?;

    let host = CompositionHost {
        compositor: compositor.clone(),
        target,
        visual,
        clip,
    };
    let geometry = apply_geometry_to_host(
        &host,
        content_rect,
        corner_radius_dip,
        border_thickness_dip,
        scale_factor,
    );
    host.visual
        .SetClip(&host.clip)
        .map_err(|e| WinRtCallError::new("SpriteVisual::SetClip", e))?;
    host.target
        .SetRoot(&host.visual)
        .map_err(|e| WinRtCallError::new("DesktopWindowTarget::SetRoot", e))?;

    Ok(CreatedCompositionHost { host, geometry })
}

fn apply_geometry_to_host(
    host: &CompositionHost,
    content_rect: PopupContentRect,
    corner_radius_dip: f32,
    border_thickness_dip: f32,
    scale_factor: f32,
) -> AppliedGeometry {
    let x = content_rect.x_px as f32;
    let y = content_rect.y_px as f32;
    let w = content_rect.width_px.max(1) as f32;
    let h = content_rect.height_px.max(1) as f32;
    drop(host.visual.SetOffset(Vector3 { x, y, z: 0.0 }));
    drop(host.visual.SetSize(Vector2 { x: w, y: h }));
    let clip_snapshot = update_rectangle_clip(
        &host.clip,
        w,
        h,
        corner_radius_dip,
        border_thickness_dip,
        scale_factor,
    );
    AppliedGeometry {
        visual_offset_px: (x, y),
        visual_size_px: (w, h),
        clip_snapshot,
    }
}

/// Applies WinUI's exact backdrop clip geometry
/// (`CPopup::ApplyRootRoundedCornerClipToSystemBackdrop` in `Popup.cpp:1970-1985`):
/// inset by `border_thickness` so translucent borders never double-blend over
/// Acrylic, with corner radius reduced by `border_thickness / 2` and clamped to
/// half the clipped bounds.
fn update_rectangle_clip(
    clip: &RectangleClip,
    width_px: f32,
    height_px: f32,
    corner_radius_dip: f32,
    border_thickness_dip: f32,
    scale_factor: f32,
) -> ClipRectSnapshot {
    let border_px = (border_thickness_dip.max(0.0) * scale_factor).min(width_px * 0.25);
    let left = border_px;
    let top = border_px;
    let right = (width_px - border_px).max(left);
    let bottom = (height_px - border_px).max(top);

    let clip_w = (right - left).max(0.0);
    let clip_h = (bottom - top).max(0.0);
    let inner_radius_dip = (corner_radius_dip - border_thickness_dip * 0.5).max(0.0);
    let radius_px = (inner_radius_dip * scale_factor)
        .min(clip_w * 0.5)
        .min(clip_h * 0.5);
    let corner = Vector2 {
        x: radius_px,
        y: radius_px,
    };

    drop(clip.SetLeft(left));
    drop(clip.SetTop(top));
    drop(clip.SetRight(right));
    drop(clip.SetBottom(bottom));
    drop(clip.SetTopLeftRadius(corner));
    drop(clip.SetTopRightRadius(corner));
    drop(clip.SetBottomRightRadius(corner));
    drop(clip.SetBottomLeftRadius(corner));

    ClipRectSnapshot {
        left,
        top,
        right,
        bottom,
        radius: radius_px,
    }
}

#[derive(Clone, Copy, Debug)]
enum WinAppSdkMaterial {
    AcrylicBase,
    AcrylicThin,
    MicaBase,
    MicaAlt,
}

impl WinAppSdkMaterial {
    fn from_backdrop(material: BackdropMaterial) -> Option<Self> {
        match material {
            BackdropMaterial::Solid => None,
            BackdropMaterial::AcrylicBase => Some(Self::AcrylicBase),
            BackdropMaterial::AcrylicThin => Some(Self::AcrylicThin),
            BackdropMaterial::MicaBase => Some(Self::MicaBase),
            BackdropMaterial::MicaAlt => Some(Self::MicaAlt),
        }
    }
}

fn attach_controller(
    material: WinAppSdkMaterial,
    config: PopupBackdropConfig,
    target: &ICompositionSupportsSystemBackdrop,
    configuration: &SystemBackdropConfiguration,
    is_dark: bool,
) -> Result<ActiveController, WinRtCallError> {
    match material {
        WinAppSdkMaterial::AcrylicBase | WinAppSdkMaterial::AcrylicThin => {
            if !DesktopAcrylicController::IsSupported().unwrap_or(false) {
                log::warn!("winappsdk: DesktopAcrylicController::IsSupported() returned false");
            }
            let controller = DesktopAcrylicController::new()
                .map_err(|e| WinRtCallError::new("DesktopAcrylicController::new", e))?;
            let kind = match material {
                WinAppSdkMaterial::AcrylicThin => DesktopAcrylicKind::Thin,
                WinAppSdkMaterial::AcrylicBase
                | WinAppSdkMaterial::MicaBase
                | WinAppSdkMaterial::MicaAlt => DesktopAcrylicKind::Base,
            };
            controller
                .SetKind(kind)
                .map_err(|e| WinRtCallError::new("DesktopAcrylicController::SetKind", e))?;
            let state_revoker = controller
                .StateChanged(move |sender, _| {
                    drop(catch_unwind(AssertUnwindSafe(|| {
                        let next = sender.as_ref().map_or_else(
                            || "None".to_owned(),
                            |ctrl| format_backdrop_state(ctrl.State()),
                        );
                        log::info!("winappsdk: {material:?} StateChanged -> {next}");
                        crate::system_theme::notify_backdrop_state_changed();
                    })));
                })
                .ok();
            controller
                .SetSystemBackdropConfiguration(configuration)
                .map_err(|e| {
                    WinRtCallError::new(
                        "DesktopAcrylicController::SetSystemBackdropConfiguration",
                        e,
                    )
                })?;
            let added = controller.AddSystemBackdropTarget(target).map_err(|e| {
                WinRtCallError::new("DesktopAcrylicController::AddSystemBackdropTarget", e)
            })?;
            if !added {
                log::warn!(
                    "winappsdk: DesktopAcrylicController::AddSystemBackdropTarget returned false"
                );
            }
            match config.tint {
                Some(tint) => apply_acrylic_tint(&controller, tint),
                None => apply_acrylic_frost(&controller, config.frost, is_dark, false),
            }
            Ok(ActiveController::Acrylic {
                controller,
                _state_revoker: state_revoker,
            })
        }
        WinAppSdkMaterial::MicaBase | WinAppSdkMaterial::MicaAlt => {
            if !MicaController::IsSupported().unwrap_or(false) {
                log::warn!("winappsdk: MicaController::IsSupported() returned false");
            }
            let controller =
                MicaController::new().map_err(|e| WinRtCallError::new("MicaController::new", e))?;
            let kind = match material {
                WinAppSdkMaterial::MicaAlt => MicaKind::BaseAlt,
                WinAppSdkMaterial::MicaBase
                | WinAppSdkMaterial::AcrylicBase
                | WinAppSdkMaterial::AcrylicThin => MicaKind::Base,
            };
            controller
                .SetKind(kind)
                .map_err(|e| WinRtCallError::new("MicaController::SetKind", e))?;
            let state_revoker = controller
                .StateChanged(move |sender, _| {
                    drop(catch_unwind(AssertUnwindSafe(|| {
                        let next = sender.as_ref().map_or_else(
                            || "None".to_owned(),
                            |ctrl| format_backdrop_state(ctrl.State()),
                        );
                        log::info!("winappsdk: {material:?} StateChanged -> {next}");
                        crate::system_theme::notify_backdrop_state_changed();
                    })));
                })
                .ok();
            controller
                .SetSystemBackdropConfiguration(configuration)
                .map_err(|e| {
                    WinRtCallError::new("MicaController::SetSystemBackdropConfiguration", e)
                })?;
            let added = controller
                .AddSystemBackdropTarget(target)
                .map_err(|e| WinRtCallError::new("MicaController::AddSystemBackdropTarget", e))?;
            if !added {
                log::warn!("winappsdk: MicaController::AddSystemBackdropTarget returned false");
            }
            if let Some(tint) = config.tint {
                apply_mica_tint(&controller, tint);
            }
            Ok(ActiveController::Mica {
                controller,
                _state_revoker: state_revoker,
            })
        }
    }
}

fn apply_acrylic_frost(
    acrylic: &DesktopAcrylicController,
    frost: Option<BackdropFrost>,
    is_dark: bool,
    reset_when_none: bool,
) {
    let Some(frost) = frost else {
        if reset_when_none {
            drop(acrylic.ResetProperties());
        }
        return;
    };
    drop(acrylic.SetTintOpacity(frost.tint_opacity));
    drop(acrylic.SetLuminosityOpacity(frost.luminosity_opacity));
    let tint_argb = if is_dark {
        frost.dark_argb
    } else {
        frost.light_argb
    };
    if let Some(argb) = tint_argb {
        let color = unpack_argb(argb);
        drop(acrylic.SetTintColor(color));
        drop(acrylic.SetFallbackColor(color));
    }
}

fn apply_acrylic_tint(controller: &DesktopAcrylicController, tint: BackdropTint) {
    let Some((opacity, color)) = tint_parts(tint) else {
        drop(controller.ResetProperties());
        return;
    };
    drop(controller.SetTintColor(color));
    drop(controller.SetTintOpacity(opacity));
    drop(controller.SetFallbackColor(unpack_argb(tint.fallback_argb)));
}

fn apply_mica_tint(controller: &MicaController, tint: BackdropTint) {
    let Some((opacity, color)) = tint_parts(tint) else {
        drop(controller.ResetProperties());
        return;
    };
    drop(controller.SetTintColor(color));
    drop(controller.SetTintOpacity(opacity));
    drop(controller.SetFallbackColor(unpack_argb(tint.fallback_argb)));
}

/// The tint's opacity and its colour without it, or `None` for no tint.
fn tint_parts(tint: BackdropTint) -> Option<(f32, Color)> {
    let color = unpack_argb(tint.argb);
    (color.A != 0).then(|| (f32::from(color.A) / 255.0, Color { A: 255, ..color }))
}

/// Configures DWM on the expanded popup HWND:
/// - `DWMWCP_DONOTROUND` + `DWMWA_COLOR_NONE` so DWM never adds its own corners
///   or border (the backdrop is clipped via `RectangleClip`, and the shadow is
///   pre-rendered per WinUI's `popup.md:294-310` & `popup-system-backdrop.md:201-216`).
/// - `DWMWA_USE_HOSTBACKDROPBRUSH = TRUE` so DWM exposes the desktop host
///   backdrop to `Windows.UI.Composition` `HostBackdropBrush` (used internally
///   by `DesktopAcrylicController` and `MicaController`) on this Win32 HWND.
/// - Leaves `DWMWA_NCRENDERING_POLICY` enabled (a borderless `WS_POPUP` has no
///   non-client frame or shadow, whereas `DWMNCRP_DISABLED` suppresses DWM
///   backdrop composition).
///
/// These belong to top-level windows. A material in a child window takes the
/// host backdrop from its root window, which keeps its own corners and border.
fn configure_dwm_popup_chrome(hwnd: HWND) -> HRESULT {
    // SAFETY: `hwnd` is a live window on this UI thread.
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_invalid() || root == hwnd {
        remove_dwm_corners(hwnd);
        expose_host_backdrop(hwnd)
    } else {
        expose_host_backdrop(root)
    }
}

fn remove_dwm_corners(hwnd: HWND) {
    let corner_pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
    let border_none = DWMWA_COLOR_NONE;
    let corner_pref_size = u32::try_from(size_of::<DWM_WINDOW_CORNER_PREFERENCE>()).unwrap_or(0);
    let border_none_size = u32::try_from(size_of::<u32>()).unwrap_or(0);

    // SAFETY: `hwnd` is a live top-level popup HWND; `corner_pref` is a valid
    // `DWM_WINDOW_CORNER_PREFERENCE` whose byte length matches `corner_pref_size`.
    let corner_result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner_pref).cast::<c_void>(),
            corner_pref_size,
        )
    };
    drop(corner_result);

    // SAFETY: `hwnd` is a live top-level popup HWND; `border_none` is a valid
    // `COLORREF` (`u32`) whose byte length matches `border_none_size`.
    let border_result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const border_none).cast::<c_void>(),
            border_none_size,
        )
    };
    drop(border_result);
}

fn expose_host_backdrop(hwnd: HWND) -> HRESULT {
    let use_host_backdrop = BOOL(1);
    let use_host_backdrop_size = u32::try_from(size_of::<BOOL>()).unwrap_or(0);
    // SAFETY: `hwnd` is a live top-level HWND; `use_host_backdrop` is a
    // valid Win32 `BOOL` whose byte length matches `use_host_backdrop_size`.
    let host_backdrop_result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const use_host_backdrop).cast::<c_void>(),
            use_host_backdrop_size,
        )
    };
    match host_backdrop_result {
        Ok(()) => HRESULT(0),
        Err(error) => error.code(),
    }
}

fn format_backdrop_state(state: windows_core::Result<SystemBackdropState>) -> String {
    match state {
        Ok(SystemBackdropState::Active) => "Active".to_owned(),
        Ok(SystemBackdropState::Fallback) => "Fallback".to_owned(),
        Ok(SystemBackdropState::HighContrast) => "HighContrast".to_owned(),
        Ok(other) => format!("Unknown({})", other.0),
        Err(error) => format!("Err(0x{:08x})", error.code().0.cast_unsigned()),
    }
}

fn query_advanced_effects_enabled() -> Option<bool> {
    crate::system_theme::advanced_effects_enabled().or_else(|| {
        UISettings::new()
            .ok()
            .and_then(|settings| settings.AdvancedEffectsEnabled().ok())
    })
}

fn extract_hwnd(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
        Some(HWND(win32.hwnd.get() as *mut c_void))
    } else {
        None
    }
}

fn unpack_argb(argb: u32) -> Color {
    let [a, r, g, b] = argb.to_be_bytes();
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "channel is clamped to [0.0, 1.0], scaled by 255.0, and rounded into 0..=255"
)]
fn unit_f32_to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgba_to_winrt_color(color: Rgba) -> Color {
    Color {
        A: unit_f32_to_u8(color.a),
        R: unit_f32_to_u8(color.r),
        G: unit_f32_to_u8(color.g),
        B: unit_f32_to_u8(color.b),
    }
}
