//! A tab's mute button: inside a sidebar row, or as a badge on an Essential.

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, ElementId, MouseButton, Rgba, Window, div};
use kr_core::{
    core::{flags::Flags, ids::TabId},
    model::tabs::TabFlag,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconArtwork, IconButton, IconRole,
    tokens::tabs::ESSENTIAL_AUDIO_BADGE as BADGE,
};

/// What a tab with sound shows. Silent tabs show nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabAudio {
    Playing,
    Muted,
}

impl TabAudio {
    pub(crate) fn from_flags(flags: Flags<TabFlag>) -> Option<Self> {
        if flags.has(TabFlag::Muted) {
            Some(Self::Muted)
        } else if flags.has(TabFlag::Audible) {
            Some(Self::Playing)
        } else {
            None
        }
    }

    fn button(self, id: impl Into<ElementId>) -> IconButton {
        let (role, label) = match self {
            Self::Playing => (IconRole::Speaker, t!("tabs-mute-tab")),
            Self::Muted => (IconRole::SpeakerOff, t!("tabs-unmute-tab")),
        };
        IconButton::new(id, Icon::Role(role), label)
    }

    /// The button between a row's icon and its title.
    pub(crate) fn row_button(
        self,
        tab: TabId,
        ink: Rgba,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let spacing = &cx.theme().spacing;
        keep_row_still(
            self.button(("tab-audio", tab.get()))
                .size(spacing.close_button_size)
                .icon_size(spacing.icon_size)
                .color(ink)
                .on_click(on_click),
        )
        .flex_none()
        .into_any_element()
    }

    /// The badge at an Essential's top trailing corner. It has no fill.
    pub(crate) fn badge(
        self,
        tab: TabId,
        ink: Rgba,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                keep_row_still(
                    self.button(("essential-audio", tab.get()))
                        .size(BADGE.size)
                        .icon_size(BADGE.glyph_size)
                        .artwork(IconArtwork::FixedFluent)
                        .color(ink)
                        .plain()
                        .on_click(on_click),
                )
                .relative()
                .left(BADGE.trailing_offset)
                .top(-BADGE.top_offset),
            )
            .into_any_element()
    }
}

/// Keeps presses on `button` from activating, closing or dragging its tab.
fn keep_row_still(button: IconButton) -> gpui::Div {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .child(button)
}
