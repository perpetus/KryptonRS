//! Sidebar media lifecycle and host interaction.

mod card;
mod deck;
mod motion;
mod native_notes;
mod notes;
mod room;
mod slider;

pub(crate) use deck::{MediaDeck, toolbar_button};
pub(crate) use room::{reserved_height, sidebar_stack};

use std::time::Duration;

use gpui::Context;
use kr_core::core::ids::MediaId;
use kr_ui::tokens::library::MEDIA_CONTROLS;

use crate::ShellSession;

impl ShellSession {
    /// Lets sustained playback reveal a card after the baseline delay. Short
    /// sounds and stopped or replaced sessions are filtered by the Store.
    pub fn schedule_media_reveal(&mut self, id: MediaId, cx: &Context<Self>) {
        let Some(generation) = self.store_mut().begin_media_reveal(id) else {
            return;
        };
        let delay = Duration::from_secs_f32(MEDIA_CONTROLS.reveal_delay_ms / 1000.0);
        cx.spawn(async move |session, cx| {
            cx.background_executor().timer(delay).await;
            let _published = session.update(cx, |session, cx| {
                session.update_store(cx, |store| (store.finish_media_reveal(id, generation), ()));
            });
        })
        .detach();
    }
}
