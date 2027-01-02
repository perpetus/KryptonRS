//! The menu's keys. The arrows walk through the column that has the keyboard,
//! and Tab goes from one column to the next.

use gpui::{Context, EntityInputHandler as _, Focusable as _, KeyDownEvent, Window};
use kr_core::{
    model::agent_permissions::PermissionLevel, presentation::model_picker::PickerSource,
};

use super::{ModelPicker, Spot};
use crate::chrome::tooltip::tooltip_dismiss;

/// The column with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Zone {
    Providers,
    /// The models, whose search field takes what is typed.
    Models,
    Efforts,
    Permissions,
}

/// The place after or before `from` among `count`, going around.
fn around(from: usize, forward: bool, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match forward {
        true if from >= last => 0,
        true => from + 1,
        false => from.checked_sub(1).unwrap_or(last),
    })
}

impl ModelPicker {
    /// Gives the keyboard to a column.
    pub(super) fn enter(&mut self, zone: Zone, window: &mut Window, cx: &mut Context<Self>) {
        self.zone = zone;
        let focus = if zone == Zone::Models {
            self.search.focus_handle(cx)
        } else {
            self.keys.clone()
        };
        focus.focus(window, cx);
        cx.notify();
    }

    /// The spots that the arrow keys walk through.
    fn spots(&self) -> Vec<Spot> {
        match self.zone {
            Zone::Providers => std::iter::once(Spot::Favorites)
                .chain(
                    (0..self.content.providers.len())
                        .map(Spot::Provider)
                        .filter(|spot| self.content.source(*spot).is_some()),
                )
                .chain(std::iter::once(Spot::AddProvider))
                .collect(),
            Zone::Models => (0..self.content.models.len())
                .map(Spot::Model)
                .chain(self.content.expandable.then_some(Spot::More))
                .collect(),
            Zone::Efforts => (0..self.content.efforts.len()).map(Spot::Effort).collect(),
            Zone::Permissions if self.levels_open => {
                (0..PermissionLevel::ALL.len()).map(Spot::Level).collect()
            }
            Zone::Permissions => vec![Spot::HandOver, Spot::Permissions],
        }
    }

    /// The choice in use in the column with the keyboard.
    fn current(&self) -> Option<Spot> {
        match self.zone {
            Zone::Providers => Some(match self.view.source {
                PickerSource::Favorites => Spot::Favorites,
                PickerSource::Provider(id) => {
                    let mut providers = self.content.providers.iter();
                    Spot::Provider(providers.position(|row| row.id == id)?)
                }
            }),
            Zone::Models => {
                let mut models = self.content.models.iter();
                models.position(|row| row.current).map(Spot::Model)
            }
            Zone::Efforts => {
                let mut efforts = self.content.efforts.iter();
                efforts.position(|row| row.current).map(Spot::Effort)
            }
            Zone::Permissions => Some(Spot::Permissions),
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let spots = self.spots();
        let at = |spot: Option<Spot>| spots.iter().position(|row| Some(*row) == spot);
        let next = match at(self.lit) {
            Some(from) => around(from, forward, spots.len()),
            // The first arrow shows where the choice in use is.
            None => at(self.current()).or_else(|| around(spots.len(), true, spots.len())),
        };
        let Some(spot) = next.and_then(|place| spots.get(place)).copied() else {
            return;
        };
        self.light(spot, cx);
        // The list follows the strip, as with a click.
        if let Some(source) = self.content.source(spot) {
            self.show_source(source, cx);
        }
    }

    fn light(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.lit = Some(spot);
        if let Spot::Model(place) = spot {
            self.scroll.scroll_to_item(place);
        } else if spot == Spot::More {
            self.scroll.scroll_to_item(self.content.models.len());
        }
        cx.notify();
    }

    /// Goes to the next or the last column that has anything in it.
    fn step_zone(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut zones = vec![Zone::Providers, Zone::Models];
        if !self.content.efforts.is_empty() {
            zones.push(Zone::Efforts);
        }
        if self.content.level.is_some() {
            zones.push(Zone::Permissions);
        }
        let from = zones.iter().position(|zone| *zone == self.zone);
        let next = from.and_then(|from| around(from, forward, zones.len()));
        if let Some(zone) = next.and_then(|place| zones.get(place)) {
            self.levels_open = false;
            self.enter(*zone, window, cx);
            self.lit = self.current().filter(|spot| self.content.has(*spot));
        }
    }

    fn open_efforts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.content.efforts.is_empty() {
            return false;
        }
        self.enter(Zone::Efforts, window, cx);
        self.lit = self.current();
        true
    }

    /// Whether the arrow key `forward` has no text left to move over.
    fn at_text_edge(&self, forward: bool, cx: &Context<Self>) -> bool {
        let field = self.search.read(cx);
        let selection = field.selection_utf16();
        let edge = if forward {
            field.value().encode_utf16().count()
        } else {
            0
        };
        selection.is_empty() && selection.start == edge
    }

    /// Picks what is lit. Enter on the choice in use is left alone, which
    /// closes the menu.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let searching = self.zone == Zone::Models && self.searching();
        let spots = self.spots();
        let lit = self.lit.filter(|spot| spots.contains(spot));
        let first = || spots.first().copied().filter(|_| searching);
        let Some(spot) = lit.or_else(first) else {
            return searching;
        };
        let changed = self.act(spot, window, cx);
        if self.zone == Zone::Providers && spot != Spot::AddProvider {
            self.enter(Zone::Models, window, cx);
        } else if changed && matches!(spot, Spot::Model(_)) {
            self.open_efforts(window, cx);
        }
        changed
    }

    pub(super) fn on_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let typing = self.zone == Zone::Models;
        let composing = typing
            && self.search.update(cx, |field, cx| {
                field.marked_text_range(window, cx).is_some()
            });
        if composing {
            return;
        }
        if modifiers.control && !modifiers.alt && !modifiers.shift {
            let place = key.parse::<usize>().ok().and_then(|key| key.checked_sub(1));
            if let Some(place) = place.filter(|place| *place < self.content.models.len()) {
                self.light(Spot::Model(place), cx);
                self.act(Spot::Model(place), window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let handled = match key {
            "tab" => {
                self.step_zone(!modifiers.shift, window, cx);
                true
            }
            "down" | "up" => {
                self.step(key == "down", cx);
                true
            }
            "escape" if self.levels_open => {
                self.show_levels(false, window, cx);
                true
            }
            "enter" if event.is_held => true,
            "enter" => self.accept(window, cx),
            "space" if !typing => {
                self.accept(window, cx);
                true
            }
            "right" if typing => self.at_text_edge(true, cx) && self.open_efforts(window, cx),
            "left" if typing => {
                let leaves =
                    self.at_text_edge(false, cx) && self.search.read(cx).value().is_empty();
                if leaves {
                    self.step_zone(false, window, cx);
                }
                leaves
            }
            "right" if self.zone == Zone::Providers => {
                self.step_zone(true, window, cx);
                true
            }
            "left" if self.zone == Zone::Efforts => {
                self.step_zone(false, window, cx);
                true
            }
            _ => false,
        };
        if handled {
            tooltip_dismiss(cx);
            cx.stop_propagation();
        }
    }
}
