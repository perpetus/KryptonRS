//! What the user did in one of the browser's dialogs, and how they look.

#![expect(unsafe_code, reason = "invokes size-checked C callbacks")]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrDialogAction, KrDialogActionKind_KR_DIALOG_ACTIVATE,
    KrDialogActionKind_KR_DIALOG_CLOSE, KrDialogActionKind_KR_DIALOG_ESCAPE,
    KrDialogActionKind_KR_DIALOG_OPEN_LINK, KrDialogActionKind_KR_DIALOG_OUTSIDE_PRESS,
    KrDialogActionKind_KR_DIALOG_SELECT, KrDialogActionKind_KR_DIALOG_SET_CHECKED,
    KrDialogActionKind_KR_DIALOG_SET_TEXT, KrDialogActionKind_KR_DIALOG_UNAVAILABLE, KrDialogStyle,
    KrDialogStyleFlags_KR_DIALOG_STYLE_DARK,
};
use kr_core::{
    core::ids::DialogId,
    model::{browser_dialog::DialogAction, dialog_style::DialogStyle},
};

use super::{BrowserCallbacks, borrow_str};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

type DialogActionFn = unsafe extern "C" fn(*mut c_void, *const KrDialogAction);
type SetDialogStyle = unsafe extern "C" fn(*mut c_void, *const KrDialogStyle);

pub(super) struct DialogCalls {
    dialog_action: Option<DialogActionFn>,
    set_dialog_style: Option<SetDialogStyle>,
}

impl DialogCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            dialog_action: field!(record, KrBrowser, dialog_action).flatten(),
            set_dialog_style: field!(record, KrBrowser, set_dialog_style).flatten(),
        }
    }
}

/// The C values are small and positive, and so are the indices they carry.
fn number(value: impl TryInto<u32>) -> u32 {
    value.try_into().unwrap_or(u32::MAX)
}

impl BrowserCallbacks {
    pub(crate) const fn can_answer_dialogs(&self) -> bool {
        self.dialogs.dialog_action.is_some()
    }

    pub(crate) fn dialog_action(&self, cx: &mut App, dialog: DialogId, action: &DialogAction) {
        let Some(callback) = self.dialogs.dialog_action else {
            return;
        };
        let mut record = KrDialogAction {
            struct_size: size_of::<KrDialogAction>(),
            dialog: dialog.get(),
            field: 0,
            kind: 0,
            value: 0,
            text: borrow_str(""),
        };
        record.kind = match action {
            DialogAction::Press(role) => *role as u32,
            DialogAction::Close => number(KrDialogActionKind_KR_DIALOG_CLOSE),
            DialogAction::Escape => number(KrDialogActionKind_KR_DIALOG_ESCAPE),
            DialogAction::OutsidePress => number(KrDialogActionKind_KR_DIALOG_OUTSIDE_PRESS),
            DialogAction::SetChecked { field, checked } => {
                record.field = *field;
                record.value = u32::from(*checked);
                number(KrDialogActionKind_KR_DIALOG_SET_CHECKED)
            }
            DialogAction::Select { field, option } => {
                record.field = *field;
                record.value = number(*option);
                number(KrDialogActionKind_KR_DIALOG_SELECT)
            }
            DialogAction::SetText { field, text } => {
                record.field = *field;
                record.text = borrow_str(text);
                number(KrDialogActionKind_KR_DIALOG_SET_TEXT)
            }
            DialogAction::Activate { field } => {
                record.field = *field;
                number(KrDialogActionKind_KR_DIALOG_ACTIVATE)
            }
            DialogAction::OpenLink { field, span } => {
                record.field = *field;
                record.value = number(*span);
                number(KrDialogActionKind_KR_DIALOG_OPEN_LINK)
            }
            DialogAction::Unavailable => number(KrDialogActionKind_KR_DIALOG_UNAVAILABLE),
        };
        host_call(cx, || {
            // SAFETY: The context is live and the record outlives the call.
            unsafe { callback(self.context, &raw const record) };
        });
    }

    pub(crate) fn dialog_style_changed(&self, cx: &mut App, style: &DialogStyle) {
        let Some(callback) = self.dialogs.set_dialog_style else {
            return;
        };
        let record = KrDialogStyle {
            struct_size: size_of::<KrDialogStyle>(),
            flags: if style.dark {
                number(KrDialogStyleFlags_KR_DIALOG_STYLE_DARK)
            } else {
                0
            },
            background: style.background.0,
            text: style.text.0,
            secondary_text: style.secondary_text.0,
            border: style.border.0,
            separator: style.separator.0,
            button: style.button.0,
            button_hover: style.button_hover.0,
            button_border: style.button_border.0,
            field: style.field.0,
            field_border: style.field_border.0,
            accent: style.accent.0,
            accent_text: style.accent_text.0,
            link: style.link.0,
            dialog_radius: style.dialog_radius,
            button_radius: style.button_radius,
        };
        host_call(cx, || {
            // SAFETY: The context is live and the record outlives the call.
            unsafe { callback(self.context, &raw const record) };
        });
    }
}
