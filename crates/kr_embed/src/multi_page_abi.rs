//! Synchronous host geometry, reducers and revisioned multi-page publications.
#![expect(
    unsafe_code,
    reason = "multi-page records and caller-owned output arrays cross the ABI"
)]

mod chooser;
mod glance;
mod metrics;
mod output;
mod split;

use kr_abi_types::{
    KrMultiPageCapability_KR_MULTI_PAGE_COMPLETE, KrMultiPageCapability_KR_MULTI_PAGE_PLACEMENT,
    KrMultiPageCapability_KR_MULTI_PAGE_SNAP_LAYOUTS, KrRect, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM, KrResult_KR_OK, KrShellUI,
};
use kr_core::{
    core::{geometry::Rect, result::Result},
    state::store::{Changes, Store},
};

use crate::{
    abi_input::status,
    shell::{Shell, guard},
};

pub(super) fn install(ui: &mut KrShellUI) {
    ui.layout_split = Some(split::layout);
    ui.make_split = Some(split::make);
    ui.plan_split_copies = Some(split::plan_copies);
    ui.reduce_split = Some(split::reduce);
    ui.upsert_split_group = Some(split::upsert);
    ui.remove_split_group = Some(split::remove);
    ui.layout_glance = Some(glance::layout);
    ui.layout_glance_card = Some(glance::layout_card);
    ui.reduce_glance = Some(glance::reduce);
    ui.set_glance = Some(glance::set);
    ui.get_multi_page_metrics = Some(metrics::get);
    ui.show_split_chooser = Some(chooser::show);
    ui.show_split_chooser_for_layout = Some(chooser::show_for_layout);
    ui.show_split_options = Some(chooser::show_options);
    ui.multi_page_capabilities = Some(capabilities);
}

extern "C" fn capabilities(_: *mut std::ffi::c_void) -> u32 {
    (KrMultiPageCapability_KR_MULTI_PAGE_COMPLETE
        | KrMultiPageCapability_KR_MULTI_PAGE_SNAP_LAYOUTS
        | KrMultiPageCapability_KR_MULTI_PAGE_PLACEMENT)
        .cast_unsigned()
}

fn abi_rect(rect: Rect) -> KrRect {
    KrRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

fn boundary(operation: impl FnOnce() -> Option<()>) -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, || {
        operation().map_or(KrResult_KR_ERR_INVALID_ARGUMENT, |()| KrResult_KR_OK)
    })
}

fn publish(
    shell: &Shell,
    mutation: impl FnOnce(&mut Store) -> Result<Changes> + 'static,
) -> KrResult {
    let mut mutation = Some(mutation);
    if let Some(result) = shell.try_mutate_session(|store, _| {
        mutation
            .take()
            .map_or((Changes::EMPTY, KrResult_KR_OK), |mutation| {
                apply(store, mutation)
            })
    }) {
        return result;
    }

    // A host callback can synchronously publish while GPUI is leased. Preserve
    // the host's publication order and refresh the native snapshot with the Store.
    if let Some(mutation) = mutation {
        shell.mutate_session(
            move |store, _| apply(store, mutation),
            |_, result, _| {
                if result != KrResult_KR_OK {
                    log::warn!("multi-page: deferred publication returned {result}");
                }
            },
        );
    }
    KrResult_KR_OK
}

fn apply(
    store: &mut Store,
    mutation: impl FnOnce(&mut Store) -> Result<Changes>,
) -> (Changes, KrResult) {
    match mutation(store) {
        Ok(changes) => (changes, KrResult_KR_OK),
        Err(error) => (Changes::EMPTY, status(Err::<(), _>(error))),
    }
}
