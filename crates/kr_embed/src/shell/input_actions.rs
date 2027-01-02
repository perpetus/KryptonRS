//! Native input and tool-window events delivered to the current shell session.

use super::{SHELLS, Shell, read_live, with_live};
use crate::{input::InputState, platform::NativeWindow, reentrancy, registry::ShellId};
use gpui::App;
use kr_core::state::store::Store;
use kr_shell::ShellSession;
use std::{num::NonZeroU32, rc::Rc};

#[cfg(target_os = "windows")]
pub(crate) fn recover_plugins_from_input(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| session.pause_plugins(cx));
        });
    });
}

pub(crate) fn move_tab_switcher_from_input(id: ShellId, delta: i32) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                let _handled = session.move_tab_switcher(delta, cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

pub(crate) fn accept_tab_switcher_from_input(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                session.accept_tab_switcher(None, cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

pub(crate) fn dismiss_tab_switcher_from_input(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                session.dismiss_tab_switcher(cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

pub(crate) fn switcher_columns_for_input(id: ShellId) -> usize {
    SHELLS
        .with_borrow(|shells| {
            shells.get(id).map(|shell| {
                let snap = shell.snapshot.borrow();
                let page = if snap.layout.card.is_empty() {
                    snap.window.client
                } else {
                    snap.layout.card
                };
                kr_core::presentation::tab_switcher::measure_tab_switcher(page, 5).columns
            })
        })
        .unwrap_or(5)
}

pub(crate) fn dismiss_tool_window_from_host(id: ShellId, kind: kr_shell::ToolWindowKind) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                match kind {
                    kr_shell::ToolWindowKind::TaskManager => session.dismiss_task_manager(cx),
                    kr_shell::ToolWindowKind::Settings => {
                        let _closed = session.update_store(cx, Store::close_settings);
                    }
                }
                snap.record_modal(session.store());
            });
        });
    });
}

pub(crate) fn dismiss_folder_menu_from_input(id: ShellId, serial: u32) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.dismiss_folder_menu_from_host(serial, cx);
            });
        });
    });
}

pub(crate) fn dismiss_menu_from_input(id: ShellId, menu_id: NonZeroU32) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, snap| {
                let _update = s.dismiss_menu(menu_id, cx);
                snap.menu_id = s.menu().map(|open| open.request.id);
                snap.menu_kind = s.menu().map(|open| open.request.kind);
            });
        });
    });
}

/// Closes the open extension popup. A press on the chrome leaves the popup's
/// window active, so the browser doesn't notice the press itself.
pub(crate) fn dismiss_extension_popup_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| live.host.dismiss_extension_popup(cx));
    });
}

pub(crate) fn try_glance_prompt_key(id: ShellId, dismiss: bool) -> bool {
    read_live(id, |shell| {
        reentrancy::with_app_update(&shell.app, |cx| glance_prompt_key(shell, dismiss, cx))
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

/// Uses a key for the Glance card once the window that got the key is free.
/// Returns whether there is a card to use it for.
#[cfg(target_os = "linux")]
pub(crate) fn queue_glance_prompt_key(id: ShellId, dismiss: bool, cx: &App) -> bool {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return false;
    };
    if shell.session.read(cx).glance_prompt().is_none() {
        return false;
    }
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            let _used = glance_prompt_key(live, dismiss, cx);
        });
    });
    true
}

fn glance_prompt_key(shell: &Shell, dismiss: bool, cx: &mut App) -> bool {
    let prompt = shell.session.read(cx).glance_prompt();
    let Some(identity) = prompt.and_then(kr_core::model::multi_page::glance::GlanceState::identity)
    else {
        return false;
    };
    if dismiss {
        shell.session.update(cx, |session, cx| {
            session.answer_glance_prompt(identity, true, cx);
        });
        true
    } else {
        ShellSession::focus_glance_prompt(&shell.session, cx)
    }
}

/// Maximizes or restores the browser window after a double-click on its bars.
#[cfg(target_os = "linux")]
pub(crate) fn toggle_maximize_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.host
                .window_command(cx, kr_core::model::window::WindowCommand::ToggleMaximize);
        });
    });
}

pub(crate) fn try_cancel_inline_rename_key(id: ShellId) -> bool {
    read_live(id, |live| {
        live.app
            .try_update(|cx| live.session.read(cx).inline_rename_active())
            == Some(true)
    })
    .unwrap_or(false)
        && {
            cancel_inline_rename_from_input(id);
            true
        }
}

pub(crate) fn cancel_inline_rename_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            if live.session.read(cx).inline_rename_active() {
                live.update_session_direct(cx, |s, cx, _| {
                    s.cancel_inline_rename_from_host(cx);
                });
            }
        });
    });
}

/// A press outside the fields that stay open takes the keyboard from them. What
/// was typed stays.
pub(crate) fn leave_fields_from_input(input: &InputState) {
    if input.space_creation_active() {
        leave_space_creation_from_input(input.id);
    }
    if input.chat_typing() {
        leave_chat_from_input(input.id);
    }
}

fn leave_chat_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| session.leave_chat_text(cx));
        });
    });
}

/// The sidebar's Space form stays open.
fn leave_space_creation_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.leave_space_creation_text(cx);
            });
        });
    });
}

pub(crate) fn dismiss_address_edit_menu_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_address_edit_menu(cx));
        });
    });
}

/// Dismisses the search bar for a press outside it, before the press is
/// dispatched (`shell_view.cpp:1327-1336, 2637-2644`).
pub(crate) fn dismiss_command_bar_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_address(cx));
        });
    });
}

/// The Library panel's hosted child window, once it has opened.
pub(crate) fn library_hwnd(id: ShellId) -> Option<NativeWindow> {
    // Hit tests ask for this too, and those can arrive at any time.
    SHELLS
        .with(|shells| shells.try_borrow().ok()?.get(id))
        .and_then(|shell| {
            shell
                .surfaces
                .surface_hwnd(kr_shell::ChromeSurface::Library)
        })
}

/// Closes the Library for a press outside it, before the press is dispatched.
pub(crate) fn dismiss_library_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_library(cx));
        });
    });
}

pub(crate) fn cancel_inline_rename_from_chrome(id: ShellId, rename: gpui::EntityId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.cancel_inline_rename_after_press(rename, cx);
            });
        });
    });
}
