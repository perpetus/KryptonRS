//! Tells the browser about a tab dragged over its page.

#![expect(unsafe_code, reason = "invokes a size-checked C callback")]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrTabPageDrag, KrTabPageDragPhase_KR_TAB_PAGE_DRAG_CANCEL,
    KrTabPageDragPhase_KR_TAB_PAGE_DRAG_DROP, KrTabPageDragPhase_KR_TAB_PAGE_DRAG_MOVE,
};
use kr_core::model::multi_page::page_drag::{TabPageDrag, TabPageDragPhase};

use super::BrowserCallbacks;
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

pub(super) struct PageDragCalls {
    drag: Option<unsafe extern "C" fn(*mut c_void, *const KrTabPageDrag) -> bool>,
}

impl PageDragCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            drag: field!(record, KrBrowser, drag_tab_over_page).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) fn drag_tab_over_page(&self, cx: &mut App, drag: &TabPageDrag) -> bool {
        let Some(callback) = self.page_drag.drag else {
            return false;
        };
        let phase = match drag.phase {
            TabPageDragPhase::Move => KrTabPageDragPhase_KR_TAB_PAGE_DRAG_MOVE,
            TabPageDragPhase::Drop => KrTabPageDragPhase_KR_TAB_PAGE_DRAG_DROP,
            TabPageDragPhase::Cancel => KrTabPageDragPhase_KR_TAB_PAGE_DRAG_CANCEL,
        };
        let payload = KrTabPageDrag {
            struct_size: size_of::<KrTabPageDrag>(),
            tab: drag.tab.get(),
            phase: phase.cast_unsigned(),
            x: drag.point.x,
            y: drag.point.y,
        };
        host_call(cx, || {
            // SAFETY: The host context is live here and borrows the record for the call.
            unsafe { callback(self.context, &raw const payload) }
        })
    }
}
