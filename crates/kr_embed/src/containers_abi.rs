//! Profile container catalog and tab/space container binding ABI slots
//! (`abi/containers_abi.cpp`).

#![expect(
    unsafe_code,
    reason = "reads size-checked container catalog and binding ABI descriptors"
)]

use std::{ffi::c_void, mem::size_of};

use kr_abi_types::{
    KrContainer, KrContainerCatalog, KrContainerCatalogFlags_KR_CONTAINER_CATALOG_AVAILABLE,
    KrProfileId, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrSpaceId,
    KrStr, KrTabId,
};
use kr_core::{
    core::{
        color::Color,
        ids::{ProfileId, SpaceId, TabId},
    },
    model::containers::{Container, ContainerCatalog, ContainerEdit, ContainerIcon},
    state::store::Changes,
};

use crate::{
    abi_input::{Record, field, owned, records, status, variant},
    spike::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_containers = Some(set_containers);
    table.container_inserted = Some(container_inserted);
    table.container_updated = Some(container_updated);
    table.container_moved = Some(container_moved);
    table.container_removed = Some(container_removed);
    table.upsert_runtime_container = Some(upsert_runtime_container);
    table.set_tab_container = Some(set_tab_container);
    table.set_space_default_container = Some(set_space_default_container);
}

fn read_container(record: &Record<'_, KrContainer>) -> Option<Container> {
    let (Some(id), Some(name), Some(icon), Some(color)) = (
        field!(record, KrContainer, id),
        field!(record, KrContainer, name),
        field!(record, KrContainer, icon),
        field!(record, KrContainer, color),
    ) else {
        return None;
    };
    let icon = variant(
        icon,
        &[
            ContainerIcon::Personal,
            ContainerIcon::Work,
            ContainerIcon::Shopping,
            ContainerIcon::Social,
            ContainerIcon::Events,
            ContainerIcon::Banking,
            ContainerIcon::Star,
            ContainerIcon::Travel,
            ContainerIcon::School,
            ContainerIcon::Private,
            ContainerIcon::Messaging,
        ],
    )?;
    // SAFETY: Both descriptors remain valid for the duration of the ABI call.
    let (id, name) = (unsafe { owned(id) }?, unsafe { owned(name) }?);
    Some(Container {
        id,
        name,
        icon,
        color: Color(color),
    })
}

unsafe extern "C" fn set_containers(
    handle: *mut c_void,
    input: *const KrContainerCatalog,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the catalog record readable for this call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(raw_profile), Some(flags), Some(items), Some(count), Some(item_size)) = (
            field!(record, KrContainerCatalog, profile),
            field!(record, KrContainerCatalog, flags),
            field!(record, KrContainerCatalog, items),
            field!(record, KrContainerCatalog, count),
            field!(record, KrContainerCatalog, item_size),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(profile) = ProfileId::from_raw(raw_profile) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let available =
            (flags & KrContainerCatalogFlags_KR_CONTAINER_CATALOG_AVAILABLE as u32) != 0;
        let minimum = size_of::<KrContainer>();
        // SAFETY: The host keeps the item array readable for this call.
        let Some(iter) = (unsafe { records(items, count, item_size, minimum) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let mut entries = Vec::with_capacity(count);
        for item in iter {
            let Some(item_record) = item else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            let Some(container) = read_container(&item_record) else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            entries.push(container);
        }
        let catalog = ContainerCatalog { available, entries };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.set_container_catalog(profile, catalog.clone()) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_container_catalog(profile, catalog)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(
            shell
                .store
                .borrow_mut()
                .set_container_catalog(profile, catalog),
        )
    })
}

unsafe extern "C" fn container_inserted(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    index: usize,
    input: *const KrContainer,
) -> KrResult {
    edit_container(handle, raw_profile, ContainerEdit::Create, index, input)
}

unsafe extern "C" fn container_updated(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    input: *const KrContainer,
) -> KrResult {
    edit_container(handle, raw_profile, ContainerEdit::Update, 0, input)
}

unsafe extern "C" fn container_moved(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    id: KrStr,
    to_index: usize,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(profile) = ProfileId::from_raw(raw_profile) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the id bytes live for this call.
        let Some(id) = (unsafe { owned(id) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let value = Container {
            id,
            ..Container::default()
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.edit_container_catalog(
                    profile,
                    ContainerEdit::Move,
                    value.clone(),
                    to_index,
                ) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .edit_container_catalog(profile, ContainerEdit::Move, value, to_index)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().edit_container_catalog(
            profile,
            ContainerEdit::Move,
            value,
            to_index,
        ))
    })
}

unsafe extern "C" fn container_removed(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    id: KrStr,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(profile) = ProfileId::from_raw(raw_profile) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the id bytes live for this call.
        let Some(id) = (unsafe { owned(id) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let value = Container {
            id,
            ..Container::default()
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.edit_container_catalog(profile, ContainerEdit::Remove, value.clone(), 0)
                {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .edit_container_catalog(profile, ContainerEdit::Remove, value, 0)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(shell.store.borrow_mut().edit_container_catalog(
            profile,
            ContainerEdit::Remove,
            value,
            0,
        ))
    })
}

unsafe extern "C" fn upsert_runtime_container(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    input: *const KrContainer,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(profile) = ProfileId::from_raw(raw_profile) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the record readable for this call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(container) = read_container(&record) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if shell
                .try_mutate_session(|store, _| {
                    (
                        store.upsert_runtime_container(profile, container.clone()),
                        (),
                    )
                })
                .is_some()
            {
                return KrResult_KR_OK;
            }
            shell.mutate_session_changes(move |store| {
                store.upsert_runtime_container(profile, container)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _ = shell
                .store
                .borrow_mut()
                .upsert_runtime_container(profile, container);
            KrResult_KR_OK
        }
    })
}

unsafe extern "C" fn set_tab_container(
    handle: *mut c_void,
    raw_tab: KrTabId,
    raw_profile: KrProfileId,
    id: KrStr,
) -> KrResult {
    with_result(handle, |shell| {
        let (Some(tab), Some(profile)) =
            (TabId::from_raw(raw_tab), ProfileId::from_raw(raw_profile))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the id bytes live for this call.
        let Some(id) = (unsafe { owned(id) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        log::debug!(
            target: "krypton_ui::containers",
            "tab {tab} in a container: {}",
            !id.is_empty()
        );
        #[cfg(feature = "embed-shell")]
        {
            if let Some(()) = shell.try_mutate_session(|store, _| {
                (store.bind_tab_container(tab, profile, id.clone()), ())
            }) {
                return KrResult_KR_OK;
            }
            shell.mutate_session_changes(move |store| store.bind_tab_container(tab, profile, id));
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _ = shell
                .store
                .borrow_mut()
                .bind_tab_container(tab, profile, id);
            KrResult_KR_OK
        }
    })
}

unsafe extern "C" fn set_space_default_container(
    handle: *mut c_void,
    raw_space: KrSpaceId,
    raw_profile: KrProfileId,
    id: KrStr,
) -> KrResult {
    with_result(handle, |shell| {
        let (Some(space), Some(profile)) = (
            SpaceId::from_raw(raw_space),
            ProfileId::from_raw(raw_profile),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the id bytes live for this call.
        let Some(id) = (unsafe { owned(id) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(()) = shell.try_mutate_session(|store, _| {
                (
                    store.set_space_default_container(space, profile, id.clone()),
                    (),
                )
            }) {
                return KrResult_KR_OK;
            }
            shell.mutate_session_changes(move |store| {
                store.set_space_default_container(space, profile, id)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _ = shell
                .store
                .borrow_mut()
                .set_space_default_container(space, profile, id);
            KrResult_KR_OK
        }
    })
}

fn edit_container(
    handle: *mut c_void,
    raw_profile: KrProfileId,
    edit: ContainerEdit,
    index: usize,
    input: *const KrContainer,
) -> KrResult {
    with_result(handle, |shell| {
        let Some(profile) = ProfileId::from_raw(raw_profile) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the record readable for this call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(container) = read_container(&record) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        #[cfg(feature = "embed-shell")]
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.edit_container_catalog(profile, edit, container.clone(), index) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .edit_container_catalog(profile, edit, container, index)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        status(
            shell
                .store
                .borrow_mut()
                .edit_container_catalog(profile, edit, container, index),
        )
    })
}
