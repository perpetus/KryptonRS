use std::ffi::c_void;

use gpui::App;
use kr_abi_types::KrBrowser;
use kr_core::{
    core::ids::{ActionId, DownloadId, MediaId},
    model::{downloads::DownloadCommand, media::MediaCommand},
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type Command = unsafe extern "C" fn(*mut c_void, u64, u32);
type MediaSeek = unsafe extern "C" fn(*mut c_void, u64, f64);
type MoveExtension = unsafe extern "C" fn(*mut c_void, u64, bool, usize);

pub(super) struct ChromeActions {
    download_command: Option<Command>,
    media_command: Option<Command>,
    media_seek: Option<MediaSeek>,
    move_extension: Option<MoveExtension>,
}

impl ChromeActions {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            download_command: field!(record, KrBrowser, download_command).flatten(),
            media_command: field!(record, KrBrowser, media_command).flatten(),
            media_seek: field!(record, KrBrowser, media_seek).flatten(),
            move_extension: field!(record, KrBrowser, move_extension_action).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(in crate::browser_abi) fn run_chrome_command(
        &self,
        cx: &mut App,
        callback: Option<Command>,
        id: u64,
        command: u32,
    ) {
        if let Some(callback) = callback {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, id, command) };
            });
        }
    }

    pub(crate) fn download_command(&self, cx: &mut App, id: DownloadId, command: DownloadCommand) {
        self.run_chrome_command(
            cx,
            self.chrome_actions.download_command,
            id.get(),
            command as u32,
        );
    }

    pub(crate) fn media_command(&self, cx: &mut App, id: MediaId, command: MediaCommand) {
        self.run_chrome_command(
            cx,
            self.chrome_actions.media_command,
            id.get(),
            command as u32,
        );
    }

    pub(crate) fn media_seek(&self, cx: &mut App, id: MediaId, seconds: f64) {
        if let Some(callback) = self.chrome_actions.media_seek {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, id.get(), seconds) };
            });
        }
    }

    /// Whether the host can reorder extensions (`browser_port.cpp:191-194`).
    pub(crate) const fn can_move_extension_action(&self) -> bool {
        self.chrome_actions.move_extension.is_some()
    }

    pub(crate) fn move_extension_action(
        &self,
        cx: &mut App,
        id: ActionId,
        pinned: bool,
        index: usize,
    ) {
        if let Some(callback) = self.chrome_actions.move_extension {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, id.get(), pinned, index) };
            });
        }
    }
}
