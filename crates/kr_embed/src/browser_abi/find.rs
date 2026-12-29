//! What the user did in the bar that searches the page.

#![expect(unsafe_code, reason = "invokes size-checked C callbacks")]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrFindAction, KrFindActionKind, KrFindActionKind_KR_FIND_ACTIVATE,
    KrFindActionKind_KR_FIND_CLOSE, KrFindActionKind_KR_FIND_FOCUS, KrFindActionKind_KR_FIND_NEXT,
    KrFindActionKind_KR_FIND_PREVIOUS, KrFindActionKind_KR_FIND_SCROLL,
    KrFindActionKind_KR_FIND_SEARCH, KrFindActionKind_KR_FIND_UNAVAILABLE,
};
use kr_core::model::find_bar::{FindAction, FindQuery};

use super::{BrowserCallbacks, borrow_str};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

type FindActionFn = unsafe extern "C" fn(*mut c_void, *const KrFindAction);

pub(super) struct FindCalls {
    find_action: Option<FindActionFn>,
}

impl FindCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            find_action: field!(record, KrBrowser, find_action).flatten(),
        }
    }
}

fn describe(action: &FindAction) -> (KrFindActionKind, u32, Option<&FindQuery>) {
    match action {
        FindAction::Search(query) => (KrFindActionKind_KR_FIND_SEARCH, 0, Some(query)),
        FindAction::Next {
            query,
            skip_visible,
        } => (
            KrFindActionKind_KR_FIND_NEXT,
            u32::from(*skip_visible),
            Some(query),
        ),
        FindAction::Previous(query) => (KrFindActionKind_KR_FIND_PREVIOUS, 0, Some(query)),
        FindAction::Close => (KrFindActionKind_KR_FIND_CLOSE, 0, None),
        FindAction::Activate => (KrFindActionKind_KR_FIND_ACTIVATE, 0, None),
        FindAction::Scroll(to) => (KrFindActionKind_KR_FIND_SCROLL, *to as u32, None),
        FindAction::Focus(focused) => (KrFindActionKind_KR_FIND_FOCUS, u32::from(*focused), None),
        FindAction::Unavailable => (KrFindActionKind_KR_FIND_UNAVAILABLE, 0, None),
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_find(&self) -> bool {
        self.find.find_action.is_some()
    }

    pub(crate) fn find_action(&self, cx: &mut App, action: &FindAction) {
        let Some(callback) = self.find.find_action else {
            return;
        };
        let (kind, value, query) = describe(action);
        let record = KrFindAction {
            struct_size: size_of::<KrFindAction>(),
            kind: kind.cast_unsigned(),
            value,
            options: query.map_or(0, |query| query.options.bits()),
            reserved: 0,
            text: borrow_str(query.map_or("", |query| &query.text)),
        };
        host_call(cx, || {
            // SAFETY: The context is live and the record outlives the call.
            unsafe { callback(self.context, &raw const record) };
        });
    }
}
