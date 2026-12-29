//! Split publication, reducers and pane placement.

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

use kr_abi_types::{
    KrDividerBounds, KrPaneBounds, KrRect, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT,
    KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrSplitCopyMember, KrSplitCopyPlan,
    KrSplitCopyRequest, KrSplitCreateRequest, KrSplitEdit, KrSplitGeometry, KrSplitGroup,
    KrSplitLayout, KrSplitLayoutRequest, KrSplitMember, KrSplitWeight, KrTab,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{SpaceId, SplitGroupId, TabId},
        result::Result,
    },
    metrics::multi_page::{PANE_HEADER_HEIGHT, PANE_HEADER_WIDTH},
    model::multi_page::{
        glance::pane_header_bounds,
        split::{
            MAX_SPLIT_DIVIDERS, MAX_SPLIT_MEMBERS, SplitCopyTab, SplitEdit, SplitGroup,
            SplitLayout, SplitSide, SplitSource, make_split, plan_split_copies, reduce_split,
        },
        split_layout::{DividerAxis, layout_split},
    },
    state::store::{Changes, Store},
};

use crate::{
    abi_input::{Record, field, records, rect, variant},
    shell::{Shell, with_result},
};

use super::{
    abi_rect, boundary,
    output::{Output, Rows, put},
};

const MEMBER_MIN: usize = offset_of!(KrSplitMember, tab) + size_of::<u64>();
const WEIGHT_MIN: usize = offset_of!(KrSplitWeight, value) + size_of::<f32>();
const GROUP_MIN: usize = offset_of!(KrSplitGroup, weight_size) + size_of::<usize>();

pub(super) fn read_layout(raw: KrSplitLayout) -> Option<SplitLayout> {
    variant(
        u32::try_from(raw).ok()?,
        &[
            SplitLayout::Columns,
            SplitLayout::Rows,
            SplitLayout::Grid,
            SplitLayout::WideLeft,
            SplitLayout::WideRight,
            SplitLayout::WideCenter,
            SplitLayout::MainLeft,
            SplitLayout::MainRight,
            SplitLayout::MainTop,
            SplitLayout::MainBottom,
            SplitLayout::Custom,
        ],
    )
}

unsafe fn read_members(
    data: *const KrSplitMember,
    count: usize,
    stride: usize,
    slots: &mut [TabId; MAX_SPLIT_MEMBERS],
) -> Option<()> {
    if !(2..=MAX_SPLIT_MEMBERS).contains(&count) {
        return None;
    }
    // SAFETY: Caller owns the described member array until return.
    let rows = unsafe { records(data, count, stride, MEMBER_MIN) }?;
    for (slot, row) in slots.iter_mut().zip(rows) {
        *slot = TabId::from_raw(field!(row?, KrSplitMember, tab)?)?;
    }
    Some(())
}

unsafe fn read_group(input: *const KrSplitGroup) -> Option<SplitGroup> {
    // SAFETY: Caller owns the size-prefixed group until return.
    let input = unsafe { Record::new(input) }?;
    let active = TabId::from_raw(field!(input, KrSplitGroup, active_tab)?)?;
    let count = field!(input, KrSplitGroup, member_count)?;
    let mut members = [active; MAX_SPLIT_MEMBERS];
    let data = field!(input, KrSplitGroup, members)?;
    let stride = field!(input, KrSplitGroup, member_size)?;
    // SAFETY: The descriptor identifies a call-scoped member array.
    unsafe { read_members(data, count, stride, &mut members) }?;
    if field!(input, KrSplitGroup, weight_count)? != MAX_SPLIT_DIVIDERS {
        return None;
    }
    let data = field!(input, KrSplitGroup, weights)?;
    let stride = field!(input, KrSplitGroup, weight_size)?;
    // SAFETY: The descriptor identifies a call-scoped divider weight array.
    let rows = unsafe { records(data, MAX_SPLIT_DIVIDERS, stride, WEIGHT_MIN) }?;
    let mut weights = [0.5; MAX_SPLIT_DIVIDERS];
    for (weight, row) in weights.iter_mut().zip(rows) {
        *weight = field!(row?, KrSplitWeight, value)?;
    }
    SplitGroup::from_publication(
        SplitGroupId::from_raw(field!(input, KrSplitGroup, id)?)?,
        SpaceId::from_raw(field!(input, KrSplitGroup, space)?),
        field!(input, KrSplitGroup, revision)?,
        read_layout(field!(input, KrSplitGroup, layout)?)?,
        field!(input, KrSplitGroup, topology).unwrap_or_default(),
        members.split_at(count).0,
        active,
        weights,
    )
    .ok()
}

unsafe fn write_group(output: *mut KrSplitGroup, result: Option<&SplitGroup>) -> Option<()> {
    // SAFETY: Caller supplies the initialized output descriptor and buffers.
    let descriptor = unsafe { Record::new(output) }?;
    let tabs = result.map_or(&[][..], SplitGroup::tabs);
    if field!(descriptor, KrSplitGroup, member_count)? < tabs.len()
        || field!(descriptor, KrSplitGroup, weight_count)? < MAX_SPLIT_DIVIDERS
    {
        return None;
    }
    let members = field!(descriptor, KrSplitGroup, members)?;
    let member_stride = field!(descriptor, KrSplitGroup, member_size)?;
    let weights = field!(descriptor, KrSplitGroup, weights)?;
    let weight_stride = field!(descriptor, KrSplitGroup, weight_size)?;
    // SAFETY: The descriptor's initialized row prefixes identify writable storage.
    let member_rows = unsafe {
        Rows::<_, MAX_SPLIT_MEMBERS>::new(members, tabs.len(), member_stride, MEMBER_MIN)
    }?;
    // SAFETY: The descriptor's weight buffer is writable and disjoint.
    let weight_rows = unsafe {
        Rows::<_, MAX_SPLIT_DIVIDERS>::new(weights, MAX_SPLIT_DIVIDERS, weight_stride, WEIGHT_MIN)
    }?;
    // SAFETY: The output descriptor is writable through the declared prefix.
    let output = unsafe { Output::new(output, GROUP_MIN) }?;
    member_rows.write(tabs.iter().map(|tab| KrSplitMember {
        struct_size: size_of::<KrSplitMember>(),
        tab: tab.get(),
    }));
    weight_rows.write(
        result
            .map_or([0.5; MAX_SPLIT_DIVIDERS], |group| group.weights)
            .map(|value| KrSplitWeight {
                struct_size: size_of::<KrSplitWeight>(),
                value,
            }),
    );
    output.write(&KrSplitGroup {
        struct_size: size_of::<KrSplitGroup>(),
        id: result.map_or(0, |group| group.id.get()),
        space: result.and_then(|group| group.space).map_or(0, SpaceId::get),
        revision: result.map_or(0, |group| group.revision),
        layout: result.map_or(SplitLayout::Columns, |group| group.layout) as KrSplitLayout,
        active_tab: result.map_or(0, |group| group.active.get()),
        members,
        member_count: tabs.len(),
        member_size: member_stride,
        weights,
        weight_count: MAX_SPLIT_DIVIDERS,
        weight_size: weight_stride,
        topology: result.map_or(0, |group| group.topology),
        reserved: 0,
    });
    Some(())
}

pub(super) unsafe extern "C" fn make(
    _: *mut c_void,
    request: *const KrSplitCreateRequest,
    output: *mut KrSplitGroup,
) -> KrResult {
    boundary(|| {
        // SAFETY: The host owns the readable request prefix for the call.
        let request = unsafe { Record::new(request) }?;
        let active = TabId::from_raw(field!(request, KrSplitCreateRequest, active_tab)?)?;
        let mut members = [active; MAX_SPLIT_MEMBERS];
        let count = field!(request, KrSplitCreateRequest, member_count)?;
        let data = field!(request, KrSplitCreateRequest, members)?;
        let stride = field!(request, KrSplitCreateRequest, member_size)?;
        // SAFETY: The request describes readable storage for the member array.
        unsafe { read_members(data, count, stride, &mut members) }?;
        let group = make_split(
            SplitGroupId::from_raw(field!(request, KrSplitCreateRequest, id)?)?,
            SpaceId::from_raw(field!(request, KrSplitCreateRequest, space)?),
            members.split_at(count).0,
            active,
            read_layout(field!(request, KrSplitCreateRequest, layout)?)?,
        )
        .ok()?;
        // SAFETY: The output and its buffers are caller-owned for the call.
        unsafe { write_group(output, Some(&group)) }
    })
}

fn read_copy_tab(row: &Record<'_, KrTab>) -> Option<SplitCopyTab> {
    Some(SplitCopyTab {
        id: TabId::from_raw(field!(row, KrTab, id)?)?,
        space: SpaceId::from_raw(field!(row, KrTab, space)?),
        flags: Flags::from_bits(field!(row, KrTab, flags)?),
    })
}

pub(super) unsafe extern "C" fn plan_copies(
    _: *mut c_void,
    request: *const KrSplitCopyRequest,
    output: *mut KrSplitCopyPlan,
) -> KrResult {
    boundary(|| {
        // SAFETY: The host owns the request and output prefixes for the call.
        let request = unsafe { Record::new(request) }?;
        // SAFETY: The initialized output descriptor includes the storage capacity.
        let descriptor = unsafe { Record::new(output) }?;
        let count = field!(request, KrSplitCopyRequest, count)?;
        if !(2..=MAX_SPLIT_MEMBERS).contains(&count)
            || field!(descriptor, KrSplitCopyPlan, count)? < count
        {
            return None;
        }
        let tabs = field!(request, KrSplitCopyRequest, tabs)?;
        let stride = field!(request, KrSplitCopyRequest, tab_size)?;
        // SAFETY: The request describes readable tab prefixes through flags.
        let mut rows = unsafe {
            records(
                tabs,
                count,
                stride,
                offset_of!(KrTab, flags) + size_of::<u32>(),
            )
        }?;
        let first = read_copy_tab(&rows.next()??)?;
        let mut selected = [first; MAX_SPLIT_MEMBERS];
        for (slot, row) in selected.iter_mut().skip(1).zip(rows) {
            *slot = read_copy_tab(&row?)?;
        }
        let space = SpaceId::from_raw(field!(request, KrSplitCopyRequest, space)?);
        let result = plan_split_copies(selected.split_at(count).0, space).ok()?;
        let members = field!(descriptor, KrSplitCopyPlan, members)?;
        let stride = field!(descriptor, KrSplitCopyPlan, member_size)?;
        // SAFETY: The output descriptor supplies writable copy rows.
        let storage = unsafe {
            Rows::<_, MAX_SPLIT_MEMBERS>::new(
                members,
                count,
                stride,
                offset_of!(KrSplitCopyMember, copy) + size_of::<bool>(),
            )
        }?;
        // SAFETY: The caller owns the writable output record.
        let output = unsafe {
            Output::new(
                output,
                offset_of!(KrSplitCopyPlan, pinned) + size_of::<bool>(),
            )
        }?;
        storage.write(result.sources().iter().map(|source| {
            let (id, copy) = match *source {
                SplitSource::Copy(id) => (id, true),
                SplitSource::Original(id) => (id, false),
            };
            KrSplitCopyMember {
                struct_size: size_of::<KrSplitCopyMember>(),
                source: id.get(),
                copy,
            }
        }));
        put!(output, KrSplitCopyPlan, count, count);
        put!(output, KrSplitCopyPlan, pinned, result.pinned);
        Some(())
    })
}

fn read_edit(edit: &Record<'_, KrSplitEdit>) -> Option<SplitEdit> {
    use kr_abi_types::{
        KrSplitEditKind_KR_SPLIT_ACTIVATE as KR_SPLIT_ACTIVATE,
        KrSplitEditKind_KR_SPLIT_DETACH as KR_SPLIT_DETACH,
        KrSplitEditKind_KR_SPLIT_INSERT as KR_SPLIT_INSERT,
        KrSplitEditKind_KR_SPLIT_MOVE as KR_SPLIT_MOVE,
        KrSplitEditKind_KR_SPLIT_PLACE as KR_SPLIT_PLACE,
        KrSplitEditKind_KR_SPLIT_RESIZE as KR_SPLIT_RESIZE,
        KrSplitEditKind_KR_SPLIT_SET_LAYOUT as KR_SPLIT_SET_LAYOUT,
        KrSplitEditKind_KR_SPLIT_SET_WORKSPACE as KR_SPLIT_SET_WORKSPACE,
        KrSplitEditKind_KR_SPLIT_UNSPLIT as KR_SPLIT_UNSPLIT,
    };
    let weight = field!(edit, KrSplitEdit, weight)?;
    let tab = || TabId::from_raw(field!(edit, KrSplitEdit, tab)?);
    let index = || field!(edit, KrSplitEdit, index);
    let space = SpaceId::from_raw(field!(edit, KrSplitEdit, space)?);
    Some(match field!(edit, KrSplitEdit, kind)? {
        KR_SPLIT_ACTIVATE => SplitEdit::Activate(tab()?),
        KR_SPLIT_SET_LAYOUT => SplitEdit::Layout(read_layout(field!(edit, KrSplitEdit, layout)?)?),
        KR_SPLIT_INSERT => SplitEdit::Insert {
            tab: tab()?,
            space,
            index: index()?,
        },
        KR_SPLIT_DETACH => SplitEdit::Detach(tab()?),
        KR_SPLIT_MOVE => SplitEdit::Move {
            tab: tab()?,
            index: index()?,
        },
        KR_SPLIT_PLACE => SplitEdit::Place {
            tab: tab()?,
            space,
            target: TabId::from_raw(field!(edit, KrSplitEdit, target)?),
            side: variant(
                field!(edit, KrSplitEdit, side)?,
                &[
                    SplitSide::Start,
                    SplitSide::End,
                    SplitSide::Top,
                    SplitSide::Bottom,
                    SplitSide::Center,
                ],
            )?,
        },
        KR_SPLIT_RESIZE => SplitEdit::Resize {
            divider: index()?,
            weight,
        },
        KR_SPLIT_UNSPLIT => SplitEdit::Unsplit,
        KR_SPLIT_SET_WORKSPACE => SplitEdit::Workspace(space?),
        _ => return None,
    })
}

pub(super) unsafe extern "C" fn reduce(
    _: *mut c_void,
    group: *const KrSplitGroup,
    edit: *const KrSplitEdit,
    output: *mut KrSplitGroup,
) -> KrResult {
    boundary(|| {
        // SAFETY: Caller owns the readable group and member/weight arrays.
        let group = unsafe { read_group(group) }?;
        // SAFETY: Caller owns the readable edit prefix.
        let edit = unsafe { Record::new(edit) }?;
        let revision = field!(edit, KrSplitEdit, revision)?;
        let result = reduce_split(&group, revision, read_edit(&edit)?).ok()?;
        // SAFETY: The caller provides a writable descriptor and disjoint rows.
        unsafe { write_group(output, result.as_ref()) }
    })
}

pub(super) unsafe extern "C" fn layout(
    _: *mut c_void,
    request: *const KrSplitLayoutRequest,
    output: *mut KrSplitGeometry,
) -> KrResult {
    boundary(|| {
        // SAFETY: Request and output prefixes are initialized by the caller.
        let request = unsafe { Record::new(request) }?;
        // SAFETY: The initialized output descriptor describes its buffers.
        let descriptor = unsafe { Record::new(output) }?;
        let group = field!(request, KrSplitLayoutRequest, group)?;
        // SAFETY: The request describes a readable group and readable rows.
        let group = unsafe { read_group(group) }?;
        let result = layout_split(
            &group,
            rect(field!(request, KrSplitLayoutRequest, page)?)?,
            field!(request, KrSplitLayoutRequest, divider_width)?,
            field!(request, KrSplitLayoutRequest, right_to_left)?,
        )
        .ok()?;
        let pane_count = result.panes().len();
        let divider_count = result.dividers().len();
        if field!(descriptor, KrSplitGeometry, pane_count)? < pane_count
            || field!(descriptor, KrSplitGeometry, divider_count)? < divider_count
        {
            return None;
        }
        let panes = field!(descriptor, KrSplitGeometry, panes)?;
        let pane_stride = field!(descriptor, KrSplitGeometry, pane_size)?;
        let dividers = field!(descriptor, KrSplitGeometry, dividers)?;
        let divider_stride = field!(descriptor, KrSplitGeometry, divider_size)?;
        // SAFETY: The descriptor identifies writable slots for pane rectangles.
        let pane_rows = unsafe {
            Rows::<_, MAX_SPLIT_MEMBERS>::new(
                panes,
                pane_count,
                pane_stride,
                offset_of!(KrPaneBounds, bounds) + size_of::<KrRect>(),
            )
        }?;
        // SAFETY: The descriptor identifies disjoint writable divider slots.
        let divider_rows = unsafe {
            Rows::<_, MAX_SPLIT_DIVIDERS>::new(
                dividers,
                divider_count,
                divider_stride,
                offset_of!(KrDividerBounds, horizontal) + size_of::<bool>(),
            )
        }?;
        // SAFETY: The caller's output descriptor is writable.
        let output = unsafe {
            Output::new(
                output,
                offset_of!(KrSplitGeometry, divider_size) + size_of::<usize>(),
            )
        }?;
        pane_rows.write(
            group
                .tabs()
                .iter()
                .zip(result.panes())
                .map(|(tab, &bounds)| KrPaneBounds {
                    struct_size: size_of::<KrPaneBounds>(),
                    tab: tab.get(),
                    bounds: abi_rect(bounds),
                    controls: abi_rect(pane_header_bounds(
                        bounds,
                        PANE_HEADER_WIDTH,
                        PANE_HEADER_HEIGHT,
                    )),
                }),
        );
        divider_rows.write(
            result
                .dividers()
                .iter()
                .zip(0_u32..)
                .map(|(divider, index)| KrDividerBounds {
                    struct_size: size_of::<KrDividerBounds>(),
                    bounds: abi_rect(divider.bounds),
                    available: abi_rect(divider.available),
                    index,
                    horizontal: divider.axis == DividerAxis::Rows,
                }),
        );
        put!(output, KrSplitGeometry, pane_count, pane_count);
        put!(output, KrSplitGeometry, divider_count, divider_count);
        Some(())
    })
}

pub(super) unsafe extern "C" fn upsert(
    handle: *mut c_void,
    group: *const KrSplitGroup,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the readable group and its arrays until return.
        let Some(group) = (unsafe { read_group(group) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (splits, _, snaps) = shell.host.multi_page_capabilities();
        if !splits || (group.layout.is_snap() && !snaps) {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        publish_split(shell, move |store| store.upsert_split_group(group))
    })
}

pub(super) extern "C" fn remove(handle: *mut c_void, id: u64, revision: u64) -> KrResult {
    with_result(handle, |shell| {
        if !shell.host.multi_page_capabilities().0 {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        let Some(id) = SplitGroupId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish_split(shell, move |store| store.remove_split_group(id, revision))
    })
}

fn publish_split(
    shell: &Shell,
    mutation: impl FnOnce(&mut Store) -> Result<Changes> + 'static,
) -> KrResult {
    shell
        .publish_chrome_data(
            move |store| super::apply(store, mutation),
            |result| {
                if result != KrResult_KR_OK {
                    log::warn!("multi-page: deferred split publication returned {result}");
                }
            },
        )
        .unwrap_or(KrResult_KR_OK)
}
