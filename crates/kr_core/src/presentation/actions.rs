//! Toolbar and address-field action rows in browser order.

use crate::core::{
    color::Color,
    flags::Flags,
    ids::{ActionId, ImageId},
};
use crate::model::{
    actions::{Action, ActionFlag, ActionKind},
    layout::{LayoutFlag, TabLayout, ToolbarLayout, browser_layout_of, tab_layout_of},
};

/// Built-in glyph overrides and browser-provided glyphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionGlyph<'a> {
    Browser(&'a str),
    Translate,
    Dictation,
}

/// A borrowed row. Browser action titles, tooltips and badges are browser data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionItem<'a> {
    pub id: ActionId,
    pub kind: ActionKind,
    pub label: &'a str,
    pub tooltip: &'a str,
    pub glyph: ActionGlyph<'a>,
    pub badge: &'a str,
    pub icon: Option<ImageId>,
    pub badge_color: Color,
    pub badge_text_color: Color,
    pub progress: Option<f32>,
    pub enabled: bool,
    pub active: bool,
    pub attention: bool,
    pub reorderable_extension: bool,
}

fn present_action(action: &Action) -> ActionItem<'_> {
    ActionItem {
        id: action.id,
        kind: action.kind,
        label: &action.label,
        tooltip: &action.tooltip,
        glyph: match action.kind {
            ActionKind::Translate => ActionGlyph::Translate,
            ActionKind::Dictation => ActionGlyph::Dictation,
            ActionKind::Page
            | ActionKind::SiteSetting
            | ActionKind::Extension
            | ActionKind::Pinned
            | ActionKind::Toolbar
            | ActionKind::SiteTools
            | ActionKind::CopyLink
            | ActionKind::ZoomReset => ActionGlyph::Browser(&action.glyph),
        },
        badge: &action.badge,
        icon: action.icon,
        badge_color: action.badge_color,
        badge_text_color: action.badge_text_color,
        progress: action.progress,
        enabled: action.flags.has(ActionFlag::Enabled),
        active: action.flags.has(ActionFlag::Active),
        attention: action.flags.has(ActionFlag::Attention),
        reorderable_extension: action.flags.has(ActionFlag::ReorderableExtension),
    }
}

/// The editor uses the first visible dictation action, including while it is disabled.
#[must_use]
pub fn present_dictation_action(actions: &[Action]) -> Option<ActionItem<'_>> {
    actions
        .iter()
        .find(|action| {
            action.kind == ActionKind::Dictation && action.flags.has(ActionFlag::Visible)
        })
        .map(present_action)
}

/// Reusable order buffers for the field and toolbar action rows.
#[derive(Debug, Default)]
pub struct ActionRows {
    page: Vec<usize>,
    toolbar: Vec<usize>,
    has_site_tools: bool,
}

impl ActionRows {
    /// Rebuild when the action snapshot or the window layout changes.
    pub fn rebuild(&mut self, actions: &[Action], layout: Flags<LayoutFlag>, quick: bool) {
        self.page.clear();
        self.toolbar.clear();
        self.has_site_tools = actions.iter().any(|action| {
            action.kind == ActionKind::SiteTools && action.flags.has(ActionFlag::Visible)
        });
        if quick {
            for kind in [
                ActionKind::Translate,
                ActionKind::SiteTools,
                ActionKind::CopyLink,
            ] {
                self.page.extend(actions.iter().position(|action| {
                    action.kind == kind && action.flags.has(ActionFlag::Visible)
                }));
            }
            return;
        }

        let vertical = tab_layout_of(layout) == TabLayout::Vertical;
        let extensions_in_toolbar = vertical && browser_layout_of(layout) != ToolbarLayout::Single;
        let consolidate = vertical && self.has_site_tools;
        for (index, action) in actions.iter().enumerate() {
            if !action.flags.has(ActionFlag::Visible) {
                continue;
            }
            match action.kind {
                ActionKind::Dictation => {}
                ActionKind::Page | ActionKind::SiteSetting if consolidate => {}
                ActionKind::SiteTools
                | ActionKind::Page
                | ActionKind::SiteSetting
                | ActionKind::CopyLink
                | ActionKind::Translate
                | ActionKind::ZoomReset => self.page.push(index),
                ActionKind::Extension if !extensions_in_toolbar => self.page.push(index),
                ActionKind::Extension | ActionKind::Pinned | ActionKind::Toolbar => {
                    self.toolbar.push(index);
                }
            }
        }
        self.place_translation(actions);
    }

    fn place_translation(&mut self, actions: &[Action]) {
        let position = |kind| {
            self.page
                .iter()
                .position(|&index| actions.get(index).is_some_and(|action| action.kind == kind))
        };
        let (Some(translation), Some(tools)) = (
            position(ActionKind::Translate),
            position(ActionKind::SiteTools),
        ) else {
            return;
        };
        // Keep all other page actions in order when translation moves beside Site tools.
        if translation < tools {
            let (before_tools, _) = self.page.split_at_mut(tools);
            before_tools.split_at_mut(translation).1.rotate_left(1);
        } else if translation > tools {
            let (through_translation, _) = self.page.split_at_mut(translation + 1);
            through_translation.split_at_mut(tools).1.rotate_right(1);
        }
    }

    /// A visible Site tools action can stand in for the security button.
    #[must_use]
    pub const fn has_site_tools(&self) -> bool {
        self.has_site_tools
    }

    /// Field actions over the same browser snapshot passed to `rebuild`.
    pub fn page<'a>(&'a self, actions: &'a [Action]) -> impl Iterator<Item = ActionItem<'a>> {
        self.page
            .iter()
            .filter_map(|&index| actions.get(index))
            .map(present_action)
    }

    /// Toolbar actions over the same browser snapshot passed to `rebuild`.
    pub fn toolbar<'a>(&'a self, actions: &'a [Action]) -> impl Iterator<Item = ActionItem<'a>> {
        self.toolbar
            .iter()
            .filter_map(|&index| actions.get(index))
            .map(present_action)
    }
}
