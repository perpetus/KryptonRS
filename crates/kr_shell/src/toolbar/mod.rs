//! Browser-owned controls for the address field and toolbar.

mod bookmark_feedback;
mod reorder;
mod tile;

use std::{cell::RefCell, rc::Rc};

use gpui::{AnyElement, Font, FontWeight, IntoElement, Pixels, TextRun, WeakEntity, Window};
use kr_core::{
    model::{actions::ActionKind, window::WindowFlag},
    presentation::{
        actions::{ActionItem, ActionRows},
        chrome_layout::{
            address_action_capacity, place_address_actions, toolbar_extension_capacity,
        },
    },
};
use kr_ui::{
    Theme,
    tokens::{chrome::ADDRESS_CONTROLS, menus::TRANSLATION},
};

use crate::{
    ShellSession, chrome::caption_controls::CaptionControlsCollector, header::ToolbarColors,
};

pub(crate) use self::reorder::ExtensionReorder;
use self::tile::ActionTile;

/// Cached row membership and reusable capacity buffers.
#[derive(Default)]
pub(crate) struct ToolbarActions {
    rows: ActionRows,
    page_kinds: Vec<ActionKind>,
    visible: RefCell<Vec<bool>>,
    extensions: usize,
    separate_extensions: bool,
    /// Drag reordering for whichever strip shows the extensions; the browser
    /// keeps them pinned there (`chrome_header.cpp:1429-1430, 1628-1641`).
    reorder: Rc<ExtensionReorder>,
}

impl ToolbarActions {
    pub(crate) fn rebuild(
        &mut self,
        store: &kr_core::state::store::Store,
        layout: &kr_core::layout::shell_layout::ShellLayout,
    ) {
        let actions = store.actions();
        self.rows
            .rebuild(actions, store.window().prefs().flags, layout.quick);
        self.page_kinds.clear();
        self.page_kinds
            .extend(self.rows.page(actions).map(|item| item.kind));
        self.visible.get_mut().resize(self.page_kinds.len(), false);
        self.separate_extensions = layout.vertical_top_toolbar() && !layout.quick;
        self.extensions = self
            .rows
            .toolbar(actions)
            .filter(|item| item.kind == ActionKind::Extension)
            .count();
    }

    pub(crate) const fn rows(&self) -> &ActionRows {
        &self.rows
    }
}

pub(crate) struct ActionStrip<'a> {
    model: &'a ShellSession,
    session: &'a WeakEntity<ShellSession>,
    collector: &'a Rc<RefCell<CaptionControlsCollector>>,
    colors: ToolbarColors,
    sidebar: bool,
}

impl<'a> ActionStrip<'a> {
    pub(crate) const fn new(
        model: &'a ShellSession,
        session: &'a WeakEntity<ShellSession>,
        collector: &'a Rc<RefCell<CaptionControlsCollector>>,
        colors: ToolbarColors,
        sidebar: bool,
    ) -> Self {
        Self {
            model,
            session,
            collector,
            colors,
            sidebar,
        }
    }

    fn render(
        &self,
        item: ActionItem<'_>,
        field: bool,
        reorder: Option<&Rc<ExtensionReorder>>,
    ) -> AnyElement {
        let image = item.icon.and_then(|id| self.model.resolve_image(id));
        let reorder = reorder
            .filter(|_| item.reorderable_extension)
            .map(Rc::clone);
        let tools_visible = item.kind == ActionKind::SiteTools && self.tools_visible();
        ActionTile::new(item, self.session.clone(), self.colors, field, self.sidebar)
            .image(image)
            .collector(Rc::clone(self.collector))
            .reorder(reorder)
            .tools_visible(tools_visible)
            .into_any_element()
    }

    /// The Site Tools indicator runs only in an active window whose header is
    /// visible (`chrome_header.cpp:573, 1658-1663`).
    fn tools_visible(&self) -> bool {
        let layout = self.model.layout();
        let chrome_visible = if self.sidebar {
            layout.sidebar_visible
        } else {
            layout.toolbar_visible
        };
        chrome_visible
            && self
                .model
                .store()
                .window()
                .window
                .flags
                .has(WindowFlag::Active)
    }

    /// The strip's reorder state when it shows the extensions and the browser
    /// can move them.
    fn reorder(&self, toolbar: bool) -> Option<&Rc<ExtensionReorder>> {
        let layout = self.model.toolbar_actions();
        ((layout.extensions != 0) == toolbar && self.model.browser().can_move_extension_action())
            .then_some(&layout.reorder)
    }

    /// The address-field actions that fit `width`, and the width they take.
    /// The zoom and translation chips are wider than a button, so the URL's
    /// ellipsis budget uses their real width, as the field's star column
    /// does (`chrome_header.cpp:1406`).
    pub(crate) fn page(
        &self,
        width: f32,
        window: &Window,
        theme: &Theme,
    ) -> (Vec<AnyElement>, f32) {
        let layout = self.model.toolbar_actions();
        let mut visible = layout.visible.borrow_mut();
        place_address_actions(
            &layout.page_kinds,
            address_action_capacity(width, self.sidebar, self.model.layout().look.metrics()),
            &mut visible,
        );
        let actions = self.model.store().actions();
        let reorder = self.reorder(false);
        if let Some(reorder) = reorder {
            reorder.set_tiles(
                layout
                    .rows
                    .page(actions)
                    .zip(visible.iter())
                    .filter(|(item, visible)| **visible && item.reorderable_extension)
                    .map(|(item, _)| item.id),
            );
        }
        // Element construction here only reads the decoded image cache and
        // copies view data. App and browser callbacks run after this borrow ends.
        let mut extent = 0.0;
        let tiles = layout
            .rows
            .page(actions)
            .zip(visible.iter())
            .filter(|(_, visible)| **visible)
            .map(|(item, _)| {
                extent += tile_extent(&item, window, theme);
                self.render(item, true, reorder)
            })
            .collect();
        (tiles, extent)
    }

    /// Every address-field action, for a field that never drops one
    /// (the quick window's, `chrome_header.cpp:969-980`).
    pub(crate) fn every_page(&self) -> Vec<AnyElement> {
        let actions = self.model.store().actions();
        self.model
            .toolbar_actions()
            .rows
            .page(actions)
            .map(|item| self.render(item, true, None))
            .collect()
    }

    pub(crate) fn toolbar(&self, width: f32, fixed: f32, theme: &Theme) -> (Vec<AnyElement>, f32) {
        let layout = self.model.toolbar_actions();
        let actions = self.model.store().actions();
        let extent = f32::from(theme.spacing.button_size + 2.0 * theme.spacing.button_margin);
        let fixed_actions = layout
            .rows
            .toolbar(actions)
            .filter(|item| item.kind != ActionKind::Extension)
            .count();
        let fixed = fixed + extent * fixed_actions as f32;
        let capacity = if layout.separate_extensions {
            toolbar_extension_capacity(
                width,
                fixed,
                layout.extensions,
                self.model.layout().look.metrics(),
            )
        } else {
            layout.extensions
        };
        let shown = || {
            let mut remaining = capacity;
            layout.rows.toolbar(actions).filter(move |item| {
                if item.kind != ActionKind::Extension {
                    return true;
                }
                let show = remaining != 0;
                remaining = remaining.saturating_sub(1);
                show
            })
        };
        let reorder = self.reorder(true);
        if let Some(reorder) = reorder {
            reorder.set_tiles(
                shown()
                    .filter(|item| item.reorderable_extension)
                    .map(|item| item.id),
            );
        }
        let rows: Vec<_> = shown()
            .map(|item| self.render(item, false, reorder))
            .collect();
        let width = extent * rows.len() as f32;
        (rows, width)
    }
}

/// The width one action takes in its strip, margins included, matching
/// `ActionTile`'s layout.
fn tile_extent(item: &ActionItem<'_>, window: &Window, theme: &Theme) -> f32 {
    let margin = f32::from(theme.spacing.button_margin);
    let small = theme.scale_font(theme.typography.size_small);
    if item.kind == ActionKind::ZoomReset {
        let label = text_width(item.label, FontWeight::NORMAL, small, window, theme);
        return 2.0f32.mul_add(
            margin + f32::from(ADDRESS_CONTROLS.zoom_chip_padding),
            label,
        );
    }
    if item.kind == ActionKind::Translate && !item.badge.is_empty() {
        let text = text_width(item.badge, FontWeight::BOLD, small, window, theme);
        let badge = f32::from(TRANSLATION.chip_min_width)
            .max(2.0f32.mul_add(f32::from(TRANSLATION.chip_padding), text));
        return 4.0f32.mul_add(
            margin,
            f32::from(theme.spacing.action_icon_size) + f32::from(TRANSLATION.chip_gap) + badge,
        );
    }
    2.0f32.mul_add(margin, f32::from(theme.spacing.button_size))
}

fn text_width(text: &str, weight: FontWeight, size: Pixels, window: &Window, theme: &Theme) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let runs = [TextRun {
        len: text.len(),
        font: Font {
            family: theme.typography.family.clone(),
            weight,
            ..Font::default()
        },
        color: gpui::transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), size, &runs, None);
    f32::from(line.width).ceil()
}
