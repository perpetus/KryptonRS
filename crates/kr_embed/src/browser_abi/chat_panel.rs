//! Tells the browser where the window shows its chat, and in which colours.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the chat's place"
)]

use std::{cell::Cell, ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{KrAgentLook, KrAgentLookFlags_KR_AGENT_LOOK_DARK, KrBrowser, KrRect};
use kr_core::core::geometry::Rect;
use kr_shell::{ChatLook, ChatPlacement};

use super::BrowserCallbacks;
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

type SetVisible = unsafe extern "C" fn(*mut c_void, bool);
type SetSurface = unsafe extern "C" fn(*mut c_void, KrRect, f32);
type SetTranscript = unsafe extern "C" fn(*mut c_void, KrRect);
type SetLook = unsafe extern "C" fn(*mut c_void, *const KrAgentLook);

#[derive(Default)]
pub(super) struct ChatCalls {
    set_visible: Option<SetVisible>,
    set_surface: Option<SetSurface>,
    set_transcript: Option<SetTranscript>,
    set_look: Option<SetLook>,
    /// What the browser heard last.
    told: Cell<ChatPlacement>,
}

impl ChatCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            set_visible: field!(record, KrBrowser, agent_panel_visibility_changed).flatten(),
            set_surface: field!(record, KrBrowser, set_agent_surface).flatten(),
            set_transcript: field!(record, KrBrowser, set_agent_chat_bounds).flatten(),
            set_look: field!(record, KrBrowser, set_agent_look).flatten(),
            told: Cell::default(),
        }
    }
}

const fn raw(rect: Rect) -> KrRect {
    KrRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

const fn record(look: &ChatLook) -> KrAgentLook {
    KrAgentLook {
        struct_size: size_of::<KrAgentLook>(),
        flags: if look.dark {
            KrAgentLookFlags_KR_AGENT_LOOK_DARK.cast_unsigned()
        } else {
            0
        },
        background: look.background.0,
        border: look.border.0,
        text: look.text.0,
        accent: look.accent.0,
        accent_text: look.accent_text.0,
    }
}

impl BrowserCallbacks {
    /// The browser hears of an open chat before it gets its place, and of a
    /// closed one after that is gone.
    pub(crate) fn place_chat(&self, next: ChatPlacement, cx: &mut App) {
        let calls = &self.chat;
        let last = calls.told.replace(next);
        let (was_open, open) = (!last.chat.is_empty(), !next.chat.is_empty());
        if open
            && (!was_open || last.look != next.look)
            && let Some(set_look) = calls.set_look
        {
            let look = record(&next.look);
            host_call(cx, || {
                // SAFETY: The context is live, and the record outlives the call.
                unsafe { set_look(self.context, &raw const look) };
            });
        }
        if open && !was_open {
            self.chat_visible(true, cx);
        }
        if (last.chat != next.chat || last.radius.to_bits() != next.radius.to_bits())
            && let Some(set_surface) = calls.set_surface
        {
            host_call(cx, || {
                // SAFETY: The context belongs to this live shell on its UI thread.
                unsafe { set_surface(self.context, raw(next.chat), next.radius) };
            });
        }
        if last.transcript != next.transcript
            && let Some(set_transcript) = calls.set_transcript
        {
            host_call(cx, || {
                // SAFETY: As above.
                unsafe { set_transcript(self.context, raw(next.transcript)) };
            });
        }
        if was_open && !open {
            self.chat_visible(false, cx);
        }
    }

    fn chat_visible(&self, visible: bool, cx: &mut App) {
        if let Some(set_visible) = self.chat.set_visible {
            host_call(cx, || {
                // SAFETY: The context belongs to this live shell on its UI thread.
                unsafe { set_visible(self.context, visible) };
            });
        }
    }
}
