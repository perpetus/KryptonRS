use std::collections::HashMap;

use crate::core::{
    geometry::Rect,
    ids::{SpaceId, SplitGroupId, TabId},
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    multi_page::{
        glance::{GlanceState, presented_tab},
        split::{MAX_SPLIT_MEMBERS, SplitEdit, SplitGroup, SplitLayout, reduce_split},
    },
    tabs::TabFlag,
};
use crate::state::tabs::TabsState;

/// A split chooser may change membership or just the arrangement of a current group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitChooserMode {
    Selection,
    Layout {
        target: TabId,
        anchor: Rect,
        group: SplitGroupId,
        revision: u64,
    },
}

/// Current split controls. The selected pane IDs fit in one inline array.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitChooserState {
    pub layout: SplitLayout,
    pub mode: SplitChooserMode,
    pub serial: u64,
    selected: [Option<TabId>; MAX_SPLIT_MEMBERS],
}

impl SplitChooserState {
    /// Returns the selected IDs in pane order.
    pub fn selected(&self) -> impl Iterator<Item = TabId> + '_ {
        self.selected.iter().flatten().copied()
    }
}

/// The view outputs affected by a browser multi-page update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MultiPageChange {
    pub multi_page: bool,
    pub tabs: bool,
    pub active_tab: bool,
}

impl MultiPageChange {
    fn combine(&mut self, next: Self) {
        self.multi_page |= next.multi_page;
        self.tabs |= next.tabs;
        self.active_tab |= next.active_tab;
    }
}

/// Split indexes are allocated only after the first accepted browser update.
#[derive(Debug, Default)]
struct MultiPageData {
    groups: HashMap<SplitGroupId, SplitGroup>,
    membership: HashMap<TabId, SplitGroupId>,
    glance: GlanceState,
}

/// Browser-owned split and glance state plus the local split chooser.
#[derive(Debug, Default)]
pub struct MultiPageState {
    data: Option<Box<MultiPageData>>,
    chooser: Option<SplitChooserState>,
    chooser_serial: u64,
}

impl MultiPageState {
    /// Whether the window currently hosts a split or glance.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.data
            .as_ref()
            .is_some_and(|data| !data.groups.is_empty() || data.glance.identity().is_some())
    }

    /// Current split chooser, if visible.
    #[must_use]
    pub const fn chooser(&self) -> Option<&SplitChooserState> {
        self.chooser.as_ref()
    }

    /// Returns the current glance or its most recently closed generation.
    #[must_use]
    pub fn glance(&self) -> GlanceState {
        self.data
            .as_ref()
            .map_or_else(GlanceState::default, |data| data.glance)
    }

    /// A transient child is displayed through its parent in tab controls.
    #[must_use]
    pub fn presented_tab(&self, active: Option<TabId>) -> Option<TabId> {
        presented_tab(active, self.glance())
    }

    /// Whether the tab is hosted in a transient glance.
    #[must_use]
    pub fn is_transient_tab(&self, tab: TabId) -> bool {
        self.glance()
            .identity()
            .is_some_and(|identity| identity.child == tab)
    }

    /// Looks up a group in constant time by any of its member tabs.
    #[must_use]
    pub fn split_for_tab(&self, tab: TabId) -> Option<&SplitGroup> {
        let data = self.data.as_ref()?;
        data.groups.get(data.membership.get(&tab)?)
    }

    /// Looks up a group in constant time by its split identifier.
    #[must_use]
    pub fn split_by_id(&self, id: SplitGroupId) -> Option<&SplitGroup> {
        self.data.as_ref()?.groups.get(&id)
    }

    /// Starts the chooser from the active pane or its existing split.
    pub fn open_chooser(&mut self, tabs: &TabsState) -> Result {
        let active = self
            .presented_tab(tabs.active())
            .filter(|&id| tabs.find(id).is_some())
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "A split requires an active tab"))?;
        let (selection, layout) = self.split_for_tab(active).map_or(
            ([Some(active), None, None, None], SplitLayout::Columns),
            |group| (pack_selection(group.tabs()), group.layout),
        );
        self.chooser_serial = self.chooser_serial.wrapping_add(1);
        self.chooser = Some(SplitChooserState {
            layout,
            mode: SplitChooserMode::Selection,
            serial: self.chooser_serial,
            selected: selection,
        });
        Ok(())
    }

    /// Validates a new chooser selection against the current browser tabs.
    pub fn set_selection(
        &mut self,
        tabs: &TabsState,
        active_space: Option<SpaceId>,
        selected: &[TabId],
    ) -> Result {
        if self.chooser.is_none() || !(1..=MAX_SPLIT_MEMBERS).contains(&selected.len()) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Choose one to four tabs",
            ));
        }
        for (index, &id) in selected.iter().enumerate() {
            let Some(tab) = tabs.find(id) else {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Tab is unavailable for split",
                ));
            };
            if self.is_transient_tab(id)
                || (active_space.is_some()
                    && tab.space != active_space
                    && !tab.flags.has(TabFlag::Favorite))
            {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Tab is unavailable for split",
                ));
            }
            if selected.split_at(index).0.contains(&id) {
                return Err(Error::new(
                    ErrorCode::InvalidArgument,
                    "Duplicate split selection",
                ));
            }
        }
        if let Some(chooser) = &mut self.chooser {
            chooser.selected = pack_selection(selected);
        }
        Ok(())
    }

    /// Opens arrangement controls tied to the current split revision.
    pub fn open_options(&mut self, tabs: &TabsState, tab: TabId, anchor: Rect) -> Result {
        let group = self
            .split_for_tab(tab)
            .filter(|_| tabs.find(tab).is_some())
            .ok_or_else(|| {
                Error::new(ErrorCode::NotFound, "Split options require a current pane")
            })?;
        if anchor.is_empty()
            || ![anchor.x, anchor.y, anchor.width, anchor.height]
                .into_iter()
                .all(f32::is_finite)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid split menu anchor",
            ));
        }
        let (layout, group_id, revision, selected) = (
            group.layout,
            group.id,
            group.revision,
            pack_selection(group.tabs()),
        );
        self.chooser_serial = self.chooser_serial.wrapping_add(1);
        self.chooser = Some(SplitChooserState {
            layout,
            mode: SplitChooserMode::Layout {
                target: tab,
                anchor,
                group: group_id,
                revision,
            },
            serial: self.chooser_serial,
            selected,
        });
        Ok(())
    }

    /// Updates the chooser's current arrangement.
    pub fn set_chooser_layout(&mut self, layout: SplitLayout) -> bool {
        let Some(chooser) = &mut self.chooser else {
            return false;
        };
        let changed = chooser.layout != layout;
        chooser.layout = layout;
        changed
    }

    /// Closes the local chooser.
    pub fn close_chooser(&mut self) -> bool {
        self.chooser.take().is_some()
    }

    /// Applies an authoritative split group after validating its membership and revision.
    pub fn upsert_split(&mut self, tabs: &TabsState, group: SplitGroup) -> Result<MultiPageChange> {
        if !group.is_valid() {
            return Err(invalid_multi_page());
        }
        let mut pinned = None;
        for &id in group.tabs() {
            let Some(tab) = tabs.find(id) else {
                return Err(invalid_multi_page());
            };
            if tab.space != group.space
                || tab.flags.has(TabFlag::Favorite)
                || self.is_transient_tab(id)
                || self
                    .split_for_tab(id)
                    .is_some_and(|existing| existing.id != group.id)
            {
                return Err(invalid_multi_page());
            }
            let member_pinned = tab.flags.has(TabFlag::Pinned);
            if pinned.is_some_and(|previous| previous != member_pinned) {
                return Err(invalid_multi_page());
            }
            pinned = Some(member_pinned);
        }

        let data = self.data.get_or_insert_with(Box::default);
        if let Some(previous) = data.groups.get_mut(&group.id) {
            if *previous == group {
                return Ok(MultiPageChange::default());
            }
            if group.revision <= previous.revision {
                return Err(invalid_multi_page());
            }
            if previous.space == group.space && previous.tabs() == group.tabs() {
                let active_tab = previous.active != group.active;
                // The browser places the pages. A divider that follows the
                // pointer changes nothing that is drawn here.
                let multi_page = active_tab
                    || previous.layout != group.layout
                    || previous.topology != group.topology;
                *previous = group;
                return Ok(MultiPageChange {
                    multi_page,
                    tabs: false,
                    active_tab,
                });
            }
            data.membership.reserve(group.tabs().len());
            for &id in previous.tabs() {
                if !group.tabs().contains(&id) {
                    data.membership.remove(&id);
                }
            }
        } else {
            data.groups.reserve(1);
            data.membership.reserve(group.tabs().len());
        }
        data.membership
            .extend(group.tabs().iter().map(|&tab| (tab, group.id)));
        data.groups.insert(group.id, group);
        Ok(MultiPageChange {
            multi_page: true,
            tabs: true,
            active_tab: true,
        })
    }

    /// Removes a split if the browser revision is current.
    pub fn remove_split(&mut self, id: SplitGroupId, revision: u64) -> Result<MultiPageChange> {
        if revision == 0 {
            return Err(invalid_multi_page());
        }
        let Some(data) = &mut self.data else {
            return Ok(MultiPageChange::default());
        };
        let Some(group) = data.groups.get(&id) else {
            return Ok(MultiPageChange::default());
        };
        if revision < group.revision {
            return Err(invalid_multi_page());
        }
        for tab in group.tabs() {
            data.membership.remove(tab);
        }
        data.groups.remove(&id);
        if self.chooser.as_ref().is_some_and(
            |chooser| matches!(chooser.mode, SplitChooserMode::Layout { group, .. } if group == id),
        ) {
            self.chooser = None;
        }
        Ok(MultiPageChange {
            multi_page: true,
            tabs: true,
            active_tab: false,
        })
    }

    /// Accepts the browser's glance only if it refers to the current interaction generation.
    pub fn set_glance(&mut self, tabs: &TabsState, state: GlanceState) -> Result<MultiPageChange> {
        let next = state.identity();
        if let Some(identity) = next
            && (tabs.find(identity.parent).is_none()
                || tabs.find(identity.child).is_none()
                || self.split_for_tab(identity.child).is_some())
        {
            return Err(invalid_multi_page());
        }
        if self.data.is_none() && next.is_none() {
            return Ok(MultiPageChange::default());
        }
        let previous = self.glance();
        if previous == state {
            return Ok(MultiPageChange::default());
        }
        let previous_identity = previous.identity();
        let stale = state.generation() < previous.generation()
            || match (previous_identity, next) {
                (Some(_), None) => state.generation() != previous.generation(),
                (Some(old), Some(new)) => old != new,
                (None, Some(_)) => state.generation() <= previous.generation(),
                (None, None) => false,
            };
        if stale {
            return Err(invalid_multi_page());
        }
        let membership_changed =
            previous_identity.map(|old| old.child) != next.map(|new| new.child);
        self.data.get_or_insert_with(Box::default).glance = state;
        Ok(MultiPageChange {
            multi_page: true,
            tabs: membership_changed,
            active_tab: membership_changed,
        })
    }

    /// Detaches a closing tab while the remaining browser panes are still indexed.
    pub fn forget_tab(&mut self, tabs: &TabsState, id: TabId) -> MultiPageChange {
        let mut changed = MultiPageChange::default();
        if let Some(group) = self.split_for_tab(id).copied() {
            let update = match reduce_split(&group, group.revision, SplitEdit::Detach(id)) {
                Ok(Some(next)) => self.upsert_split(tabs, next),
                _ => self.remove_split(group.id, group.revision),
            };
            if let Ok(update) = update {
                changed.combine(update);
            }
        }
        if let Some(data) = &mut self.data
            && data
                .glance
                .identity()
                .is_some_and(|identity| identity.parent == id || identity.child == id)
        {
            data.glance = GlanceState::closed_at(data.glance.generation());
            changed.combine(MultiPageChange {
                multi_page: true,
                tabs: true,
                active_tab: true,
            });
        }
        changed
    }
}

fn pack_selection(selected: &[TabId]) -> [Option<TabId>; MAX_SPLIT_MEMBERS] {
    let mut packed = [None; MAX_SPLIT_MEMBERS];
    for (slot, &tab) in packed.iter_mut().zip(selected) {
        *slot = Some(tab);
    }
    packed
}

fn invalid_multi_page() -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        "Invalid or stale multi-page state",
    )
}
