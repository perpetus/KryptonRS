//! Host-style horizontal tab closing mode controller (ported from
//! `chrome/browser/ui/views/tabs/horizontal/horizontal_tab_closing_helper.cc`).
//!
//! When a user closes a tab with the mouse while tabs are squeezed below
//! their standard width, tab widths stay frozen so the next close button lands
//! directly under the cursor. Closing mode exits once the pointer leaves the
//! watched region (expanded by 40 DIP below and 60 DIP on the trailing edge to
//! cover the new-tab button), when a tab is added or moved, or when remaining
//! tabs reach their unconstrained preferred width.

use gpui::{Bounds, Pixels, Point};
use kr_core::metrics::horizontal_tabs::{
    CLOSING_WATCHER_HORIZONTAL_SLOP, CLOSING_WATCHER_VERTICAL_SLOP,
};

/// State for keeping horizontal tab widths locked during rapid mouse closes.
#[derive(Clone, Debug, Default)]
pub(crate) struct HorizontalTabClosing {
    in_tab_close: bool,
    override_available_width: Option<f32>,
    watched_bounds: Option<Bounds<Pixels>>,
}

impl HorizontalTabClosing {
    /// Whether closing mode is currently locking regular tab widths.
    #[must_use]
    pub(crate) const fn is_active(&self) -> bool {
        self.in_tab_close
    }

    /// Locked available width for unpinned regular tabs while closing mode is
    /// active, matching `override_available_width_for_tabs_`
    /// (`horizontal_tab_closing_helper.cc:136-138, 164-170`).
    #[must_use]
    pub(crate) const fn override_available_width(&self) -> Option<f32> {
        if self.in_tab_close {
            self.override_available_width
        } else {
            None
        }
    }

    /// Stores the most recently measured strip bounds for the exit watcher.
    pub(crate) fn set_watched_bounds(&mut self, bounds: Bounds<Pixels>) {
        self.watched_bounds = Some(bounds);
    }

    /// Enters closing mode on a UI close event when more than one visible
    /// regular tab exists and the strip is squeezed below its preferred width
    /// (`MaybeEnterTabClosingMode`, `horizontal_tab_closing_helper.cc:113-149`).
    pub(crate) fn maybe_enter(
        &mut self,
        visible_regular_count: usize,
        container_width: f32,
        total_preferred_width: f32,
    ) {
        if visible_regular_count <= 1 || container_width >= total_preferred_width {
            return;
        }
        self.in_tab_close = true;
        self.override_available_width = Some(container_width.max(0.0));
    }

    /// Updates the locked width immediately before a tab is removed
    /// (`OnChildWillBeRemoved`, `horizontal_tab_closing_helper.cc:223-309`).
    ///
    /// Returns `true` if closing mode exited because of this removal.
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "mirrors the exact inputs of HorizontalTabClosingHelper::OnChildWillBeRemoved"
    )]
    pub(crate) fn on_tab_will_close(
        &mut self,
        removed_is_essential: bool,
        removed_is_active: bool,
        is_last_visible: bool,
        overflowing: bool,
        visible_regular_count: usize,
        removed_width: f32,
        inactive_width: f32,
        container_width: f32,
    ) -> bool {
        if !self.in_tab_close {
            return false;
        }
        if removed_is_essential {
            if self.override_available_width.is_none() {
                return self.exit();
            }
            return false;
        }
        if visible_regular_count <= 1 {
            return self.exit();
        }
        if !overflowing && is_last_visible && self.override_available_width.is_none() {
            return self.exit();
        }

        // Removing the active regular tab promotes an inactive tab to active
        // width, so the container shrinks by the inactive tab's width
        // (`horizontal_tab_closing_helper.cc:279-291`).
        let size_delta = if removed_is_active {
            inactive_width
        } else {
            removed_width
        };
        let current = self.override_available_width.unwrap_or(container_width);
        let next = if current <= size_delta {
            0.0
        } else {
            (current - size_delta).max(0.0)
        };
        self.override_available_width = Some(next);
        false
    }

    /// Checks after a removal echo whether the remaining tabs have reached
    /// their unconstrained preferred width (`OnChildrenRemoved`,
    /// `horizontal_tab_closing_helper.cc:311-318`).
    ///
    /// Returns `true` if closing mode exited.
    pub(crate) fn on_after_removal(&mut self, total_preferred_width: f32) -> bool {
        if self.in_tab_close
            && let Some(override_w) = self.override_available_width
            && override_w >= total_preferred_width
        {
            return self.exit();
        }
        false
    }

    /// Exits closing mode if the pointer leaves the strip's watched rectangle
    /// (`horizontal_tab_closing_helper.cc:31-33, 184-204`).
    ///
    /// Returns `true` when closing mode exited and the strip should animate
    /// tabs back to their unconstrained widths.
    pub(crate) fn on_pointer_move(&mut self, pos: Point<Pixels>, rtl: bool) -> bool {
        if !self.in_tab_close {
            return false;
        }
        let Some(bounds) = self.watched_bounds else {
            return false;
        };
        let left_slop = if rtl {
            CLOSING_WATCHER_HORIZONTAL_SLOP
        } else {
            0.0
        };
        let right_slop = if rtl {
            0.0
        } else {
            CLOSING_WATCHER_HORIZONTAL_SLOP
        };
        let x = f32::from(pos.x);
        let y = f32::from(pos.y);
        let min_x = f32::from(bounds.origin.x) - left_slop;
        let max_x = f32::from(bounds.origin.x + bounds.size.width) + right_slop;
        let min_y = f32::from(bounds.origin.y);
        let max_y = f32::from(bounds.origin.y + bounds.size.height) + CLOSING_WATCHER_VERTICAL_SLOP;

        if x < min_x || x > max_x || y < min_y || y > max_y {
            return self.exit();
        }
        false
    }

    /// Leaves closing mode and clears any locked width
    /// (`ExitTabClosingMode`, `horizontal_tab_closing_helper.cc:151-162`).
    ///
    /// Returns `true` if closing mode was active.
    pub(crate) fn exit(&mut self) -> bool {
        if !self.in_tab_close {
            return false;
        }
        self.in_tab_close = false;
        self.override_available_width = None;
        true
    }
}
