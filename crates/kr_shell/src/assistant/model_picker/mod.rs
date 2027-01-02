//! The menu behind the model button: the providers, a searchable list of
//! models, how much a model reasons, and what chats may do by themselves. It
//! stays open until the user is done with it.

mod content;
mod efforts;
mod keys;
mod levels;
mod models;
mod providers;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, ElementId, Entity, FocusHandle, Focusable as _, Render, Role, ScrollHandle,
    SharedString, Stateful, Subscription, WeakEntity, Window, div, px,
};
use kr_core::{
    model::{agent_permissions::PermissionLevel, settings::SettingsSection},
    presentation::model_picker::{PickerScope, PickerSource, PickerView},
};
use kr_ui::{ActiveTheme as _, TextInput};

use self::{content::Content, keys::Zone};
use super::menu_parts::{menu_control, search_field};
use crate::{
    ShellHost, ShellSession,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
    command_bar::bar_menu::{MenuContent, MenuPanel, close_panel},
};

/// A part of the menu that the pointer or the arrow keys can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Favorites,
    /// A provider, model, level of reasoning or permission, by its place.
    Provider(usize),
    AddProvider,
    Model(usize),
    /// Shows a provider's whole list, or its first models again.
    More,
    Effort(usize),
    Permissions,
    Level(usize),
    /// Offers the question to a program on this computer.
    HandOver,
}

pub(crate) struct ModelPicker {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    view: PickerView,
    content: Content,
    search: Entity<TextInput>,
    /// Has the keyboard while it isn't in the search field.
    keys: FocusHandle,
    zone: Zone,
    lit: Option<Spot>,
    levels_open: bool,
    scroll: ScrollHandle,
    /// Some model has levels of reasoning.
    has_efforts: bool,
    _changes: Subscription,
}

impl ModelPicker {
    /// The menu for `scope`. Nothing while no provider can answer.
    pub(crate) fn open(
        session: &Entity<ShellSession>,
        scope: PickerScope,
        cx: &mut App,
    ) -> Option<MenuContent> {
        let guard = session.read(cx);
        let agent = guard.store().agent();
        let view = PickerView::new(agent, scope)?;
        let content = Content::of(agent, &view)?;
        let has_efforts = agent
            .providers()
            .iter()
            .filter(|provider| provider.ready())
            .any(|provider| {
                provider
                    .models
                    .iter()
                    .any(|model| !model.efforts.is_empty())
            });
        let extent = content::extent(agent, has_efforts, content.level.is_some());
        let host = Rc::clone(guard.host());
        let changed = match scope {
            PickerScope::Question => guard.command_bar_signal(),
            PickerScope::Chat => guard.chat_signal(),
        };
        let weak = session.downgrade();
        let picker = cx.new(|cx| {
            let changes = cx.observe(&changed, |picker: &mut Self, _, cx| {
                picker.refresh(cx);
                cx.notify();
            });
            let search = Self::search_field(cx);
            Self {
                session: weak,
                host,
                view,
                content,
                search,
                keys: cx.focus_handle(),
                zone: Zone::Models,
                lit: None,
                levels_open: false,
                scroll: ScrollHandle::new(),
                has_efforts,
                _changes: changes,
            }
        });
        let focus = picker.read(cx).search.focus_handle(cx);
        Some(MenuContent::Panel(MenuPanel {
            view: picker.into(),
            focus,
            extent,
            label: kr_i18n::t!("assistant-model"),
        }))
    }

    fn search_field(cx: &mut Context<Self>) -> Entity<TextInput> {
        let weak = cx.weak_entity();
        let label = kr_i18n::t!("assistant-search-models");
        let typed = move |text, cx: &mut App| {
            let picker = weak.clone();
            cx.defer(move |cx| {
                drop(picker.update(cx, |picker, cx| picker.search_for(text, cx)));
            });
        };
        search_field("model-picker-search", label, typed, cx)
    }

    /// Takes over what the browser or a choice changed.
    fn refresh(&mut self, cx: &App) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        if let Some(content) = Content::of(session.read(cx).store().agent(), &self.view) {
            self.content = content;
            if self.lit.is_some_and(|spot| !self.content.has(spot)) {
                self.lit = None;
            }
        }
    }

    fn search_for(&mut self, text: String, cx: &mut Context<Self>) {
        if self.view.search == text {
            return;
        }
        self.view.search = text;
        self.refresh(cx);
        // Enter takes the best match.
        let found = self.searching() && !self.content.models.is_empty();
        self.lit = found.then_some(Spot::Model(0));
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn searching(&self) -> bool {
        !self.view.search.trim().is_empty()
    }

    fn show_source(&mut self, source: PickerSource, cx: &mut Context<Self>) {
        if self.view.source != source {
            self.view.source = source;
            self.view.expanded = false;
            self.scroll.scroll_to_item(0);
        }
        self.refresh(cx);
        cx.notify();
    }

    /// Does what the user picked. Says whether there was anything to change.
    fn act(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match spot {
            Spot::Favorites | Spot::Provider(_) => {
                let Some(source) = self.content.source(spot) else {
                    return false;
                };
                self.show_source(source, cx);
            }
            Spot::AddProvider => {
                let page = Some(SettingsSection::Assistant);
                self.with_session(cx, |session, cx| drop(session.open_settings(page, cx)));
            }
            Spot::Model(place) => {
                let Some(row) = self.content.models.get(place).filter(|row| !row.current) else {
                    return false;
                };
                let (provider, model) = (row.provider, row.id.clone());
                self.with_session(cx, |session, cx| session.choose_model(provider, &model, cx));
            }
            Spot::More => {
                self.view.expanded = !self.view.expanded;
                self.refresh(cx);
            }
            Spot::Effort(place) => {
                let Some(row) = self.content.efforts.get(place).filter(|row| !row.current) else {
                    return false;
                };
                let pick = self.content.pick_with(row);
                self.with_session(cx, |session, cx| session.choose_effort(pick, cx));
            }
            Spot::Permissions => self.show_levels(!self.levels_open, window, cx),
            Spot::HandOver => {
                let scope = self.view.scope;
                close_panel(window, cx);
                let session = self.session.clone();
                cx.defer(move |cx| {
                    drop(session.update(cx, |session, cx| session.offer_hand_over(scope, cx)));
                });
            }
            Spot::Level(place) => {
                let level = PermissionLevel::ALL.get(place).copied();
                self.show_levels(false, window, cx);
                if let Some(level) = level {
                    self.with_session(cx, |session, cx| session.choose_permission(level, cx));
                }
            }
        }
        cx.notify();
        true
    }

    fn keep_favorite(&self, place: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.content.models.get(place) {
            let (provider, model, keep) = (row.provider, row.id.clone(), !row.favorite);
            self.with_session(cx, |session, cx| {
                session.keep_favorite(provider, &model, keep, cx);
            });
        }
    }

    fn with_session(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>),
    ) {
        drop(self.session.update(cx, act));
    }

    fn hover(&mut self, spot: Spot, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let owner = spot.element();
        if !hovered {
            tooltip_leave(&owner, cx);
            if self.lit == Some(spot) {
                self.lit = None;
                cx.notify();
            }
            return;
        }
        if let Some(text) = self.content.tooltip(spot) {
            tooltip_hover(owner, text, Rc::clone(&self.host), window, cx);
        }
        if self.lit != Some(spot) {
            self.lit = Some(spot);
            cx.notify();
        }
    }

    /// A control of the menu at `spot`, which a press never focuses.
    fn control(
        &self,
        spot: Spot,
        role: Role,
        label: SharedString,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        menu_control(spot.element(), role, label, self.lit == Some(spot), cx)
            .on_hover(cx.listener(move |picker, hovered, window, cx| {
                picker.hover(spot, *hovered, window, cx);
            }))
            .on_click(cx.listener(move |picker, _, window, cx| {
                picker.act(spot, window, cx);
                cx.stop_propagation();
            }))
    }

    /// A line of the menu's own, across or along a column.
    fn line(cx: &App) -> Div {
        div().flex_none().bg(cx.theme().palette.separator)
    }
}

impl Spot {
    fn element(self) -> ElementId {
        match self {
            Self::Favorites => "model-picker-favorites".into(),
            Self::Provider(place) => ("model-picker-provider", place).into(),
            Self::AddProvider => "model-picker-add".into(),
            Self::Model(place) => ("model-picker-model", place).into(),
            Self::More => "model-picker-more".into(),
            Self::Effort(place) => ("model-picker-effort", place).into(),
            Self::Permissions => "model-picker-permissions".into(),
            Self::Level(place) => ("model-picker-level", place).into(),
            Self::HandOver => "model-picker-hand-over".into(),
        }
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(self.render_providers(cx))
            .child(Self::line(cx).w(px(1.0)).h_full())
            .child(self.render_models(cx))
            .when(self.has_efforts, |columns| {
                columns
                    .child(Self::line(cx).w(px(1.0)).h_full())
                    .child(self.render_efforts(cx))
            });
        let content = div()
            // A press on a control leaves the keyboard where it is.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(cx.theme().scale_font(cx.theme().typography.size))
            .child(columns)
            .children(self.content.level.map(|level| {
                div()
                    .w_full()
                    .flex_none()
                    .child(Self::line(cx).w_full().h(px(1.0)))
                    .child(self.render_footer(level, cx))
            }))
            .children(self.render_levels(cx));
        div()
            .id("model-picker")
            .track_focus(&self.keys)
            .capture_key_down(cx.listener(Self::on_key))
            .size_full()
            .child(content)
    }
}
