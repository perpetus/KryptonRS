//! Event-driven Windows high-contrast, accent colour, and animation-preference
//! listener using `windows` 0.101.
//!
//! Zero polling: listens to `UISettings::ColorValuesChanged`,
//! `UISettings::AnimationsEnabledChanged`, `WM_SETTINGCHANGE` (with
//! `SPI_GETHIGHCONTRAST`), and `WM_SYSCOLORCHANGE`.

use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use gpui::{App, AsyncApp, ForegroundExecutor, Global, Rgba};
use kr_ui::{Appearance, SystemColors, color::argb, update_appearance, update_system_colors};
use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{
    UIColorType, UISettings, UISettingsAnimationsEnabledChangedEventArgs,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_GRAYTEXT, GetSysColor};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, PostMessageW,
    RegisterClassW, SPI_GETHIGHCONTRAST, SPI_SETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowLongPtrW, SystemParametersInfoW, WM_APP, WM_POWERBROADCAST, WM_SETTINGCHANGE,
    WM_SYSCOLORCHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{IInspectable, PCWSTR, w};

use crate::energy_saver::{self, EnergySaverWatch};

const WINDOW_CLASS: PCWSTR = w!("KryptonRsSystemThemeListener");
const WM_APP_THEME_CHANGED: u32 = WM_APP + 1;
const WM_APP_MOTION_CHANGED: u32 = WM_APP + 2;
const WM_APP_BACKDROP_STATE_CHANGED: u32 = WM_APP + 3;
const WM_APP_ADVANCED_EFFECTS_CHANGED: u32 = WM_APP + 4;
const WM_APP_GLASS_CHANGED: u32 = WM_APP + 5;

/// Controls whether Windows colour broadcasts overwrite `kr_ui`'s light/dark appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemThemeMode {
    /// Standalone mode: derive light/dark appearance from Windows `UISettings`.
    #[default]
    FollowSystemAppearance,
    /// Embedded browser mode: host owns light/dark; sync only high contrast, accent,
    /// disabled text colour, motion preference, and WinAppSDK backdrops.
    HostOwnsAppearance,
}

static LISTENER_HWND: AtomicUsize = AtomicUsize::new(0);
// 0 = uninitialized, 1 = false, 2 = true.
static ADVANCED_EFFECTS_ENABLED: AtomicU8 = AtomicU8::new(0);

/// Returns the cached `UISettings::AdvancedEffectsEnabled` value so popup open
/// avoids constructing a fresh WinRT `UISettings` object.
pub(crate) fn advanced_effects_enabled() -> Option<bool> {
    match ADVANCED_EFFECTS_ENABLED.load(Ordering::Acquire) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

fn store_advanced_effects(settings: &UISettings) {
    if let Ok(enabled) = settings.AdvancedEffectsEnabled() {
        ADVANCED_EFFECTS_ENABLED.store(if enabled { 2 } else { 1 }, Ordering::Release);
    }
}

/// Wakes the UI thread asynchronously so GPUI can detach failed backdrop
/// controllers or repaint open popups when WinAppSDK finishes applying or
/// clearing a system backdrop brush.
pub(crate) fn notify_backdrop_state_changed() {
    let raw_hwnd = LISTENER_HWND.load(Ordering::Acquire);
    if raw_hwnd != 0 {
        post_signal(raw_hwnd, WM_APP_BACKDROP_STATE_CHANGED);
    }
}

/// Wakes the UI thread to take up what the glass thread finished.
pub(crate) fn notify_glass_changed() {
    let raw_hwnd = LISTENER_HWND.load(Ordering::Acquire);
    if raw_hwnd != 0 {
        post_signal(raw_hwnd, WM_APP_GLASS_CHANGED);
    }
}

struct ListenerState {
    mode: SystemThemeMode,
    executor: ForegroundExecutor,
    async_app: AsyncApp,
    settings: UISettings,
}

struct SystemThemeWatcher {
    hwnd: HWND,
    settings: UISettings,
    colors_token: Option<i64>,
    motion_token: Option<i64>,
    effects_token: Option<i64>,
    energy_saver: Option<EnergySaverWatch>,
    state_ptr: *mut ListenerState,
}

impl Global for SystemThemeWatcher {}

impl Drop for SystemThemeWatcher {
    fn drop(&mut self) {
        if let Some(token) = self.colors_token.take() {
            drop(self.settings.RemoveColorValuesChanged(token));
        }
        if let Some(token) = self.motion_token.take() {
            drop(self.settings.RemoveAnimationsEnabledChanged(token));
        }
        if let Some(token) = self.effects_token.take() {
            drop(self.settings.RemoveAdvancedEffectsEnabledChanged(token));
        }
        self.energy_saver = None;
        LISTENER_HWND.store(0, Ordering::Release);
        if !self.hwnd.0.is_null() {
            // SAFETY: Clearing `GWLP_USERDATA` before `DestroyWindow` ensures the
            // window procedure never dereferences `state_ptr` during teardown.
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
            // SAFETY: `self.hwnd` is our non-null listener window owned by this watcher.
            drop(unsafe { DestroyWindow(self.hwnd) });
            self.hwnd = HWND(null_mut());
        }
        if !self.state_ptr.is_null() {
            // SAFETY: `state_ptr` was allocated with `Box::into_raw` in `init`
            // and is no longer reachable from the destroyed window.
            unsafe {
                drop(Box::from_raw(self.state_ptr));
            }
            self.state_ptr = null_mut();
        }
    }
}

/// Faults theme data in on the warm-up MTA. The UI thread still reads current
/// values before installing its own change listeners.
pub(crate) fn prime_system_data() {
    if let Ok(settings) = UISettings::new() {
        let _colors = read_system_colors(&settings);
        let _animations = settings.AnimationsEnabled();
    }
}

pub(crate) fn init(mode: SystemThemeMode, cx: &mut App) {
    let settings = match UISettings::new() {
        Ok(settings) => settings,
        Err(error) => {
            log::warn!("platform_win: UISettings unavailable: {error}");
            return;
        }
    };

    // The colours carry this setting along.
    store_advanced_effects(&settings);
    update_system_colors(read_system_colors(&settings), cx);
    if let Ok(animations_enabled) = settings.AnimationsEnabled() {
        cx.set_reduce_motion(!animations_enabled);
    }

    let state = Box::new(ListenerState {
        mode,
        executor: cx.foreground_executor().clone(),
        async_app: cx.to_async(),
        settings: settings.clone(),
    });
    let state_ptr = Box::into_raw(state);

    let Some(hwnd) = create_listener_window(state_ptr) else {
        // SAFETY: `state_ptr` was never attached to a window.
        unsafe {
            drop(Box::from_raw(state_ptr));
        }
        return;
    };

    let raw_hwnd = hwnd.0 as usize;
    LISTENER_HWND.store(raw_hwnd, Ordering::Release);
    let colors_token = settings
        .ColorValuesChanged(&TypedEventHandler::<UISettings, IInspectable>::new(
            move |_, _| {
                if catch_unwind(AssertUnwindSafe(|| {
                    post_signal(raw_hwnd, WM_APP_THEME_CHANGED);
                }))
                .is_err()
                {
                    log::error!("platform_win: panic inside UISettings::ColorValuesChanged");
                }
                Ok(())
            },
        ))
        .map_err(|error| {
            log::warn!("platform_win: ColorValuesChanged registration failed: {error}");
        })
        .ok();

    let motion_token = settings
        .AnimationsEnabledChanged(&TypedEventHandler::<
            UISettings,
            UISettingsAnimationsEnabledChangedEventArgs,
        >::new(move |_, _| {
            if catch_unwind(AssertUnwindSafe(|| {
                post_signal(raw_hwnd, WM_APP_MOTION_CHANGED);
            }))
            .is_err()
            {
                log::error!("platform_win: panic inside UISettings::AnimationsEnabledChanged");
            }
            Ok(())
        }))
        .map_err(|error| {
            log::warn!("platform_win: AnimationsEnabledChanged registration failed: {error}");
        })
        .ok();

    let effects_token = settings
        .AdvancedEffectsEnabledChanged(&TypedEventHandler::new(move |_, _| {
            if catch_unwind(AssertUnwindSafe(|| {
                post_signal(raw_hwnd, WM_APP_ADVANCED_EFFECTS_CHANGED);
            }))
            .is_err()
            {
                log::error!("platform_win: panic inside UISettings::AdvancedEffectsEnabledChanged");
            }
            Ok(())
        }))
        .map_err(|error| {
            log::warn!("platform_win: AdvancedEffectsEnabledChanged registration failed: {error}");
        })
        .ok();

    cx.set_global(SystemThemeWatcher {
        hwnd,
        settings,
        colors_token,
        motion_token,
        effects_token,
        energy_saver: EnergySaverWatch::new(hwnd),
        state_ptr,
    });
}

fn post_signal(raw_hwnd: usize, message: u32) {
    let hwnd = HWND(raw_hwnd as *mut c_void);
    // SAFETY: `PostMessageW` is thread-safe and ignores an already-destroyed HWND.
    drop(unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) });
}

fn create_listener_window(state_ptr: *mut ListenerState) -> Option<HWND> {
    // SAFETY: Passing `None` queries the current module's `HMODULE`.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: WINDOW_CLASS,
        ..Default::default()
    };
    // SAFETY: `class` is a valid `WNDCLASSW` with a static class name and `window_proc`.
    let _atom = unsafe { RegisterClassW(std::ptr::from_ref(&class)) };

    // SAFETY: Creates an invisible top-level tool window so it receives broadcast
    // `WM_SETTINGCHANGE` and `WM_SYSCOLORCHANGE` messages (which `HWND_MESSAGE`
    // windows do not receive).
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            WINDOW_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map_err(|error| {
        log::warn!("platform_win: system theme listener window creation failed: {error}");
    })
    .ok()?;

    // SAFETY: `hwnd` is the freshly created window owned by `SystemThemeWatcher`,
    // and `state_ptr` stays valid until cleared in `SystemThemeWatcher::drop`.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }
    Some(hwnd)
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `GWLP_USERDATA` points to a live `ListenerState` until cleared in
    // `SystemThemeWatcher::drop` before `DestroyWindow`.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ListenerState };
    // SAFETY: Non-null `state_ptr` came from `Box::into_raw` in `init` and is
    // only freed after `GWLP_USERDATA` is zeroed and `DestroyWindow` finishes.
    if let Some(state) = unsafe { state_ptr.as_ref() } {
        match msg {
            WM_APP_THEME_CHANGED | WM_SYSCOLORCHANGE | WM_POWERBROADCAST => {
                dispatch_color_refresh(state);
            }
            WM_APP_MOTION_CHANGED => {
                dispatch_motion_refresh(state);
            }
            WM_APP_BACKDROP_STATE_CHANGED => {
                dispatch_backdrop_state_change(state);
            }
            WM_APP_GLASS_CHANGED => {
                dispatch_glass_change(state);
            }
            WM_APP_ADVANCED_EFFECTS_CHANGED => {
                store_advanced_effects(&state.settings);
                dispatch_color_refresh(state);
            }
            WM_SETTINGCHANGE => {
                store_advanced_effects(&state.settings);
                if should_refresh_colors(wparam, lparam) {
                    dispatch_color_refresh(state);
                }
                dispatch_motion_refresh(state);
            }
            _ => {}
        }
    }
    // SAFETY: Standard fallback window procedure.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn should_refresh_colors(wparam: WPARAM, lparam: LPARAM) -> bool {
    if wparam.0 == SPI_SETHIGHCONTRAST.0 as usize || wparam.0 == 0 {
        return true;
    }
    if lparam.0 == 0 {
        return true;
    }
    // SAFETY: For `WM_SETTINGCHANGE`, a non-null `lparam` is a NUL-terminated
    // UTF-16 setting-area name owned by the caller for the duration of the call.
    let name = unsafe { PCWSTR::from_raw(lparam.0 as *const u16).to_string() };
    matches!(
        name.as_deref(),
        Ok("ImmersiveColorSet" | "HighContrast" | "WindowMetrics")
    )
}

fn dispatch_color_refresh(state: &ListenerState) {
    let colors = read_system_colors(&state.settings);
    let derived_appearance = (state.mode == SystemThemeMode::FollowSystemAppearance)
        .then(|| {
            colors.background.map(|bg| {
                let luma = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
                if luma < 0.5 {
                    Appearance::Dark
                } else {
                    Appearance::Light
                }
            })
        })
        .flatten();
    let async_app = state.async_app.clone();
    state
        .executor
        .spawn(async move {
            async_app.update(|cx| {
                if let Some(appearance) = derived_appearance {
                    update_appearance(appearance, cx);
                }
                update_system_colors(colors, cx);
                crate::winappsdk::sync_open_backdrops(cx);
            });
        })
        .detach();
}

fn dispatch_motion_refresh(state: &ListenerState) {
    let Ok(animations_enabled) = state.settings.AnimationsEnabled() else {
        return;
    };
    let async_app = state.async_app.clone();
    state
        .executor
        .spawn(async move {
            async_app.update(|cx| cx.set_reduce_motion(!animations_enabled));
        })
        .detach();
}

fn dispatch_backdrop_state_change(state: &ListenerState) {
    let async_app = state.async_app.clone();
    state
        .executor
        .spawn(async move {
            async_app.update(|cx| {
                crate::winappsdk::handle_backdrop_state_change(cx);
            });
        })
        .detach();
}

/// Reads the system's colours and settings again, after glass turned out to be
/// unavailable.
pub(crate) fn refresh_system_colors(cx: &mut App) {
    let settings = cx
        .try_global::<SystemThemeWatcher>()
        .map(|watcher| watcher.settings.clone());
    if let Some(settings) = settings {
        update_system_colors(read_system_colors(&settings), cx);
        crate::winappsdk::sync_open_backdrops(cx);
    }
}

fn dispatch_glass_change(state: &ListenerState) {
    let async_app = state.async_app.clone();
    state
        .executor
        .spawn(async move {
            async_app.update(crate::glass::reconcile);
        })
        .detach();
}

fn read_system_colors(settings: &UISettings) -> SystemColors {
    let high_contrast = query_high_contrast();
    let accent = read_ui_color(settings, UIColorType::Accent);
    let foreground = read_ui_color(settings, UIColorType::Foreground);
    let background = read_ui_color(settings, UIColorType::Background);
    let disabled_text = if high_contrast {
        Some(read_sys_color(COLOR_GRAYTEXT))
    } else {
        None
    };

    SystemColors {
        high_contrast,
        advanced_effects: advanced_effects_enabled(),
        glass_unavailable: !crate::glass::supported(),
        energy_saver: energy_saver::is_on(),
        accent,
        foreground,
        background,
        disabled_text,
    }
}

fn query_high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: u32::try_from(size_of::<HIGHCONTRASTW>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: `info.cbSize` matches `HIGHCONTRASTW` as required by
    // `SystemParametersInfoW(SPI_GETHIGHCONTRAST, ...)`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    ok && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn read_ui_color(settings: &UISettings, kind: UIColorType) -> Option<Rgba> {
    let color = settings.GetColorValue(kind).ok()?;
    let packed = u32::from_be_bytes([color.A, color.R, color.G, color.B]);
    Some(argb(packed))
}

fn read_sys_color(index: windows::Win32::Graphics::Gdi::SYS_COLOR_INDEX) -> Rgba {
    // SAFETY: `GetSysColor` takes a Win32 colour index and returns `0x00BBGGRR`.
    let bgr = unsafe { GetSysColor(index) };
    let [r, g, b, _] = bgr.to_le_bytes();
    argb(u32::from_be_bytes([0xFF, r, g, b]))
}
