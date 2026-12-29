//! Wayland uses the interface's caption controls.

use crate::{registry::ShellId, snapshot::ShellSnapshot};
use gpui::App;
use kr_core::model::window::{CaptionSource, NativeTitleBarMetrics};
use kr_shell::ShellSession;

use super::NativeWindow;

pub(crate) struct CaptionFloorSource;
impl CaptionFloorSource {
    pub(crate) fn read(_session: &ShellSession, _snap: &ShellSnapshot, _cx: &App) -> Self {
        Self
    }
}

pub(crate) struct NativeTitleBar;
impl NativeTitleBar {
    pub(crate) fn open(_id: ShellId, _frame: NativeWindow, _cx: &mut App) -> Self {
        Self
    }

    pub(crate) const fn enabled(&self) -> bool {
        false
    }
    pub(crate) const fn caption_visible(&self) -> bool {
        false
    }
    pub(crate) fn metrics(&self) -> NativeTitleBarMetrics {
        NativeTitleBarMetrics {
            enabled: true,
            source: CaptionSource::Interface,
            ..Default::default()
        }
    }
    pub(crate) const fn awaiting_reveal(&self) -> bool {
        false
    }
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
    pub(crate) const fn missed_areas(&self) -> bool {
        false
    }

    pub(crate) fn refresh_from_frame(&self, _dragged: bool) -> Option<NativeTitleBarMetrics> {
        None
    }
    pub(crate) fn on_window_changed(
        &self,
        _presenter: bool,
        _size: bool,
        _visible: bool,
    ) -> Option<NativeTitleBarMetrics> {
        None
    }
    pub(crate) fn reset(&self) {}
}

pub(crate) fn is_sdk_caption_window(_window: NativeWindow) -> bool {
    false
}
