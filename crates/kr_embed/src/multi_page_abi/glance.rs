//! Glance state and geometry, including the older toolbar-based ABI layout.

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

use kr_abi_types::{
    KrGlanceEdit, KrGlanceEditKind_KR_GLANCE_CANCEL_CLOSE as KR_GLANCE_CANCEL_CLOSE,
    KrGlanceEditKind_KR_GLANCE_CREATE as KR_GLANCE_CREATE,
    KrGlanceEditKind_KR_GLANCE_DID_CLOSE as KR_GLANCE_DID_CLOSE,
    KrGlanceEditKind_KR_GLANCE_EXPAND as KR_GLANCE_EXPAND,
    KrGlanceEditKind_KR_GLANCE_REQUEST_CLOSE as KR_GLANCE_REQUEST_CLOSE,
    KrGlanceEditKind_KR_GLANCE_REUSE as KR_GLANCE_REUSE,
    KrGlanceEditKind_KR_GLANCE_SPLIT as KR_GLANCE_SPLIT, KrGlanceGeometry,
    KrGlancePhase_KR_GLANCE_CLOSED as KR_GLANCE_CLOSED,
    KrGlancePhase_KR_GLANCE_CLOSING as KR_GLANCE_CLOSING,
    KrGlancePhase_KR_GLANCE_OPEN as KR_GLANCE_OPEN, KrGlanceState, KrRect, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK,
};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    metrics::multi_page::{GLANCE_INSET, GLANCE_LAYOUT, GLANCE_TOOLBAR_HEIGHT},
    model::multi_page::glance::{
        GlanceEdit, GlanceGeometry, GlanceIdentity, GlancePhase, GlanceState, layout_glance,
        layout_glance_with_controls, reduce_glance,
    },
};

use crate::{
    abi_input::{Record, field, rect},
    spike::with_result,
};

use super::{
    abi_rect, boundary,
    output::{Output, put},
    publish,
};

const STATE_MIN: usize = offset_of!(KrGlanceState, departure) + size_of::<u64>();

unsafe fn read_state(input: *const KrGlanceState) -> Option<GlanceState> {
    // SAFETY: The host owns the readable state prefix for this call.
    let input = unsafe { Record::new(input) }?;
    let generation = field!(input, KrGlanceState, generation)?;
    let parent = field!(input, KrGlanceState, parent)?;
    let child = field!(input, KrGlanceState, child)?;
    let departure = field!(input, KrGlanceState, departure)?;
    let kind = field!(input, KrGlanceState, phase)?;
    if kind == KR_GLANCE_CLOSED {
        return (parent == 0 && child == 0 && departure == 0)
            .then(|| GlanceState::closed_at(generation));
    }
    let identity = GlanceIdentity {
        parent: TabId::from_raw(parent)?,
        child: TabId::from_raw(child)?,
        generation,
    };
    let phase = match kind {
        KR_GLANCE_OPEN if departure == 0 => GlancePhase::Open(identity),
        KR_GLANCE_CLOSING => GlancePhase::Closing {
            identity,
            departure: TabId::from_raw(departure),
        },
        _ => return None,
    };
    let mut state = GlanceState::from_active_phase(phase).ok()?;
    if matches!(phase, GlancePhase::Open(_))
        && field!(input, KrGlanceState, prompt_due) == Some(true)
        && let Some(bounds) = field!(input, KrGlanceState, prompt_bounds).and_then(rect)
        && !bounds.is_empty()
    {
        state.prompt_due = true;
        state.prompt_bounds = bounds;
    }
    Some(state)
}

fn read_edit(input: &Record<'_, KrGlanceEdit>) -> Option<GlanceEdit> {
    let parent_members = field!(input, KrGlanceEdit, parent_members)?;
    let identity = GlanceIdentity {
        parent: TabId::from_raw(field!(input, KrGlanceEdit, parent)?)?,
        child: TabId::from_raw(field!(input, KrGlanceEdit, child)?)?,
        generation: field!(input, KrGlanceEdit, generation)?,
    };
    Some(match field!(input, KrGlanceEdit, kind)? {
        KR_GLANCE_CREATE => GlanceEdit::Open(identity),
        KR_GLANCE_REUSE => GlanceEdit::Reuse(identity),
        KR_GLANCE_REQUEST_CLOSE => GlanceEdit::RequestClose {
            identity,
            departure: TabId::from_raw(field!(input, KrGlanceEdit, departure)?),
        },
        KR_GLANCE_CANCEL_CLOSE => GlanceEdit::CancelClose(identity),
        KR_GLANCE_DID_CLOSE => GlanceEdit::Closed(identity),
        KR_GLANCE_EXPAND => GlanceEdit::Expand(identity),
        KR_GLANCE_SPLIT => GlanceEdit::Split {
            identity,
            parent_members,
        },
        _ => return None,
    })
}

pub(super) unsafe extern "C" fn reduce(
    _: *mut c_void,
    input: *const KrGlanceState,
    edit: *const KrGlanceEdit,
    output: *mut KrGlanceState,
) -> KrResult {
    boundary(|| {
        // SAFETY: Both input prefixes remain valid until this callback returns.
        let state = unsafe { read_state(input) }?;
        // SAFETY: The host owns the readable edit record.
        let edit = unsafe { Record::new(edit) }?;
        let result = reduce_glance(state, read_edit(&edit)?).ok()?;
        // SAFETY: The host owns the writable size-prefixed output.
        let output = unsafe { Output::new(output, STATE_MIN) }?;
        let (phase, departure) = match result.phase() {
            GlancePhase::Closed => (KR_GLANCE_CLOSED, 0),
            GlancePhase::Open(_) => (KR_GLANCE_OPEN, 0),
            GlancePhase::Closing { departure, .. } => {
                (KR_GLANCE_CLOSING, departure.map_or(0, TabId::get))
            }
        };
        let (parent, child) = result
            .identity()
            .map_or((0, 0), |id| (id.parent.get(), id.child.get()));
        let open = phase == KR_GLANCE_OPEN;
        put!(output, KrGlanceState, parent, parent);
        put!(output, KrGlanceState, child, child);
        put!(output, KrGlanceState, generation, result.generation());
        put!(output, KrGlanceState, phase, phase);
        put!(output, KrGlanceState, departure, departure);
        put!(output, KrGlanceState, prompt_due, open && result.prompt_due);
        let bounds = if open {
            result.prompt_bounds
        } else {
            Rect::default()
        };
        put!(output, KrGlanceState, prompt_bounds, abi_rect(bounds));
        Some(())
    })
}

unsafe fn write_geometry(output: *mut KrGlanceGeometry, result: GlanceGeometry) -> Option<()> {
    // SAFETY: The host supplies writable storage through the reported prefix.
    let output = unsafe {
        Output::new(
            output,
            offset_of!(KrGlanceGeometry, page) + size_of::<KrRect>(),
        )
    }?;
    output.write(&KrGlanceGeometry {
        struct_size: size_of::<KrGlanceGeometry>(),
        frame: abi_rect(result.frame),
        toolbar: abi_rect(result.toolbar),
        page: abi_rect(result.page),
    });
    Some(())
}

pub(super) unsafe extern "C" fn layout(
    _: *mut c_void,
    parent: KrRect,
    output: *mut KrGlanceGeometry,
) -> KrResult {
    boundary(|| {
        let result = layout_glance(rect(parent)?, GLANCE_INSET, GLANCE_TOOLBAR_HEIGHT).ok()?;
        // SAFETY: The caller owns the writable geometry descriptor.
        unsafe { write_geometry(output, result) }
    })
}

pub(super) unsafe extern "C" fn layout_card(
    handle: *mut c_void,
    parent: KrRect,
    output: *mut KrGlanceGeometry,
) -> KrResult {
    with_result(handle, |shell| {
        let controls_on_left = shell.snapshot().glance_controls_on_left();
        let Some(result) = rect(parent).and_then(|parent| {
            layout_glance_with_controls(parent, GLANCE_LAYOUT, controls_on_left).ok()
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The caller owns the writable geometry descriptor.
        unsafe { write_geometry(output, result) }
            .map_or(KrResult_KR_ERR_INVALID_ARGUMENT, |()| KrResult_KR_OK)
    })
}

pub(super) unsafe extern "C" fn set(handle: *mut c_void, input: *const KrGlanceState) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host owns the state prefix until the callback returns.
        let Some(state) = (unsafe { read_state(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if !shell.host.multi_page_capabilities().1 {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        publish(shell, move |store| store.set_glance(state))
    })
}
