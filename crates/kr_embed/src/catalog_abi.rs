//! Scoped session updates for catalogs that do not affect native placement.

#[cfg(feature = "embed-shell")]
use gpui::Context;
use kr_abi_types::KrResult;
#[cfg(feature = "embed-shell")]
use kr_abi_types::KrResult_KR_OK;
use kr_core::{
    core::result::Result,
    state::store::{Changes, Store},
};
#[cfg(feature = "embed-shell")]
use kr_shell::ShellSession;

use crate::{abi_input::status, spike::Shell};

pub(super) fn publish(
    shell: &Shell,
    mutation: impl FnOnce(&mut Store) -> Result<Changes> + 'static,
) -> KrResult {
    #[cfg(feature = "embed-shell")]
    {
        publish_then(shell, mutation, |_, _| {})
    }
    #[cfg(not(feature = "embed-shell"))]
    status(mutation(&mut shell.store.borrow_mut()))
}

#[cfg(feature = "embed-shell")]
pub(super) fn publish_then(
    shell: &Shell,
    mutation: impl FnOnce(&mut Store) -> Result<Changes> + 'static,
    after: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
) -> KrResult {
    let mut update = Some(
        move |session: &mut ShellSession, cx: &mut Context<ShellSession>| {
            let result = session.update_catalog_store(cx, |store| apply(store, mutation));
            if result == KrResult_KR_OK {
                after(session, cx);
            }
            result
        },
    );
    if let Some(result) = shell.try_update_catalog(|session, cx| {
        update
            .take()
            .map_or(KrResult_KR_OK, |update| update(session, cx))
    }) {
        return result;
    }
    if let Some(update) = update {
        shell.queue_catalog_update(move |session, cx| {
            let result = update(session, cx);
            if result != KrResult_KR_OK {
                log::warn!("embed: deferred catalog mutation returned {result}");
            }
        });
    }
    KrResult_KR_OK
}

#[cfg(feature = "embed-shell")]
fn apply(
    store: &mut Store,
    mutation: impl FnOnce(&mut Store) -> Result<Changes>,
) -> (Changes, KrResult) {
    match mutation(store) {
        Ok(changes) => (changes, KrResult_KR_OK),
        Err(error) => (Changes::EMPTY, status(Err::<(), _>(error))),
    }
}
