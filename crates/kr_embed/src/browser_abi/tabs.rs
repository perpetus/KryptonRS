//! Outbound commands for sleeping, pinned and container tabs.

#![expect(unsafe_code, reason = "invokes size-checked C callbacks for tabs")]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{KrBrowser, KrProfileId, KrResult, KrResult_KR_OK, KrSpaceId, KrStr, KrTabId};
use kr_core::core::ids::{ProfileId, SpaceId, TabId};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str};

type Tab = unsafe extern "C" fn(*mut c_void, KrTabId);
type OpenInContainer = unsafe extern "C" fn(*mut c_void, KrSpaceId, KrProfileId, KrStr) -> KrResult;

pub(super) struct TabCalls {
    sleep: Option<Tab>,
    reset_pinned: Option<Tab>,
    open_in_container: Option<OpenInContainer>,
}

impl TabCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            sleep: field!(record, KrBrowser, sleep_tab).flatten(),
            reset_pinned: field!(record, KrBrowser, reset_pinned_tab).flatten(),
            open_in_container: field!(record, KrBrowser, new_tab_in_container).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_sleep_tabs(&self) -> bool {
        self.tabs.sleep.is_some()
    }

    pub(crate) const fn can_reset_pinned_tabs(&self) -> bool {
        self.tabs.reset_pinned.is_some()
    }

    pub(crate) const fn can_open_container_tab(&self) -> bool {
        self.tabs.open_in_container.is_some()
    }

    pub(crate) fn sleep_tab(&self, cx: &mut App, tab: TabId) {
        self.run_on_tab(cx, self.tabs.sleep, tab);
    }

    pub(crate) fn reset_pinned_tab(&self, cx: &mut App, tab: TabId) {
        self.run_on_tab(cx, self.tabs.reset_pinned, tab);
    }

    pub(crate) fn new_tab_in_container(
        &self,
        cx: &mut App,
        space: SpaceId,
        profile: ProfileId,
        container: &str,
    ) {
        if let Some(callback) = self.tabs.open_in_container {
            let result = host_call(cx, || {
                // SAFETY: The host context is live here and borrows the text for the call.
                unsafe {
                    callback(
                        self.context,
                        space.get(),
                        profile.get(),
                        borrow_str(container),
                    )
                }
            });
            if result != KrResult_KR_OK {
                log::warn!("containers: the browser refused a new tab with {result}");
            }
        }
    }

    fn run_on_tab(&self, cx: &mut App, callback: Option<Tab>, tab: TabId) {
        if let Some(callback) = callback {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, tab.get()) };
            });
        }
    }
}
