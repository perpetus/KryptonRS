//! ABI entry points for the split selection dialog and pane arrangement popup.

use std::ffi::c_void;

use kr_abi_types::{
    KrRect, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED,
    KrResult_KR_OK, KrSplitLayout,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId, result::Result},
    model::multi_page::split::SplitLayout,
};
use kr_shell::ShellSession;

use crate::{
    abi_input::{rect, status},
    spike::{Shell, with_result},
};

pub(super) extern "C" fn show(handle: *mut c_void) -> KrResult {
    with_result(handle, |shell| choose(shell, None))
}

pub(super) extern "C" fn show_for_layout(handle: *mut c_void, layout: KrSplitLayout) -> KrResult {
    with_result(handle, |shell| {
        super::split::read_layout(layout).map_or(KrResult_KR_ERR_UNSUPPORTED, |layout| {
            choose(shell, Some(layout))
        })
    })
}

pub(super) extern "C" fn show_options(
    handle: *mut c_void,
    raw_tab: u64,
    anchor: KrRect,
) -> KrResult {
    with_result(handle, |shell| {
        let (Some(tab), Some(anchor)) = (TabId::from_raw(raw_tab), rect(anchor)) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if !shell.host.multi_page_capabilities().0 {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        dispatch(shell, Request::Options(tab, anchor))
    })
}

fn choose(shell: &Shell, layout: Option<SplitLayout>) -> KrResult {
    let (splits, _, snap) = shell.host.multi_page_capabilities();
    if !splits || layout.is_some_and(|layout| layout.is_snap() && !snap) {
        return KrResult_KR_ERR_UNSUPPORTED;
    }
    dispatch(shell, Request::Selection(layout))
}

#[derive(Clone, Copy)]
enum Request {
    Selection(Option<SplitLayout>),
    Options(TabId, Rect),
}

impl Request {
    fn apply(self, session: &mut ShellSession, cx: &mut gpui::Context<ShellSession>) -> Result {
        match self {
            Self::Selection(layout) => session.show_split_chooser(layout, cx),
            Self::Options(tab, anchor) => session.show_split_options(tab, anchor, cx),
        }
    }
}

fn dispatch(shell: &Shell, request: Request) -> KrResult {
    if let Some(result) = shell.try_update_catalog(|session, cx| status(request.apply(session, cx)))
    {
        return result;
    }
    shell.queue_catalog_update(move |session, cx| {
        if let Err(error) = request.apply(session, cx) {
            log::debug!("multi-page: deferred split request rejected: {error}");
        }
    });
    KrResult_KR_OK
}
