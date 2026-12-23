//! Tells the browser where its own popups can attach.

#![expect(unsafe_code, reason = "invokes a size-checked C callback for anchors")]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{
    KrAnchorKind_KR_ANCHOR_ACTION, KrAnchorKind_KR_ANCHOR_ELEMENT, KrAnchorKind_KR_ANCHOR_TAB,
    KrBrowser, KrRect,
};
use kr_core::model::window::{Anchor, AnchorTarget};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type SetAnchor = unsafe extern "C" fn(*mut c_void, u32, u64, KrRect, bool);

pub(super) struct AnchorCalls {
    set: Option<SetAnchor>,
}

impl AnchorCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            set: field!(record, KrBrowser, set_anchor).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// Sends the anchors that changed. The browser forgets one that is no
    /// longer visible.
    pub(crate) fn set_anchors(&self, cx: &mut App, anchors: &[Anchor]) {
        let Some(callback) = self.anchors.set else {
            return;
        };
        for anchor in anchors {
            let (kind, id) = match anchor.target {
                AnchorTarget::Element(element) => (KrAnchorKind_KR_ANCHOR_ELEMENT, element as u64),
                AnchorTarget::Action(action) => (KrAnchorKind_KR_ANCHOR_ACTION, action.get()),
                AnchorTarget::Tab(tab) => (KrAnchorKind_KR_ANCHOR_TAB, tab.get()),
            };
            let bounds = KrRect {
                x: anchor.bounds.x,
                y: anchor.bounds.y,
                width: anchor.bounds.width,
                height: anchor.bounds.height,
            };
            host_call(cx, || {
                // SAFETY: The host context belongs to this live shell.
                unsafe {
                    callback(
                        self.context,
                        kind.cast_unsigned(),
                        id,
                        bounds,
                        anchor.visible,
                    );
                }
            });
        }
    }
}
