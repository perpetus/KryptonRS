//! WinAppSDK `AppWindowTitleBar` and `InputNonClientPointerSource` integration
//! for embedded browser frames (`native_titlebar.cpp`, `shell_view.cpp`).

#![expect(
    unsafe_code,
    reason = "DWM titlebar attributes, Win32 window properties, and DPI queries"
)]

use std::{
    cell::RefCell,
    ffi::c_void,
    mem::size_of,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{App, AsyncApp, Rgba, Task};
use kr_core::{
    core::{
        color::Color,
        geometry::{Point, Rect},
    },
    layout::{
        drag_regions::DragRegions, reveal_hover::native_caption_bands, shell_layout::ShellLayout,
        window_buttons::WindowButtonTargets,
    },
    metrics::look::ChromeMetrics,
    model::{
        layout::{TabLayout, ToolbarLayout},
        window::{CaptionSource, NativeTitleBarMetrics},
    },
    presentation::theme::present_theme,
};
use kr_platform_win::winappsdk::{
    CaptionButtonColorUpdate, CaptionColorRgba, CaptionRegionKind, NativeTitleBarBackend,
    RegionRectPx, TitleBarEvent, register_titlebar_cleanup,
};
use kr_shell::{ShellSession, theme_look};
use kr_ui::{
    Appearance, Palette,
    color::{argb, mix, opaque, rgba_to_u8},
    tokens::chrome::{CAPTION, Spacing, WINDOW_HANDLES},
};
use log::Level;
use windows::Win32::{
    Foundation::{COLORREF, HANDLE, HWND, RECT},
    Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DwmGetWindowAttribute, DwmSetWindowAttribute,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GW_CHILD, GW_HWNDNEXT, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetPropW, GetWindow,
            GetWindowLongW, GetWindowRect, IsWindow, RemovePropW, SetPropW,
            USER_DEFAULT_SCREEN_DPI, WINDOW_EX_STYLE, WINDOW_STYLE, WS_EX_LAYOUTRTL,
            WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
        },
    },
};
use windows::core::{BOOL, w};

use crate::{
    logging,
    platform::input::{
        frame_inside_resize_border, queue_hover_refresh_by_frame, set_frame_caption_buttons,
        set_sdk_move_size_by_frame,
    },
    registry::ShellId,
    shell::chrome::{on_caption_areas_due, on_caption_block_due},
    snapshot::ShellSnapshot,
};

/// In the order of [`WindowButtonTargets`].
const BUTTON_REGIONS: [CaptionRegionKind; 3] = [
    CaptionRegionKind::Minimize,
    CaptionRegionKind::Maximize,
    CaptionRegionKind::Close,
];

const NON_RUDE_PROP: &windows::core::PCWSTR = &w!("NonRudeHWND");
const SDK_CAPTION_CLASS: &str = "ReunionWindowingCaptionControls";
const SDK_INPUT_SINK_CLASS: &str = "InputNonClientPointerSource";

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppliedPalette {
    HighContrast,
    Custom {
        ink: CaptionColorRgba,
        hover: CaptionColorRgba,
        pressed: CaptionColorRgba,
        floor: Option<CaptionColorRgba>,
    },
}

/// How long after a panel opens or closes over the chrome the bars stop or
/// start moving the window. Windows takes milliseconds to change those areas,
/// which would hold back the panel's first picture.
const BLOCK_DELAY: Duration = Duration::from_millis(50);

/// How long the bars' areas may lag behind a drag that resizes the window or
/// the sidebar. Nothing can press them meanwhile, and they catch up as soon as
/// the drag ends.
const DRAG_DELAY: Duration = Duration::from_millis(250);

struct NativeTitleBarInner {
    parent: HWND,
    callback_alive: Arc<AtomicBool>,
    backend: Option<NativeTitleBarBackend>,
    non_rude_marker: Option<HANDLE>,
    previous_dark: Option<BOOL>,
    previous_border: Option<COLORREF>,
    applied_dark: Option<BOOL>,
    applied_border: Option<COLORREF>,
    applied_palette: Option<AppliedPalette>,
    scale: f32,
    measured: bool,
    caption_visible: bool,
    standard_metrics: NativeTitleBarMetrics,
    caption_regions: Vec<Rect>,
    passthrough_regions: Vec<Rect>,
    button_regions: WindowButtonTargets,
    passthrough_bounds: Vec<Rect>,
    caption_candidates: Vec<Rect>,
    caption_exclusions: Vec<Rect>,
    applied_caption: Vec<RegionRectPx>,
    applied_passthrough: Vec<RegionRectPx>,
    applied_buttons: [Vec<RegionRectPx>; 3],
    input_regions_verified: bool,
    /// Whether the areas in place leave the bars unable to move the window,
    /// because a panel is open over them.
    blocked: bool,
    /// The change of `blocked` that waits for [`BLOCK_DELAY`].
    block_change: Option<Task<()>>,
    /// Whether a drag is resizing the window or the sidebar.
    dragged: bool,
    /// The areas changed during that drag, and whether they need checking
    /// against the ones in place.
    missed_areas: Option<bool>,
    /// The areas catch up when this ends, if the drag hasn't by then.
    catch_up: Option<Task<()>>,
    region_pixels: Vec<RegionRectPx>,
    caption_partition: DragRegions,
    passthrough_partition: DragRegions,
    updating: bool,
    /// The revealed top strip has finished sliding in and its caption buttons
    /// are shown (`caption_reveal_ready_`, `shell_view.cpp:4330`).
    caption_reveal_ready: bool,
    /// The buttons wait for the toolbar reveal to settle before they show.
    awaiting_reveal: bool,
    caption_layout: Option<(TabLayout, ToolbarLayout)>,
    log_first_presented_sync: bool,
}

/// Manages the native Win11 caption controls (`AppWindowTitleBar`) and
/// non-client pointer passthrough (`InputNonClientPointerSource`) on the frame.
pub(crate) struct NativeTitleBar {
    inner: Rc<RefCell<NativeTitleBarInner>>,
}

impl NativeTitleBar {
    /// Initializes native caption customization for `frame` on this UI thread.
    ///
    /// On unsupported Windows versions or missing WinAppSDK runtime, logs once
    /// and returns a disabled `NativeTitleBar` so fallback chrome keeps working.
    pub(crate) fn open(id: ShellId, frame: HWND, cx: &mut App) -> Self {
        // SAFETY: Querying the calling UI thread ID has no preconditions.
        let ui_thread_id = unsafe { GetCurrentThreadId() };
        let callback_alive = Arc::new(AtomicBool::new(true));
        let event_alive = Arc::clone(&callback_alive);
        let frame_raw = frame.0 as isize;
        let on_event: Arc<dyn Fn(TitleBarEvent) + Send + Sync> = Arc::new(move |event| {
            // WinAppSDK delivers windowing and non-client input callbacks on
            // this UI thread; ignore late teardown notifications.
            // SAFETY: Querying the current thread ID has no preconditions.
            if unsafe { GetCurrentThreadId() } != ui_thread_id
                || !event_alive.load(Ordering::Acquire)
            {
                return;
            }
            let hwnd = HWND(frame_raw as *mut c_void);
            match event {
                TitleBarEvent::WindowChanged {
                    presenter,
                    size,
                    visibility,
                } => crate::shell::chrome::on_titlebar_window_changed(
                    id, presenter, size, visibility,
                ),
                TitleBarEvent::PointerChanged => queue_hover_refresh_by_frame(hwnd, id),
                TitleBarEvent::MoveSizeChanged(active) => {
                    set_sdk_move_size_by_frame(hwnd, id, active);
                }
            }
        });

        // SAFETY: `GetDpiForWindow` reads a live UI-thread frame HWND.
        let dpi = unsafe { GetDpiForWindow(frame) };
        let scale = if dpi == 0 {
            1.0
        } else {
            dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
        };

        let mut previous_dark = None;
        let mut dark = BOOL(0);
        // SAFETY: `dark` is a writable `BOOL` slot matching `DWMWA_USE_IMMERSIVE_DARK_MODE`.
        if unsafe {
            DwmGetWindowAttribute(
                frame,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw mut dark).cast(),
                u32::try_from(size_of::<BOOL>()).unwrap_or(4),
            )
        }
        .is_ok()
        {
            previous_dark = Some(dark);
        }

        let mut previous_border = None;
        let mut border = COLORREF(DWMWA_COLOR_DEFAULT);
        // SAFETY: `border` is a writable `COLORREF` slot matching `DWMWA_BORDER_COLOR`.
        if unsafe {
            DwmGetWindowAttribute(
                frame,
                DWMWA_BORDER_COLOR,
                (&raw mut border).cast(),
                u32::try_from(size_of::<COLORREF>()).unwrap_or(4),
            )
        }
        .is_ok()
        {
            previous_border = Some(border);
        }

        let measure_start = crate::stats::ui_stats_enabled().then(std::time::Instant::now);
        let backend = match NativeTitleBarBackend::open(frame_raw, on_event, cx) {
            Ok(backend) => Some(backend),
            Err(error) => {
                logging::write(
                    Level::Warn,
                    &format!("embed: native title bar customization unavailable: {error}"),
                );
                None
            }
        };
        if let Some(started) = measure_start {
            log::info!(
                "embed: titlebar open on {frame_raw:#x} took {:.2} ms, available={}",
                started.elapsed().as_secs_f64() * 1000.0,
                backend.is_some(),
            );
        }

        let mut inner = NativeTitleBarInner {
            parent: frame,
            callback_alive,
            backend,
            non_rude_marker: None,
            previous_dark,
            previous_border,
            applied_dark: previous_dark,
            applied_border: previous_border,
            applied_palette: None,
            scale,
            measured: false,
            caption_visible: true,
            standard_metrics: NativeTitleBarMetrics::default(),
            caption_regions: Vec::new(),
            passthrough_regions: Vec::new(),
            button_regions: WindowButtonTargets::default(),
            passthrough_bounds: Vec::new(),
            caption_candidates: Vec::new(),
            caption_exclusions: Vec::new(),
            applied_caption: Vec::new(),
            applied_passthrough: Vec::new(),
            applied_buttons: Default::default(),
            input_regions_verified: false,
            blocked: false,
            block_change: None,
            dragged: false,
            missed_areas: None,
            catch_up: None,
            region_pixels: Vec::new(),
            caption_partition: DragRegions::default(),
            passthrough_partition: DragRegions::default(),
            updating: false,
            caption_reveal_ready: false,
            awaiting_reveal: false,
            caption_layout: None,
            log_first_presented_sync: measure_start.is_some(),
        };
        if inner.backend.is_some() {
            inner.allow_host_fullscreen();
            let _ = inner.publish_metrics();
        }

        let inner = Rc::new(RefCell::new(inner));
        let weak = Rc::downgrade(&inner);
        register_titlebar_cleanup(
            Box::new(move || {
                if let Some(strong) = weak.upgrade()
                    && let Ok(mut guard) = strong.try_borrow_mut()
                {
                    guard.reset();
                }
            }),
            cx,
        );
        Self { inner }
    }

    #[must_use]
    pub(crate) fn enabled(&self) -> bool {
        self.inner
            .try_borrow()
            .is_ok_and(|inner| inner.backend.is_some())
    }

    #[must_use]
    pub(crate) fn caption_visible(&self) -> bool {
        self.inner
            .try_borrow()
            .is_ok_and(|inner| inner.backend.is_some() && inner.caption_visible)
    }

    #[must_use]
    pub(crate) fn metrics(&self) -> NativeTitleBarMetrics {
        self.inner.try_borrow().map_or_else(
            |_| NativeTitleBarMetrics::default(),
            |inner| inner.standard_metrics,
        )
    }

    /// Whether the caption buttons are waiting for the toolbar reveal to settle.
    #[must_use]
    pub(crate) fn awaiting_reveal(&self) -> bool {
        self.inner
            .try_borrow()
            .is_ok_and(|inner| inner.awaiting_reveal)
    }

    /// Follows a panel that opened or closed over the bars, shortly after it
    /// did, or at once before the window has shown.
    pub(crate) fn follow_block(&self, id: ShellId, snap: &ShellSnapshot, cx: &App) {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        if !snap.presented || snap.caption_blocked() == inner.blocked {
            inner.blocked = snap.caption_blocked();
            inner.block_change = None;
        } else if inner.block_change.is_none() {
            inner.block_change = Some(cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(BLOCK_DELAY).await;
                on_caption_block_due(id);
            }));
        }
    }

    /// The wait [`follow_block`](Self::follow_block) started is over.
    pub(crate) fn settle_block(&self, snap: &ShellSnapshot) {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.blocked = snap.caption_blocked();
            if let Some(change) = inner.block_change.take() {
                // This runs inside that task, which ends here by itself.
                change.detach();
            }
        }
    }

    /// Says whether a drag is resizing the window or the sidebar. Windows takes
    /// about a millisecond to change the bars' areas, which every step of the
    /// drag would pay for.
    pub(crate) fn set_dragged(&self, dragged: bool) {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.dragged = dragged;
        }
    }

    /// Whether a drag left the bars' areas behind.
    #[must_use]
    pub(crate) fn missed_areas(&self) -> bool {
        self.inner
            .try_borrow()
            .is_ok_and(|inner| inner.missed_areas.is_some())
    }

    /// Lets areas that a drag left behind catch up soon, however it ends.
    pub(crate) fn follow_drag(&self, id: ShellId, cx: &App) {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        if inner.missed_areas.is_none() {
            inner.catch_up = None;
        } else if inner.catch_up.is_none() {
            inner.catch_up = Some(cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor().timer(DRAG_DELAY).await;
                on_caption_areas_due(id);
            }));
        }
    }

    /// The wait [`follow_drag`](Self::follow_drag) started is over.
    pub(crate) fn settle_areas(&self) {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        if let Some(wait) = inner.catch_up.take() {
            // This runs inside that task, which ends here by itself.
            wait.detach();
        }
        if let Some(verify) = inner.missed_areas {
            let dragged = std::mem::replace(&mut inner.dragged, false);
            inner.apply_input_regions(verify);
            inner.dragged = dragged;
        }
    }

    /// Synchronizes scale, caption visibility, theme, and non-client regions
    /// from the latest shell snapshot, returning new metrics if they changed.
    ///
    /// `reveal_settled` says whether the toolbar reveal has finished sliding
    /// in. Only Sidebar's top strip and the compact horizontal toolbar show
    /// the buttons then, together with the bar, and hide them as soon as the
    /// bar starts to close (`shell_view.cpp:623-666, 4048-4061`).
    pub(crate) fn sync_from_shell(
        &self,
        snap: &ShellSnapshot,
        dark: bool,
        high_contrast: bool,
        floor_source: CaptionFloorSource,
        reveal_settled: bool,
    ) -> Option<NativeTitleBarMetrics> {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return None;
        };
        inner.backend.as_ref()?;
        let measure_start =
            (snap.presented && inner.log_first_presented_sync).then(std::time::Instant::now);
        let scale = if snap.window.scale_factor.is_finite() && snap.window.scale_factor > 0.0 {
            snap.window.scale_factor
        } else {
            1.0
        };
        let scale_changed = (inner.scale - scale).abs() > f32::EPSILON;
        if scale_changed {
            inner.scale = scale;
        }
        let fullscreen = snap.fullscreen();
        let layout = &snap.layout;
        let caption_bar = layout.toolbar_layout == ToolbarLayout::Single
            && !layout.caption_strip.is_empty()
            && !fullscreen
            && !layout.quick;
        let top_visible = layout.toolbar_visible || caption_bar;
        let sync_captions = caption_bar || (layout.horizontal_compact() && top_visible);
        let shape = (layout.tabs, layout.toolbar_layout);
        let layout_changed = inner
            .caption_layout
            .replace(shape)
            .is_some_and(|previous| previous != shape);
        let mut visibility_changed = false;
        // First-run setup covers the chrome, so its caption buttons stay up
        // whatever the layout beneath does.
        let setup = snap.onboarding.is_some();
        // Nothing here to show where the interface draws the buttons.
        let drawn = layout.native_titlebar.source == CaptionSource::Interface;
        if !sync_captions || setup || drawn {
            let revealed = !layout.caption_overlay || (snap.presented && layout.caption_visible);
            let want_visible = !fullscreen
                && !layout.quick
                && (setup || (revealed && !drawn && !snap.joined_captions()));
            visibility_changed = inner.set_caption_visible(want_visible);
        } else if !snap.presented || layout_changed || !inner.caption_reveal_ready {
            visibility_changed = inner.set_caption_visible(false);
        }
        if !sync_captions || !snap.presented || layout_changed || drawn {
            inner.caption_reveal_ready = false;
        }
        // `PlaceIsland`'s completion: the reveal has settled where the bar
        // stays, so the buttons appear with it.
        let completes = sync_captions
            && !drawn
            && !inner.caption_reveal_ready
            && snap.presented
            && !fullscreen
            && layout.caption_visible;
        if completes && reveal_settled {
            visibility_changed |= inner.set_caption_visible(true);
            inner.caption_reveal_ready = inner.caption_visible;
        }
        inner.awaiting_reveal = completes && !inner.caption_reveal_ready;
        let palette = theme_look(snap.look).palette(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        let floor = caption_floor(
            &palette,
            snap.layout.caption_overlay && !setup && !high_contrast && !fullscreen,
            floor_source,
        );
        inner.apply_theme(&palette, dark, high_contrast, floor);

        let metrics_changed = if scale_changed || visibility_changed {
            inner.publish_metrics()
        } else {
            None
        };
        if scale_changed || visibility_changed {
            inner.pass_input_through();
        }
        let effective_metrics = inner.standard_metrics;
        let caption_bands = if inner.caption_visible && !fullscreen && effective_metrics.enabled {
            native_caption_bands(snap.window.client, effective_metrics)
        } else {
            [Rect::default(); 2]
        };
        set_frame_caption_buttons(inner.parent, caption_bands);
        inner.sync_caption_input(snap, caption_bands);
        if let Some(started) = measure_start {
            let frame = inner.parent.0.addr();
            inner.log_first_presented_sync = false;
            drop(inner);
            log::info!(
                "embed: first presented titlebar sync on {frame:#x} took {:.2} ms",
                started.elapsed().as_secs_f64() * 1000.0,
            );
        }
        metrics_changed
    }

    pub(crate) fn on_window_changed(
        &self,
        presenter: bool,
        size: bool,
        visibility: bool,
    ) -> Option<NativeTitleBarMetrics> {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return None;
        };
        if inner.updating || inner.backend.is_none() {
            return None;
        }
        if presenter {
            inner.allow_host_fullscreen();
        }
        let metrics = inner.publish_metrics();
        if size || presenter || visibility {
            inner.pass_input_through();
        }
        metrics
    }

    /// Follows a change of the frame window. `dragged` as in
    /// [`set_dragged`](Self::set_dragged).
    pub(crate) fn refresh_from_frame(&self, dragged: bool) -> Option<NativeTitleBarMetrics> {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return None;
        };
        inner.backend.as_ref()?;
        inner.dragged = dragged;
        // SAFETY: `GetDpiForWindow` reads a live UI-thread frame HWND.
        let dpi = unsafe { GetDpiForWindow(inner.parent) };
        if dpi != 0 {
            inner.scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32;
        }
        inner.allow_host_fullscreen();
        let metrics = inner.publish_metrics();
        inner.pass_input_through();
        metrics
    }

    pub(crate) fn reset(&self) {
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.reset();
        }
    }
}

impl Drop for NativeTitleBar {
    fn drop(&mut self) {
        self.reset();
    }
}

impl NativeTitleBarInner {
    fn allow_host_fullscreen(&mut self) {
        // `AppWindow`'s overlapped presenter marks the HWND `NonRudeHWND`,
        // keeping the taskbar above a sized fullscreen browser window
        // (`native_titlebar.cpp:225-235`). Preserve the marker for restore.
        // SAFETY: `self.parent` is owned by the host frame on this UI thread.
        if let Ok(marker) = unsafe { RemovePropW(self.parent, *NON_RUDE_PROP) }
            && !marker.is_invalid()
            && self.non_rude_marker.is_none()
        {
            self.non_rude_marker = Some(marker);
        }
    }

    fn set_caption_visible(&mut self, visible: bool) -> bool {
        let Some(backend) = self.backend.as_ref() else {
            return false;
        };
        if self.caption_visible == visible && backend.raw_standard_metrics().is_some() == visible {
            return false;
        }
        self.updating = true;
        let result = backend.set_caption_visible(visible);
        self.updating = false;
        match result {
            Ok(changed) => {
                self.allow_host_fullscreen();
                let was_visible = self.caption_visible;
                self.caption_visible = visible;
                changed || was_visible != visible
            }
            Err(error) => {
                logging::write(Level::Warn, &format!("embed: {error}"));
                false
            }
        }
    }

    fn publish_metrics(&mut self) -> Option<NativeTitleBarMetrics> {
        let backend = self.backend.as_ref()?;
        let previous = self.standard_metrics;
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        if let Some(raw) = backend.raw_standard_metrics() {
            if raw.height_px > 0 && (raw.left_inset_px > 0 || raw.right_inset_px > 0) {
                self.standard_metrics = NativeTitleBarMetrics {
                    enabled: true,
                    source: CaptionSource::ByLook,
                    height: raw.height_px as f32 / scale,
                    left_inset: raw.left_inset_px as f32 / scale,
                    right_inset: raw.right_inset_px as f32 / scale,
                };
                self.measured = true;
            } else if !self.measured {
                // SAFETY: Reading frame window styles has no preconditions.
                let style = unsafe { GetWindowLongW(self.parent, GWL_STYLE) };
                let style = WINDOW_STYLE(style.cast_unsigned());
                let can_show = style.contains(WS_SYSMENU);
                let button_count = if can_show {
                    if style.contains(WS_MINIMIZEBOX) || style.contains(WS_MAXIMIZEBOX) {
                        3
                    } else {
                        1
                    }
                } else {
                    0
                };
                // SAFETY: Reading extended window styles has no preconditions.
                let ex_style = unsafe { GetWindowLongW(self.parent, GWL_EXSTYLE) };
                let reversed = WINDOW_EX_STYLE(ex_style.cast_unsigned()).contains(WS_EX_LAYOUTRTL);
                let mut bounds = RECT::default();
                let have_bounds = find_sdk_caption_controls(self.parent).is_some_and(|controls| {
                    // SAFETY: `controls` is a live child window returned above and `bounds` is writable.
                    unsafe { GetWindowRect(controls, &raw mut bounds) }.is_ok()
                        && bounds.right > bounds.left
                        && bounds.bottom > bounds.top
                });
                let width = if have_bounds {
                    (bounds.right - bounds.left) as f32 / scale
                } else {
                    button_count as f32 * f32::from(CAPTION.button_width)
                };
                let height = if raw.height_px > 0 {
                    raw.height_px as f32 / scale
                } else {
                    f32::from(Spacing::KRYPTON.toolbar_height)
                };
                self.standard_metrics = NativeTitleBarMetrics {
                    enabled: true,
                    source: CaptionSource::ByLook,
                    height,
                    left_inset: if reversed { width } else { 0.0 },
                    right_inset: if reversed { 0.0 } else { width },
                };
            }
        }
        self.standard_metrics.enabled = true;
        self.standard_metrics.source = CaptionSource::ByLook;
        (self.standard_metrics != previous).then_some(self.standard_metrics)
    }

    fn apply_theme(
        &mut self,
        palette: &Palette,
        dark_scheme: bool,
        high_contrast: bool,
        floor: Option<Rgba>,
    ) {
        let Some(backend) = self.backend.as_ref() else {
            return;
        };
        let dark = BOOL::from(dark_scheme && !high_contrast);
        if self.applied_dark != Some(dark) {
            // SAFETY: `dark` lives for this call on the frame's UI thread.
            if unsafe {
                DwmSetWindowAttribute(
                    self.parent,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&raw const dark).cast(),
                    u32::try_from(size_of::<BOOL>()).unwrap_or(4),
                )
            }
            .is_ok()
            {
                self.applied_dark = Some(dark);
            }
        }
        let border = COLORREF(if high_contrast {
            DWMWA_COLOR_DEFAULT
        } else {
            DWMWA_COLOR_NONE
        });
        if self.applied_border != Some(border) {
            // SAFETY: `border` lives for this call on the frame's UI thread.
            if unsafe {
                DwmSetWindowAttribute(
                    self.parent,
                    DWMWA_BORDER_COLOR,
                    (&raw const border).cast(),
                    u32::try_from(size_of::<COLORREF>()).unwrap_or(4),
                )
            }
            .is_ok()
            {
                self.applied_border = Some(border);
            }
        }
        if high_contrast {
            if self.applied_palette != Some(AppliedPalette::HighContrast) {
                if self.applied_palette.is_some() {
                    backend.clear_button_colors();
                }
                self.applied_palette = Some(AppliedPalette::HighContrast);
            }
            return;
        }

        let ink = rgba_to_caption(palette.text);
        let hover = rgba_to_caption(palette.button_hover);
        let pressed = rgba_to_caption(palette.button_pressed);
        let floor_opaque = floor.map(|color| {
            let mut c = rgba_to_caption(color);
            c.a = 255;
            c
        });
        let next = AppliedPalette::Custom {
            ink,
            hover,
            pressed,
            floor: floor_opaque,
        };
        if self.applied_palette == Some(next) {
            return;
        }

        let previous = match self.applied_palette {
            Some(AppliedPalette::Custom {
                ink,
                hover,
                pressed,
                floor,
            }) => Some((ink, hover, pressed, floor)),
            _ => None,
        };
        let floor_changed = previous.is_none_or(|prev| prev.3 != floor_opaque);
        let mut update = CaptionButtonColorUpdate::default();
        if floor_changed {
            update.background = Some(floor_opaque.unwrap_or_default());
        }
        if previous.is_none_or(|prev| prev.0 != ink) {
            update.foreground = Some(ink);
        }
        if floor_changed || previous.is_none_or(|prev| prev.1 != hover) {
            update.hover_background = Some(mix_state(floor_opaque, hover));
        }
        if floor_changed || previous.is_none_or(|prev| prev.2 != pressed) {
            update.pressed_background = Some(mix_state(floor_opaque, pressed));
        }
        backend.apply_button_colors(update);
        self.applied_palette = Some(next);
    }

    fn sync_caption_input(&mut self, snap: &ShellSnapshot, native_bands: [Rect; 2]) {
        if self.backend.is_none() {
            return;
        }
        self.caption_candidates.clear();
        self.caption_regions.clear();
        self.passthrough_regions.clear();
        self.button_regions = WindowButtonTargets::default();

        let chrome_input =
            snap.presented && !snap.fullscreen() && !snap.layout.quick && snap.onboarding.is_none();
        if !chrome_input {
            self.apply_input_regions(!self.input_regions_verified);
            return;
        }

        let caption_input = !self.blocked && snap.caption_controls().is_some();
        self.button_regions = snap.window_buttons();
        let inside =
            frame_inside_resize_border(self.parent, snap.window.client, snap.joined_captions());
        let sidebar_client =
            floating_sidebar_client_band(&snap.layout, snap.window.client, snap.look.metrics())
                .map_or_else(Rect::default, |band| intersect(band, inside));
        let top_rows = top_control_rows(&snap.layout);

        self.caption_exclusions.clear();
        self.caption_exclusions.extend_from_slice(&native_bands);
        self.caption_exclusions
            .extend_from_slice(self.button_regions.as_flattened());
        let owned_bands = self.caption_exclusions.len();
        if caption_input {
            for region in snap.layout.drag_area() {
                let fit = intersect(*region, inside);
                if !fit.is_empty() {
                    self.caption_candidates.push(fit);
                }
            }
            if let Some(controls) = snap.caption_controls() {
                self.caption_exclusions.extend_from_slice(controls);
            }
            for region in &self.caption_candidates {
                let parts = self
                    .caption_partition
                    .update(std::slice::from_ref(region), &self.caption_exclusions);
                self.caption_regions.extend_from_slice(parts);
                self.caption_exclusions.extend_from_slice(parts);
            }
        }

        let sidebar_passthrough = if sidebar_client.is_empty() {
            Rect::default()
        } else {
            sidebar_client
        };
        let passthrough = [
            intersect(top_rows[0], inside),
            intersect(top_rows[1], inside),
            if caption_input && snap.layout.caption_visible {
                intersect(snap.layout.caption_strip, inside)
            } else {
                Rect::default()
            },
            if caption_input {
                intersect(snap.layout.caption_reveal, inside)
            } else {
                Rect::default()
            },
            sidebar_passthrough,
        ];
        self.caption_exclusions.truncate(owned_bands);
        let pass = self
            .caption_partition
            .update(&passthrough, &self.caption_exclusions);
        self.passthrough_regions.extend_from_slice(pass);
        self.apply_input_regions(!self.input_regions_verified);
    }

    fn pass_input_through(&mut self) {
        self.apply_input_regions(true);
    }

    fn apply_input_regions(&mut self, verify: bool) {
        let Some(backend) = self.backend.as_ref() else {
            return;
        };
        let verify = verify || self.missed_areas == Some(true);
        if self.dragged {
            self.missed_areas = Some(verify);
            return;
        }
        self.missed_areas = None;
        self.input_regions_verified = true;
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        self.passthrough_bounds.clear();
        self.passthrough_bounds
            .extend_from_slice(&self.passthrough_regions);
        if self.caption_visible
            && let Some(raw) = backend.raw_standard_metrics()
            && raw.height_px > 0
        {
            let client_width = backend.client_width_px();
            let left = raw.left_inset_px;
            let right = client_width - raw.right_inset_px;
            if right > left {
                self.passthrough_bounds.push(Rect {
                    x: left as f32 / scale,
                    y: 0.0,
                    width: (right - left) as f32 / scale,
                    height: raw.height_px as f32 / scale,
                });
            }
        }
        let pass = self
            .passthrough_partition
            .update(&self.passthrough_bounds, &self.caption_regions);

        to_pixel_rects(pass, scale, &mut self.region_pixels);
        let _ = backend.sync_region(
            CaptionRegionKind::Passthrough,
            &self.region_pixels,
            verify,
            &mut self.applied_passthrough,
        );

        let buttons = self.button_regions.iter().zip(&mut self.applied_buttons);
        for (kind, (targets, applied)) in BUTTON_REGIONS.into_iter().zip(buttons) {
            to_pixel_rects(targets, scale, &mut self.region_pixels);
            let _ = backend.sync_region(kind, &self.region_pixels, verify, applied);
        }

        to_pixel_rects(&self.caption_regions, scale, &mut self.region_pixels);
        let _ = backend.sync_region(
            CaptionRegionKind::Caption,
            &self.region_pixels,
            verify,
            &mut self.applied_caption,
        );
    }

    fn reset(&mut self) {
        self.callback_alive.store(false, Ordering::Release);
        self.caption_reveal_ready = false;
        self.awaiting_reveal = false;
        self.caption_layout = None;
        set_frame_caption_buttons(self.parent, [Rect::default(); 2]);
        if let Some(mut backend) = self.backend.take() {
            backend.close(
                !self.applied_caption.is_empty(),
                !self.applied_passthrough.is_empty(),
                self.applied_buttons
                    .each_ref()
                    .map(|rects| !rects.is_empty()),
            );
        }
        // SAFETY: `IsWindow` queries whether the host frame HWND is still valid.
        if unsafe { IsWindow(Some(self.parent)) }.as_bool() {
            if let Some(dark) = self.previous_dark.take() {
                // SAFETY: Restoring saved DWM dark mode on the live frame HWND.
                drop(unsafe {
                    DwmSetWindowAttribute(
                        self.parent,
                        DWMWA_USE_IMMERSIVE_DARK_MODE,
                        (&raw const dark).cast(),
                        u32::try_from(size_of::<BOOL>()).unwrap_or(4),
                    )
                });
            }
            if let Some(border) = self.previous_border.take() {
                // SAFETY: Restoring saved DWM border colour on the live frame HWND.
                drop(unsafe {
                    DwmSetWindowAttribute(
                        self.parent,
                        DWMWA_BORDER_COLOR,
                        (&raw const border).cast(),
                        u32::try_from(size_of::<COLORREF>()).unwrap_or(4),
                    )
                });
            }
            if let Some(marker) = self.non_rude_marker.take()
                // SAFETY: Checking whether the WinAppSDK marker property is absent before restoring.
                && unsafe { GetPropW(self.parent, *NON_RUDE_PROP) }.is_invalid()
            {
                // SAFETY: Restoring the original `NonRudeHWND` window property value.
                drop(unsafe { SetPropW(self.parent, *NON_RUDE_PROP, Some(marker)) });
            }
        } else {
            self.previous_dark = None;
            self.previous_border = None;
            self.non_rude_marker = None;
        }
        self.dragged = false;
        self.missed_areas = None;
        self.catch_up = None;
        self.applied_dark = None;
        self.applied_border = None;
        self.applied_palette = None;
        self.standard_metrics = NativeTitleBarMetrics::default();
        self.measured = false;
        self.caption_visible = true;
        self.caption_regions.clear();
        self.passthrough_regions.clear();
        self.applied_caption.clear();
        self.applied_passthrough.clear();
        self.button_regions = WindowButtonTargets::default();
        self.applied_buttons = Default::default();
    }
}

/// Whether `hwnd` is one of the SDK's caption windows: the caption buttons or
/// the non-client input sink. Steady chrome stays directly below them
/// (`native_input.cpp:79-96`).
pub(crate) fn is_sdk_caption_window(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: `hwnd` is a sibling enumerated on this UI thread and `name` is writable.
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    usize::try_from(len)
        .ok()
        .filter(|&len| len > 0)
        .and_then(|len| name.get(..len))
        .is_some_and(|class| {
            [SDK_CAPTION_CLASS, SDK_INPUT_SINK_CLASS]
                .iter()
                .any(|expected| class.iter().copied().eq(expected.encode_utf16()))
        })
}

fn find_sdk_caption_controls(parent: HWND) -> Option<HWND> {
    // SAFETY: `parent` is a live frame HWND on this UI thread.
    let mut child = unsafe { GetWindow(parent, GW_CHILD) }.ok()?;
    let mut name = [0u16; 64];
    while !child.is_invalid() {
        // SAFETY: `child` is a valid HWND enumerated above and `name` is writable.
        let len = unsafe { GetClassNameW(child, &mut name) };
        if let Ok(len) = usize::try_from(len)
            && len > 0
            && let Some(slice) = name.get(..len)
            && String::from_utf16_lossy(slice) == SDK_CAPTION_CLASS
        {
            return Some(child);
        }
        // SAFETY: Advance to the next sibling HWND on this UI thread.
        child = match unsafe { GetWindow(child, GW_HWNDNEXT) } {
            Ok(next) => next,
            Err(_) => break,
        };
    }
    None
}

fn floating_sidebar_client_band(
    layout: &ShellLayout,
    client: Rect,
    metrics: &ChromeMetrics,
) -> Option<Rect> {
    if !layout.sidebar_visible
        || !layout.sidebar_overlays
        || layout.toolbar_layout != ToolbarLayout::Single
    {
        return None;
    }
    let sidebar = layout.sidebar;
    let top = sidebar.y + metrics.sidebar_padding / 2.0;
    let bottom = sidebar.bottom().min(
        (top + layout.chrome_row_height)
            .max(client.y + layout.native_titlebar.height)
            .max(sidebar.y + f32::from(WINDOW_HANDLES.top_hit_height)),
    );
    Some(Rect {
        x: sidebar.x,
        y: top,
        width: sidebar.width,
        height: (bottom - top).max(0.0),
    })
}

fn top_control_rows(layout: &ShellLayout) -> [Rect; 2] {
    if !layout.toolbar_visible {
        return [Rect::default(); 2];
    }
    if matches!(layout.tabs, TabLayout::Vertical) {
        return [layout.toolbar, Rect::default()];
    }
    let strip = if layout.tab_strip_visible && !matches!(layout.tabs, TabLayout::Compact) {
        layout.tab_strip
    } else {
        Rect::default()
    };
    [layout.navigation, strip]
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    Rect {
        x: left,
        y: top,
        width: (a.right().min(b.right()) - left).max(0.0),
        height: (a.bottom().min(b.bottom()) - top).max(0.0),
    }
}

fn to_pixel_rects(dips: &[Rect], scale: f32, out: &mut Vec<RegionRectPx>) {
    out.clear();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "client DIP coordinates scaled to desktop DPI fit i32 pixels"
    )]
    let px = |value: f32| (value * scale).round() as i32;
    for rect in dips {
        if rect.is_empty() {
            continue;
        }
        let left = px(rect.x);
        let top = px(rect.y);
        let width = px(rect.right()) - left;
        let height = px(rect.bottom()) - top;
        if width > 0 && height > 0 {
            out.push(RegionRectPx {
                left,
                top,
                width,
                height,
            });
        }
    }
}

/// What the caption floor under the system caption buttons blends
/// (`shell_view.cpp:3783-3797`).
#[derive(Clone, Copy, Default)]
pub(crate) struct CaptionFloorSource {
    /// The native window material's tint, while that material is in use.
    native_tint: Option<Color>,
    /// The Space backdrop colour at the caption band's centre.
    backdrop: Option<Color>,
}

impl CaptionFloorSource {
    /// Reads the floor inputs. Only an overlaid caption has a floor.
    pub(crate) fn read(session: &ShellSession, snap: &ShellSnapshot, cx: &App) -> Self {
        let layout = &snap.layout;
        if !layout.caption_overlay || snap.fullscreen() {
            return Self::default();
        }
        let store = session.store();
        let material = present_theme(
            store.window(),
            store.settings().appearance(),
            store.workspaces(),
            session.active_workspace_theme(),
        )
        .material;
        let native_tint = material.kind.is_native().then_some(material.tint);
        if native_tint.is_some() {
            return Self {
                native_tint,
                backdrop: None,
            };
        }
        let [left, right] = native_caption_bands(snap.window.client, layout.native_titlebar);
        let band = if right.is_empty() { left } else { right };
        let backdrop = (!band.is_empty()).then(|| {
            session.backdrop_color_at(
                Point {
                    x: band.x + band.width / 2.0,
                    y: band.y + band.height / 2.0,
                },
                cx,
            )
        });
        Self {
            native_tint,
            backdrop,
        }
    }
}

/// The opaque floor of a revealed bar under the system caption buttons
/// (`FloatingChrome::FloorColor`, `shell_view.cpp:3783-3797`).
fn caption_floor(
    palette: &Palette,
    visible_overlay: bool,
    source: CaptionFloorSource,
) -> Option<Rgba> {
    if !visible_overlay {
        return None;
    }
    let solid = opaque(palette.overlay);
    let alpha = |color: Rgba| color.a;
    let floor = source.native_tint.map_or(solid, |tint| {
        let tint = argb(tint.0);
        opaque(mix(solid, opaque(tint), alpha(tint)))
    });
    Some(source.backdrop.map_or(floor, |top| {
        let top = argb(top.0);
        opaque(mix(floor, opaque(top), alpha(top)))
    }))
}

fn rgba_to_caption(color: Rgba) -> CaptionColorRgba {
    let [r, g, b, a] = rgba_to_u8(color);
    CaptionColorRgba { a, r, g, b }
}

fn mix_state(floor: Option<CaptionColorRgba>, top: CaptionColorRgba) -> CaptionColorRgba {
    let Some(floor) = floor else {
        return top;
    };
    let alpha = f32::from(top.a) / 255.0;
    let inv = 1.0 - alpha;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped [0, 255] rounded channel fits u8"
    )]
    let mix = |bg: u8, fg: u8| {
        (f32::from(bg) * inv + f32::from(fg) * alpha)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    CaptionColorRgba {
        a: 255,
        r: mix(floor.r, top.r),
        g: mix(floor.g, top.g),
        b: mix(floor.b, top.b),
    }
}
