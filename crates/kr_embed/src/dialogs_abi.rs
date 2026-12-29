//! The browser's messages and questions, as it describes them.

#![expect(
    unsafe_code,
    reason = "reads sized dialog records and borrowed ABI strings"
)]

use std::{ffi::c_void, mem::offset_of, mem::size_of};

use kr_abi_types::{
    KrDialog, KrDialogButton, KrDialogButtonFlags_KR_DIALOG_BUTTON_DEFAULT,
    KrDialogButtonFlags_KR_DIALOG_BUTTON_DISABLED, KrDialogButtonFlags_KR_DIALOG_BUTTON_LINK,
    KrDialogButtonFlags_KR_DIALOG_BUTTON_PROMINENT, KrDialogField,
    KrDialogFieldFlags_KR_DIALOG_FIELD_CHECKED, KrDialogFieldFlags_KR_DIALOG_FIELD_DISABLED,
    KrDialogFieldFlags_KR_DIALOG_FIELD_FOOTNOTE, KrDialogFieldFlags_KR_DIALOG_FIELD_SECONDARY,
    KrDialogFieldKind_KR_DIALOG_FIELD_CHECKBOX, KrDialogFieldKind_KR_DIALOG_FIELD_CHOICE,
    KrDialogFieldKind_KR_DIALOG_FIELD_COMMAND, KrDialogFieldKind_KR_DIALOG_FIELD_PARAGRAPH,
    KrDialogFieldKind_KR_DIALOG_FIELD_SEPARATOR, KrDialogFieldKind_KR_DIALOG_FIELD_TEXT,
    KrDialogFlags_KR_DIALOG_ALERT, KrDialogFlags_KR_DIALOG_CLOSE_BUTTON,
    KrDialogFlags_KR_DIALOG_CLOSE_ON_ESCAPE, KrDialogFlags_KR_DIALOG_CLOSE_ON_OUTSIDE_PRESS,
    KrDialogFlags_KR_DIALOG_TAKE_FOCUS, KrDialogId, KrDialogPlacement_KR_DIALOG_ANCHORED,
    KrDialogPlacement_KR_DIALOG_PAGE, KrDialogPlacement_KR_DIALOG_WINDOW, KrDialogSpan,
    KrDialogSpanFlags_KR_DIALOG_SPAN_EMPHASIZED, KrDialogSpanFlags_KR_DIALOG_SPAN_LINK, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellUI,
};
use kr_core::{
    core::ids::{DialogId, ImageId},
    model::browser_dialog::{
        BrowserDialog, DialogButton, DialogButtonRole, DialogControl, DialogDismissal, DialogField,
        DialogPlacement, DialogSpan, DialogText,
    },
};

use crate::{
    abi_input::{Record, field, owned, records, rect, strings, variant},
    shell::{with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_dialog = Some(show_dialog);
    table.dismiss_dialog = Some(dismiss_dialog);
}

unsafe extern "C" fn show_dialog(handle: *mut c_void, input: *const KrDialog) -> KrResult {
    with_result(handle, |shell| {
        // Without the user's answers a dialog could never close.
        if !shell.host.can_answer_dialogs() {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        // SAFETY: The host owns the dialog, its arrays and strings for the call.
        let Some(dialog) = (unsafe { read_dialog(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.defer_session(move |session, cx| session.show_dialog(dialog, cx));
        KrResult_KR_OK
    })
}

extern "C" fn dismiss_dialog(handle: *mut c_void, dialog: KrDialogId) {
    with_shell(handle, (), |shell| {
        if let Some(id) = DialogId::from_raw(dialog) {
            shell.defer_session(move |session, cx| session.dismiss_dialog(id, cx));
        }
    });
}

#[expect(
    clippy::cast_sign_loss,
    reason = "the C enum's values are small and positive"
)]
const fn has(flags: u32, flag: i32) -> bool {
    flags & flag as u32 != 0
}

unsafe fn read_dialog(input: *const KrDialog) -> Option<BrowserDialog> {
    // SAFETY: The host supplies the readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let area = || rect(field!(row, KrDialog, area)?);
    #[expect(non_upper_case_globals, reason = "generated C names")]
    let placement = match i32::try_from(field!(row, KrDialog, placement)?).ok()? {
        KrDialogPlacement_KR_DIALOG_ANCHORED => DialogPlacement::Anchored(area()?),
        KrDialogPlacement_KR_DIALOG_PAGE => DialogPlacement::Page(area()?),
        KrDialogPlacement_KR_DIALOG_WINDOW => DialogPlacement::Window,
        _ => return None,
    };
    let flags = field!(row, KrDialog, flags)?;
    // SAFETY: The host keeps the array readable for the call.
    let fields = unsafe {
        records(
            field!(row, KrDialog, fields)?,
            field!(row, KrDialog, field_count)?,
            field!(row, KrDialog, field_size)?,
            offset_of!(KrDialogField, selected) + size_of::<usize>(),
        )
    }?
    // SAFETY: The strings and arrays of each field live as long.
    .map(|row| unsafe { read_field(&row?) })
    .collect::<Option<Vec<_>>>()?;
    // SAFETY: The host keeps the array readable for the call.
    let buttons = unsafe {
        records(
            field!(row, KrDialog, buttons)?,
            field!(row, KrDialog, button_count)?,
            field!(row, KrDialog, button_size)?,
            size_of::<KrDialogButton>(),
        )
    }?
    // SAFETY: The strings of each button live as long.
    .map(|row| unsafe { read_button(&row?) })
    .collect::<Option<Vec<_>>>()?;
    let repeated = fields
        .iter()
        .enumerate()
        .any(|(index, field)| fields.iter().take(index).any(|other| other.id == field.id))
        || buttons.iter().enumerate().any(|(index, button)| {
            buttons
                .iter()
                .take(index)
                .any(|other| other.role == button.role)
        });
    if repeated {
        return None;
    }
    let focus = field!(row, KrDialog, initial_focus)?;
    Some(BrowserDialog {
        id: DialogId::from_raw(field!(row, KrDialog, id)?)?,
        placement,
        dismissal: DialogDismissal {
            close_button: has(flags, KrDialogFlags_KR_DIALOG_CLOSE_BUTTON),
            escape: has(flags, KrDialogFlags_KR_DIALOG_CLOSE_ON_ESCAPE),
            outside_press: has(flags, KrDialogFlags_KR_DIALOG_CLOSE_ON_OUTSIDE_PRESS),
        },
        alert: has(flags, KrDialogFlags_KR_DIALOG_ALERT),
        takes_focus: has(flags, KrDialogFlags_KR_DIALOG_TAKE_FOCUS),
        focus_requests: 0,
        // SAFETY: The host keeps the string alive for the call.
        title: unsafe { owned(field!(row, KrDialog, title)?) }?,
        // SAFETY: The host keeps the string alive for the call.
        accessible_title: unsafe { owned(field!(row, KrDialog, accessible_title)?) }?,
        // SAFETY: The host keeps the string alive for the call.
        subtitle: unsafe { owned(field!(row, KrDialog, subtitle)?) }?,
        icon: ImageId::from_raw(field!(row, KrDialog, icon)?),
        initial_focus: fields
            .iter()
            .any(|field| field.id == focus)
            .then_some(focus),
        fields,
        buttons,
    })
}

unsafe fn read_field(row: &Record<'_, KrDialogField>) -> Option<DialogField> {
    let id = field!(row, KrDialogField, id).filter(|id| *id != 0)?;
    let flags = field!(row, KrDialogField, flags)?;
    // SAFETY: The host keeps the string alive for the call.
    let label = unsafe { owned(field!(row, KrDialogField, label)?) }?;
    #[expect(non_upper_case_globals, reason = "generated C names")]
    let control = match i32::try_from(field!(row, KrDialogField, kind)?).ok()? {
        KrDialogFieldKind_KR_DIALOG_FIELD_PARAGRAPH => DialogControl::Paragraph {
            // SAFETY: As above.
            heading: unsafe { owned(field!(row, KrDialogField, heading)?) }?,
            // SAFETY: The host keeps the span array alive for the call.
            text: unsafe { read_text(row, label) }?,
            secondary: has(flags, KrDialogFieldFlags_KR_DIALOG_FIELD_SECONDARY),
        },
        KrDialogFieldKind_KR_DIALOG_FIELD_CHECKBOX => DialogControl::Checkbox {
            // SAFETY: As above.
            label: unsafe { read_text(row, label) }?,
            checked: has(flags, KrDialogFieldFlags_KR_DIALOG_FIELD_CHECKED),
        },
        KrDialogFieldKind_KR_DIALOG_FIELD_CHOICE => {
            // SAFETY: The host keeps the choices and their text alive.
            let options = unsafe {
                strings(
                    field!(row, KrDialogField, choices)?,
                    field!(row, KrDialogField, choice_count)?,
                )
            }?;
            let selected =
                field!(row, KrDialogField, selected).filter(|index| *index < options.len())?;
            DialogControl::Choice {
                label,
                options,
                selected,
            }
        }
        KrDialogFieldKind_KR_DIALOG_FIELD_TEXT => DialogControl::Text {
            label,
            // SAFETY: As above.
            value: unsafe { owned(field!(row, KrDialogField, value)?) }?,
        },
        KrDialogFieldKind_KR_DIALOG_FIELD_COMMAND => DialogControl::Command {
            label,
            icon: ImageId::from_raw(field!(row, KrDialogField, icon)?),
        },
        KrDialogFieldKind_KR_DIALOG_FIELD_SEPARATOR => DialogControl::Separator,
        _ => return None,
    };
    Some(DialogField {
        id,
        control,
        // SAFETY: The host keeps the string alive for the call.
        accessible_name: unsafe { owned(field!(row, KrDialogField, accessible_name)?) }?,
        enabled: !has(flags, KrDialogFieldFlags_KR_DIALOG_FIELD_DISABLED),
        footnote: has(flags, KrDialogFieldFlags_KR_DIALOG_FIELD_FOOTNOTE),
    })
}

/// A label with its styled parts, which are in order and on characters.
unsafe fn read_text(row: &Record<'_, KrDialogField>, text: String) -> Option<DialogText> {
    // SAFETY: The caller keeps the span array and its strings alive.
    let rows = unsafe {
        records(
            field!(row, KrDialogField, spans)?,
            field!(row, KrDialogField, span_count)?,
            field!(row, KrDialogField, span_size)?,
            size_of::<KrDialogSpan>(),
        )
    }?;
    let mut spans = Vec::new();
    let mut end = 0;
    for row in rows {
        let row = row?;
        let start = field!(row, KrDialogSpan, start)?;
        let range = start..start.checked_add(field!(row, KrDialogSpan, length)?)?;
        if start < end || range.is_empty() || text.get(range.clone()).is_none() {
            return None;
        }
        end = range.end;
        let flags = field!(row, KrDialogSpan, flags)?;
        spans.push(DialogSpan {
            range,
            emphasized: has(flags, KrDialogSpanFlags_KR_DIALOG_SPAN_EMPHASIZED),
            link: has(flags, KrDialogSpanFlags_KR_DIALOG_SPAN_LINK),
            // SAFETY: As above.
            accessible_name: unsafe { owned(field!(row, KrDialogSpan, accessible_name)?) }?,
        });
    }
    Some(DialogText { text, spans })
}

unsafe fn read_button(row: &Record<'_, KrDialogButton>) -> Option<DialogButton> {
    let flags = field!(row, KrDialogButton, flags)?;
    let role = variant(
        field!(row, KrDialogButton, role)?,
        &[
            DialogButtonRole::Accept,
            DialogButtonRole::Cancel,
            DialogButtonRole::Extra,
        ],
    )?;
    Some(DialogButton {
        role,
        // SAFETY: The host keeps the string alive for the call.
        label: unsafe { owned(field!(row, KrDialogButton, label)?) }?,
        // SAFETY: The host keeps the string alive for the call.
        accessible_name: unsafe { owned(field!(row, KrDialogButton, accessible_name)?) }?,
        enabled: !has(flags, KrDialogButtonFlags_KR_DIALOG_BUTTON_DISABLED),
        prominent: has(flags, KrDialogButtonFlags_KR_DIALOG_BUTTON_PROMINENT),
        default: has(flags, KrDialogButtonFlags_KR_DIALOG_BUTTON_DEFAULT),
        link: role == DialogButtonRole::Extra
            && has(flags, KrDialogButtonFlags_KR_DIALOG_BUTTON_LINK),
    })
}
