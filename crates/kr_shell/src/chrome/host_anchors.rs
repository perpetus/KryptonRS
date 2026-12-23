//! Where the browser attaches its own popups: extension, translation and voice
//! panels open against these controls (`Shell::OnAnchorsChanged`,
//! `shell.cpp:982`).
//!
//! Tabs stay out. The browser opens nothing against them, and a long list
//! would send one call per visible row on every scrolled frame.

use std::{cell::RefCell, rc::Rc};

use gpui::{AnyElement, Bounds, Pixels, canvas, prelude::*};
use kr_core::{
    core::geometry::Rect,
    layout::shell_layout::ShellLayout,
    model::window::{Anchor, AnchorTarget, Element},
};

use super::caption_controls::{CaptionControlsCollector, gpui_bounds_to_rect};

type Measured = (AnchorTarget, Rect);

/// Reusable measurements of the controls the browser can attach to.
#[derive(Default)]
pub(crate) struct HostAnchors {
    /// In the sidebar surface's own coordinates.
    sidebar: Vec<Measured>,
    /// In the top bar surface's own coordinates.
    toolbar: Vec<Measured>,
    current: Vec<Anchor>,
    published: Vec<Anchor>,
}

impl HostAnchors {
    /// Forgets one surface's controls before it is measured again.
    pub(super) fn begin_surface(&mut self, sidebar: bool) {
        self.surface(sidebar).clear();
    }

    pub(super) fn record(&mut self, sidebar: bool, target: AnchorTarget, bounds: Bounds<Pixels>) {
        self.surface(sidebar)
            .push((target, gpui_bounds_to_rect(bounds)));
    }

    fn surface(&mut self, sidebar: bool) -> &mut Vec<Measured> {
        if sidebar {
            &mut self.sidebar
        } else {
            &mut self.toolbar
        }
    }

    /// Starts one frame's set with the two chrome areas themselves.
    pub(super) fn begin_frame(&mut self, layout: &ShellLayout) {
        self.current.clear();
        if layout.sidebar_visible {
            self.push(AnchorTarget::Element(Element::Sidebar), layout.sidebar);
        }
        if layout.toolbar_visible {
            self.push(AnchorTarget::Element(Element::Toolbar), layout.toolbar);
        }
    }

    /// Adds a settled surface's controls, moved into frame-client DIPs.
    pub(super) fn add_surface(&mut self, sidebar: bool, dx: f32, dy: f32) {
        let measured = std::mem::take(self.surface(sidebar));
        for &(target, bounds) in &measured {
            self.push(target, bounds.offset(dx, dy));
        }
        *self.surface(sidebar) = measured;
    }

    pub(super) fn add(&mut self, element: Element, bounds: Option<Rect>) {
        if let Some(bounds) = bounds {
            self.push(AnchorTarget::Element(element), bounds);
        }
    }

    fn push(&mut self, target: AnchorTarget, bounds: Rect) {
        if bounds.is_empty() {
            return;
        }
        let anchor = Anchor {
            target,
            bounds,
            visible: true,
        };
        match self.current.iter_mut().find(|row| row.target == target) {
            Some(row) => *row = anchor,
            None => self.current.push(anchor),
        }
    }

    /// Anchors that moved, appeared or left since the last call. Empty, and
    /// free of allocation, while nothing changes.
    pub(crate) fn take_changes(&mut self) -> Vec<Anchor> {
        let mut changes = Vec::new();
        if self.current == self.published {
            return changes;
        }
        changes.extend(
            self.current
                .iter()
                .filter(|anchor| !self.published.contains(anchor)),
        );
        changes.extend(
            self.published
                .iter()
                .filter(|old| !self.current.iter().any(|row| row.target == old.target))
                .map(|old| Anchor {
                    visible: false,
                    ..*old
                }),
        );
        self.published.clone_from(&self.current);
        changes
    }

    /// Anchors the browser currently holds.
    pub(crate) fn published(&self) -> &[Anchor] {
        &self.published
    }
}

/// Zero-paint prepaint probe recording where the browser may attach a popup.
pub(crate) fn host_anchor_probe(
    collector: Rc<RefCell<CaptionControlsCollector>>,
    sidebar: bool,
    target: AnchorTarget,
) -> AnyElement {
    canvas(
        move |bounds, _, _| {
            collector
                .borrow_mut()
                .record_host_anchor(sidebar, target, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}
