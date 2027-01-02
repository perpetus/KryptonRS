//! The bar that shows a program using the browser.

use std::rc::Rc;

use gpui::{App, Context, Entity, prelude::*};
use kr_core::{
    presentation::program_bar::present_program_bar,
    state::store::{Changes, Dirty},
};

use super::{ShellSession, has_any_dirty};
use crate::{DirtySignal, program_bar::ProgramBarHost};

/// The bar exists only once a program has used this window.
#[derive(Default)]
pub(super) struct SessionProgramBar {
    open: Option<(Entity<DirtySignal>, Entity<ProgramBarHost>)>,
}

impl ShellSession {
    /// Opens the bar, or follows what reaches the open one.
    pub(super) fn notify_program_bar(&mut self, changes: Changes, cx: &mut Context<Self>) {
        const REACH: [Dirty; 5] = [
            Dirty::Agent,
            Dirty::Theme,
            Dirty::Text,
            Dirty::Window,
            Dirty::Layout,
        ];
        if !has_any_dirty(changes, &REACH) {
            return;
        }
        if self.program_bar.open.is_none() {
            if present_program_bar(self.store.agent(), &[]).is_none() {
                return;
            }
            self.program_bar.open = Some(self.new_program_bar(cx));
        }
        self.follow_program_bar(cx);
    }

    /// The window came up or went away.
    pub(super) fn follow_program_bar(&self, cx: &mut App) {
        if let Some((signal, _)) = &self.program_bar.open {
            signal.update(cx, |_, cx| cx.notify());
        }
    }

    fn new_program_bar(
        &self,
        cx: &mut Context<Self>,
    ) -> (Entity<DirtySignal>, Entity<ProgramBarHost>) {
        let signal = cx.new(|_| DirtySignal);
        let session = cx.weak_entity();
        let host = Rc::clone(&self.host);
        let bar = cx.new(|cx| ProgramBarHost::new(session, host, &signal, cx));
        let release = bar.clone();
        cx.on_release(move |_: &mut Self, cx| release.update(cx, |bar, cx| bar.destroy(cx)))
            .detach();
        (signal, bar)
    }
}
