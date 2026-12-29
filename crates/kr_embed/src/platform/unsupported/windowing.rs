//! Native chrome, tool window, and popup integrations pending on both backends.

pub(crate) mod hosted_window {
    use super::super::{NativeWindow, unavailable};
    use gpui::{Bounds, Pixels, WindowOptions};
    use std::io;

    /// Hosted window options need GPUI's native child support.
    pub(crate) fn hosted_options(
        _parent: NativeWindow,
        _bounds: Bounds<Pixels>,
    ) -> io::Result<WindowOptions> {
        Err(unavailable())
    }
}

pub(crate) mod native_titlebar {
    use super::super::NativeWindow;
    use crate::{registry::ShellId, snapshot::ShellSnapshot};
    use gpui::App;
    use kr_core::model::window::NativeTitleBarMetrics;
    use kr_shell::ShellSession;

    /// There is no platform caption material to calculate.
    pub(crate) struct CaptionFloorSource;
    impl CaptionFloorSource {
        pub(crate) fn read(_session: &ShellSession, _snap: &ShellSnapshot, _cx: &App) -> Self {
            Self
        }
    }

    /// Native frame caption controls are unavailable.
    pub(crate) struct NativeTitleBar;
    impl NativeTitleBar {
        /// Records no native title bar.
        pub(crate) fn open(_id: ShellId, _frame: NativeWindow, _cx: &mut App) -> Self {
            Self
        }
        /// No native caption controls are connected.
        pub(crate) fn enabled(&self) -> bool {
            false
        }
        /// No native caption controls are visible.
        pub(crate) fn caption_visible(&self) -> bool {
            false
        }
        /// Uses the default disabled caption metrics.
        pub(crate) fn metrics(&self) -> NativeTitleBarMetrics {
            NativeTitleBarMetrics::default()
        }
        /// No native caption controls need reveal coordination.
        pub(crate) fn awaiting_reveal(&self) -> bool {
            false
        }
        /// No native caption regions can be synchronized.
        pub(crate) fn sync_from_shell(
            &self,
            _snapshot: &ShellSnapshot,
            _dark: bool,
            _high_contrast: bool,
            _floor: CaptionFloorSource,
            _settled: bool,
        ) -> Option<NativeTitleBarMetrics> {
            None
        }
        /// Native frame change events expose no caption metrics yet.
        pub(crate) fn on_window_changed(
            &self,
            _presenter: bool,
            _size: bool,
            _visibility: bool,
        ) -> Option<NativeTitleBarMetrics> {
            None
        }
        /// No drag leaves caption regions behind.
        pub(crate) fn missed_areas(&self) -> bool {
            false
        }

        /// Native frame metrics are unavailable.
        pub(crate) fn refresh_from_frame(&self, _dragged: bool) -> Option<NativeTitleBarMetrics> {
            None
        }
        /// No native caption resource needs release.
        pub(crate) fn reset(&self) {}
    }

    /// Platform-owned caption children do not exist on this backend.
    pub(crate) fn is_sdk_caption_window(_window: NativeWindow) -> bool {
        false
    }
}

pub(crate) mod popup_backdrop {
    use gpui::App;
    use kr_core::model::appearance::MenuMaterialKind;

    /// There is no native backdrop renderer to install.
    pub(crate) fn install(_dark: bool, _cx: &mut App) {}
    /// There is no native backdrop renderer to warm up.
    pub(crate) fn warm_up(_material: MenuMaterialKind, _cx: &mut App) {}
}

pub(crate) mod settings_window {
    use super::super::NativeWindow;

    /// Native settings styles are unavailable.
    pub(crate) fn apply_settings_styles(_window: NativeWindow) {}
    /// Native owner positioning is unavailable.
    pub(crate) fn center_settings_on_owner(_window: NativeWindow, _owner: NativeWindow) {}
    /// There is no native activation to return.
    pub(crate) fn hand_back_before_hide(_window: NativeWindow, _owner: NativeWindow) {}
    /// Native outside-press detection is unavailable.
    pub(crate) fn outside_press(_window: NativeWindow) -> bool {
        false
    }
}

pub(crate) mod tool_window {
    use super::super::{NativeWindow, unavailable};
    use crate::input::InputState;
    use std::{io, rc::Rc};

    /// Tool-window presentation inputs from the shared host.
    pub(crate) struct ToolWindowConfig {
        pub(crate) width_dip: f32,
        pub(crate) height_dip: f32,
        pub(crate) min_width_dip: f32,
        pub(crate) min_height_dip: f32,
        pub(crate) dark: bool,
        pub(crate) high_contrast: bool,
    }

    /// A native tool-window attachment cannot yet be created.
    pub(crate) struct ToolWindowHandle(NativeWindow);
    impl ToolWindowHandle {
        /// Native owner, geometry and close event integration are unavailable.
        pub(crate) fn attach(
            _window: NativeWindow,
            _frame: NativeWindow,
            _input: &Rc<InputState>,
            _config: ToolWindowConfig,
            _on_close: Box<dyn Fn()>,
        ) -> io::Result<Self> {
            Err(unavailable())
        }
        pub(crate) const fn hwnd(&self) -> NativeWindow {
            self.0
        }
        /// Native caption styling is unavailable.
        pub(crate) fn set_titlebar_theme(&self, _dark: bool, _high_contrast: bool) {}
        /// No native title-bar update is produced.
        pub(crate) fn prepare_titlebar_theme(
            &self,
            _dark: bool,
            _high_contrast: bool,
        ) -> Option<(NativeWindow, bool)> {
            None
        }
        /// There is no native tool window to show or activate.
        pub(crate) fn show_and_activate(&self) {}
        /// There is no native tool window to hide.
        pub(crate) fn hide(&self) {}
    }

    /// No native title bar can receive theme changes.
    pub(crate) fn apply_tool_titlebar_theme(_window: NativeWindow, _dark: bool) {}
}

pub(crate) mod window_move {
    use super::super::NativeWindow;

    /// Native frame movement is unavailable.
    pub(crate) fn start(_frame: NativeWindow) {}
}
