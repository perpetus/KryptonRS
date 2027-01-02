//! Retained slot mounts. A count update touches only views bound to that count.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use gpui::{
    AnyElement, App, AppContext as _, Entity, IntoElement as _, StyleRefinement, Styled as _,
    WeakEntity,
};
use kr_core::plugin::{
    manifest::Contribution,
    slots::{SLOTS, SlotId, SlotMode},
    view::{NodeKind, Text},
};

use super::{catalog::Plugin, view::SlotView};
use crate::ShellSession;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum SlotSide {
    Before,
    After,
}

#[derive(Clone)]
pub(super) struct Item {
    pub plugin: Arc<Plugin>,
    pub index: usize,
    pub trial: bool,
}

impl Item {
    pub fn contribution(&self) -> Option<&Contribution> {
        self.plugin.manifest.slots.get(self.index)
    }
}

#[derive(Default)]
pub(crate) struct SlotBank {
    views: BTreeMap<(usize, SlotSide), Entity<SlotView>>,
    counters: BTreeSet<(usize, SlotSide)>,
}

impl SlotBank {
    pub fn uses_counter(plugins: &[Arc<Plugin>]) -> bool {
        plugins
            .iter()
            .any(|plugin| plugin.manifest.slots.iter().any(uses_counter))
    }

    pub fn update(
        &mut self,
        plugins: &[Arc<Plugin>],
        trial: Option<&Arc<Plugin>>,
        count: usize,
        session: &WeakEntity<ShellSession>,
        cx: &mut App,
    ) -> bool {
        if plugins.is_empty() && self.views.is_empty() {
            return false;
        }
        let mut structure = false;
        self.counters.clear();
        for slot in SLOTS {
            let mut candidates: Vec<_> = plugins
                .iter()
                .flat_map(|plugin| {
                    plugin
                        .manifest
                        .slots
                        .iter()
                        .enumerate()
                        .filter(move |(_, contribution)| contribution.slot == slot.id)
                        .map(move |(index, contribution)| {
                            (
                                contribution,
                                Item {
                                    plugin: Arc::clone(plugin),
                                    index,
                                    trial: trial.is_some_and(|trial| Arc::ptr_eq(trial, plugin)),
                                },
                            )
                        })
                })
                .collect();
            candidates.sort_by(|(left, a), (right, b)| {
                right
                    .priority
                    .cmp(&left.priority)
                    .then_with(|| a.plugin.manifest.id.cmp(&b.plugin.manifest.id))
                    .then(a.index.cmp(&b.index))
            });
            let mut before = Vec::new();
            let mut after = Vec::new();
            let mut original = false;
            for (contribution, item) in candidates.into_iter().take(slot.max_contributions) {
                match contribution.mode {
                    SlotMode::Before => before.push(item),
                    SlotMode::After => after.push(item),
                    SlotMode::Wrap | SlotMode::Replace if !original => {
                        original = true;
                        after.push(item);
                    }
                    SlotMode::Wrap | SlotMode::Replace => {}
                }
            }
            structure |= self.set(slot.id, SlotSide::Before, before, count, session, cx);
            structure |= self.set(slot.id, SlotSide::After, after, count, session, cx);
        }
        structure
    }

    fn set(
        &mut self,
        slot: SlotId,
        side: SlotSide,
        items: Vec<Item>,
        count: usize,
        session: &WeakEntity<ShellSession>,
        cx: &mut App,
    ) -> bool {
        let key = (slot as usize, side);
        if items.is_empty() {
            return self.views.remove(&key).is_some();
        }
        let counter = items
            .iter()
            .filter_map(Item::contribution)
            .any(uses_counter);
        if counter {
            self.counters.insert(key);
        }
        if let Some(view) = self.views.get(&key) {
            view.update(cx, |view, cx| {
                view.set(items, if counter { count } else { 0 }, cx)
            })
        } else {
            self.views.insert(
                key,
                cx.new(|_| {
                    SlotView::new(
                        slot,
                        items,
                        if counter { count } else { 0 },
                        session.clone(),
                    )
                }),
            );
            true
        }
    }

    pub fn set_counter(&self, count: usize, cx: &mut App) {
        for key in &self.counters {
            if let Some(view) = self.views.get(key) {
                view.update(cx, |view, cx| view.set_counter(count, cx));
            }
        }
    }

    pub fn render(
        &self,
        slot: SlotId,
        side: SlotSide,
        theme: &kr_ui::Theme,
        cx: &App,
    ) -> Option<AnyElement> {
        let view = self.views.get(&(slot as usize, side))?;
        let size = view.read(cx).extent(theme);
        let horizontal = matches!(slot, SlotId::ToolbarLeading | SlotId::ToolbarTrailing);
        let mut style = StyleRefinement::default()
            .flex_none()
            .h(size)
            .overflow_hidden();
        style = if horizontal {
            style.w(theme.spacing.spring_width)
        } else {
            style.w_full()
        };
        Some(view.clone().cached(style).into_any_element())
    }

    pub fn height(&self, slot: SlotId, theme: &kr_ui::Theme, cx: &App) -> f32 {
        [SlotSide::Before, SlotSide::After]
            .iter()
            .filter_map(|side| self.views.get(&(slot as usize, *side)))
            .map(|view| f32::from(view.read(cx).extent(theme)))
            .sum()
    }
}

fn uses_counter(contribution: &Contribution) -> bool {
    let mut result = false;
    contribution
        .view
        .visit(&mut |node| result |= node.kind == NodeKind::Text(Text::SpaceTabCount));
    result
}
