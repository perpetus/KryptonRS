//! Outbound commands for sleeping, pinned and container tabs.

#![expect(unsafe_code, reason = "invokes size-checked C callbacks for tabs")]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{KrBrowser, KrProfileId, KrResult, KrResult_KR_OK, KrSpaceId, KrStr, KrTabId};
use kr_core::{
    core::{
        ids::TabId,
        result::{Error, ErrorCode, Result},
    },
    model::containers::ContainerChoice,
};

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
    choose_container: Option<OpenInContainer>,
}

impl TabCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            sleep: field!(record, KrBrowser, sleep_tab).flatten(),
            reset_pinned: field!(record, KrBrowser, reset_pinned_tab).flatten(),
            open_in_container: field!(record, KrBrowser, new_tab_in_container).flatten(),
            choose_container: field!(record, KrBrowser, set_next_tab_container).flatten(),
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

    pub(crate) const fn can_choose_container(&self) -> bool {
        self.tabs.choose_container.is_some()
    }

    pub(crate) fn sleep_tab(&self, cx: &mut App, tab: TabId) {
        self.run_on_tab(cx, self.tabs.sleep, tab);
    }

    pub(crate) fn reset_pinned_tab(&self, cx: &mut App, tab: TabId) {
        self.run_on_tab(cx, self.tabs.reset_pinned, tab);
    }

    pub(crate) fn new_tab_in_container(&self, cx: &mut App, choice: &ContainerChoice) {
        if let Err(error) = self.with_container(cx, self.tabs.open_in_container, choice) {
            log::warn!("containers: the browser refused a new tab: {error:?}");
        }
    }

    pub(crate) fn choose_container(&self, cx: &mut App, choice: &ContainerChoice) -> Result {
        self.with_container(cx, self.tabs.choose_container, choice)
    }

    fn with_container(
        &self,
        cx: &mut App,
        callback: Option<OpenInContainer>,
        choice: &ContainerChoice,
    ) -> Result {
        let Some(callback) = callback else {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Container tabs unavailable",
            ));
        };
        let result = host_call(cx, || {
            // SAFETY: The host context is live here and borrows the text for the call.
            unsafe {
                callback(
                    self.context,
                    choice.space.get(),
                    choice.container.profile.get(),
                    borrow_str(&choice.container.id),
                )
            }
        });
        if result == KrResult_KR_OK {
            Ok(())
        } else {
            Err(Error::new(ErrorCode::Platform, "Container tab refused"))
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
