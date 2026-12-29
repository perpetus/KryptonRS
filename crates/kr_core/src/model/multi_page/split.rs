use crate::core::ids::{SpaceId, SplitGroupId, TabId};
use crate::model::tabs::{Tab, TabFlag};

use super::{
    MultiPageError,
    split_layout::{decode, reset_weights},
    split_tree,
};

/// Maximum number of visible pages per split.
pub const MAX_SPLIT_MEMBERS: usize = 4;
/// A split needs one fewer divider than members.
pub const MAX_SPLIT_DIVIDERS: usize = MAX_SPLIT_MEMBERS - 1;
pub(super) const MINIMUM_WEIGHT: f32 = 0.07;

/// The browser's split arrangement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SplitLayout {
    #[default]
    Columns,
    Rows,
    Grid,
    WideLeft,
    WideRight,
    WideCenter,
    MainLeft,
    MainRight,
    MainTop,
    MainBottom,
    /// Placing a page made it, and no other layout describes it. The group's
    /// topology does.
    Custom,
}

impl SplitLayout {
    /// Whether this arrangement is available as a snap layout.
    #[must_use]
    pub const fn is_snap(self) -> bool {
        !matches!(self, Self::Columns | Self::Rows | Self::Grid | Self::Custom)
    }
}

/// A window-scoped split. Each accepted edit advances its revision.
#[derive(Clone, Copy, Debug)]
pub struct SplitGroup {
    pub id: SplitGroupId,
    pub space: Option<SpaceId>,
    pub revision: u64,
    pub layout: SplitLayout,
    /// How a custom layout divides the page area, and 0 for the others.
    pub topology: u32,
    pub(super) count: usize,
    pub(super) members: [TabId; MAX_SPLIT_MEMBERS],
    pub active: TabId,
    pub weights: [f32; MAX_SPLIT_DIVIDERS],
}

impl PartialEq for SplitGroup {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.space == other.space
            && self.revision == other.revision
            && self.layout == other.layout
            && self.topology == other.topology
            && self.tabs() == other.tabs()
            && self.active == other.active
            && self.weights == other.weights
    }
}

impl SplitGroup {
    /// Validates a published revision and preserves its pane weights. Only a
    /// custom layout has a topology.
    #[expect(
        clippy::too_many_arguments,
        reason = "These are the fields of the published record"
    )]
    pub fn from_publication(
        id: SplitGroupId,
        space: Option<SpaceId>,
        revision: u64,
        layout: SplitLayout,
        topology: u32,
        tabs: &[TabId],
        active: TabId,
        weights: [f32; MAX_SPLIT_DIVIDERS],
    ) -> Result<Self, MultiPageError> {
        if !(2..=MAX_SPLIT_MEMBERS).contains(&tabs.len()) {
            return Err(MultiPageError::InvalidGroup);
        }
        let mut members = [active; MAX_SPLIT_MEMBERS];
        members.split_at_mut(tabs.len()).0.copy_from_slice(tabs);
        let group = Self {
            id,
            space,
            revision,
            layout,
            topology: if layout == SplitLayout::Custom {
                topology
            } else {
                0
            },
            count: tabs.len(),
            members,
            active,
            weights,
        };
        group
            .is_valid()
            .then_some(group)
            .ok_or(MultiPageError::InvalidGroup)
    }

    /// Members in display order.
    #[must_use]
    pub fn tabs(&self) -> &[TabId] {
        self.members.split_at(self.count).0
    }

    /// Validates mutable fields and the current member set.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.revision != 0
            && (2..=MAX_SPLIT_MEMBERS).contains(&self.count)
            && self.tabs().contains(&self.active)
            && self
                .tabs()
                .iter()
                .enumerate()
                .all(|(i, tab)| !self.tabs().split_at(i).0.contains(tab))
            && self
                .weights
                .iter()
                .all(|w| (MINIMUM_WEIGHT..=1.0 - MINIMUM_WEIGHT).contains(w))
            && (self.layout != SplitLayout::Custom || decode(self.topology, self.count).is_some())
    }
}

/// Where a tab goes, seen from the page it is placed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SplitSide {
    /// Before it in reading order.
    Start,
    End,
    Top,
    Bottom,
    /// The place of that page.
    Center,
}

/// The mutation submitted by a split control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitEdit {
    Activate(TabId),
    Layout(SplitLayout),
    Insert {
        tab: TabId,
        space: Option<SpaceId>,
        index: usize,
    },
    Detach(TabId),
    Move {
        tab: TabId,
        index: usize,
    },
    /// Puts a tab on a side of a page, or of the whole split without a target.
    /// A tab from outside joins the split.
    Place {
        tab: TabId,
        space: Option<SpaceId>,
        target: Option<TabId>,
        side: SplitSide,
    },
    /// The divider's distance from the start of its row, as a share of the row.
    Resize {
        divider: usize,
        weight: f32,
    },
    Unsplit,
    Workspace(SpaceId),
}

/// Starts a split with the default proportions for its arrangement.
pub fn make_split(
    id: SplitGroupId,
    space: Option<SpaceId>,
    tabs: &[TabId],
    active: TabId,
    layout: SplitLayout,
) -> Result<SplitGroup, MultiPageError> {
    let mut group = SplitGroup::from_publication(
        id,
        space,
        1,
        layout,
        0,
        tabs,
        active,
        [0.5; MAX_SPLIT_DIVIDERS],
    )?;
    reset_weights(&mut group);
    Ok(group)
}

/// Returns a revised split or dissolves it without closing any tabs.
#[expect(
    clippy::indexing_slicing,
    reason = "Member and divider indices are validated against the fixed-size split before access"
)]
pub fn reduce_split(
    group: &SplitGroup,
    revision: u64,
    edit: SplitEdit,
) -> Result<Option<SplitGroup>, MultiPageError> {
    use MultiPageError::{
        DuplicateTab, Full, InvalidGeometry, InvalidGroup, InvalidTab, StaleRevision,
        WrongWorkspace,
    };

    if !group.is_valid() {
        return Err(InvalidGroup);
    }
    let next_revision = revision
        .checked_add(1)
        .filter(|_| revision == group.revision)
        .ok_or(StaleRevision)?;
    let position = |tab| group.tabs().iter().position(|candidate| *candidate == tab);
    let mut next = *group;
    match edit {
        SplitEdit::Activate(tab) => {
            position(tab).ok_or(InvalidTab)?;
            next.active = tab;
        }
        SplitEdit::Layout(layout) => {
            if layout == SplitLayout::Custom {
                return Err(InvalidGroup);
            }
            next.layout = layout;
            next.topology = 0;
            reset_weights(&mut next);
        }
        SplitEdit::Insert { tab, space, index } => {
            if next.count == MAX_SPLIT_MEMBERS {
                return Err(Full);
            }
            if index > next.count {
                return Err(InvalidTab);
            }
            if position(tab).is_some() {
                return Err(DuplicateTab);
            }
            if space != next.space {
                return Err(WrongWorkspace);
            }
            next.members.copy_within(index..next.count, index + 1);
            next.members[index] = tab;
            next.count += 1;
            if next.layout == SplitLayout::Custom {
                next.layout = SplitLayout::Grid;
                next.topology = 0;
            }
            reset_weights(&mut next);
        }
        SplitEdit::Detach(tab) => {
            let index = position(tab).ok_or(InvalidTab)?;
            if next.count == 2 {
                return Ok(None);
            }
            // The other pages stay where they are, and its neighbours share its
            // place.
            next = split_tree::remove(group, tab).ok_or(InvalidTab)?;
            if next.active == tab {
                let last = index + 1 == group.count;
                next.active = group.members[if last { index - 1 } else { index + 1 }];
            }
        }
        SplitEdit::Move { tab, index } => {
            let from = position(tab).ok_or(InvalidTab)?;
            if index >= next.count {
                return Err(InvalidTab);
            }
            if from < index {
                next.members[from..=index].rotate_left(1);
            } else {
                next.members[index..=from].rotate_right(1);
            }
        }
        SplitEdit::Resize { divider, weight } => {
            if divider >= next.count - 1 || !weight.is_finite() {
                return Err(InvalidGeometry);
            }
            next = split_tree::resize(group, divider, weight);
        }
        SplitEdit::Place {
            tab,
            space,
            target,
            side,
        } => {
            if position(tab).is_none() {
                if next.count == MAX_SPLIT_MEMBERS {
                    return Err(Full);
                }
                if space != next.space {
                    return Err(WrongWorkspace);
                }
            }
            next = split_tree::place(group, tab, target, side)?;
        }
        SplitEdit::Unsplit => return Ok(None),
        SplitEdit::Workspace(space) => next.space = Some(space),
    }
    next.revision = next_revision;
    Ok(Some(next))
}

/// A tab either joins a split directly or is copied into a regular tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitSource {
    Original(TabId),
    Copy(TabId),
}

/// An allocation-free plan in the original selection order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitCopyPlan {
    count: usize,
    sources: [SplitSource; MAX_SPLIT_MEMBERS],
    pub pinned: bool,
}

/// Only the publication fields that affect the split copy rule.
#[derive(Clone, Copy, Debug)]
pub struct SplitCopyTab {
    pub id: TabId,
    pub space: Option<SpaceId>,
    pub flags: crate::core::flags::Flags<TabFlag>,
}

impl SplitCopyPlan {
    /// The sources requested for the new split.
    #[must_use]
    pub fn sources(&self) -> &[SplitSource] {
        self.sources.split_at(self.count).0
    }
}

/// Essential tabs and pins from a mixed group produce regular copies.
pub fn plan_split_copies(
    selected: &[SplitCopyTab],
    space: Option<SpaceId>,
) -> Result<SplitCopyPlan, MultiPageError> {
    let [first, _, ..] = selected else {
        return Err(MultiPageError::InvalidGroup);
    };
    if selected.len() > MAX_SPLIT_MEMBERS {
        return Err(MultiPageError::InvalidGroup);
    }
    let mut pinned = true;
    for (index, tab) in selected.iter().enumerate() {
        let essential = tab.flags.has(TabFlag::Favorite);
        if tab.space != space && !essential {
            return Err(MultiPageError::WrongWorkspace);
        }
        if selected
            .split_at(index)
            .0
            .iter()
            .any(|previous| previous.id == tab.id)
        {
            return Err(MultiPageError::DuplicateTab);
        }
        pinned &= !essential && tab.flags.has(TabFlag::Pinned);
    }
    let mut plan = SplitCopyPlan {
        count: selected.len(),
        sources: [SplitSource::Original(first.id); MAX_SPLIT_MEMBERS],
        pinned,
    };
    for (source, tab) in plan.sources.iter_mut().zip(selected) {
        *source = if tab.flags.has(TabFlag::Favorite) || (tab.flags.has(TabFlag::Pinned) && !pinned)
        {
            SplitSource::Copy(tab.id)
        } else {
            SplitSource::Original(tab.id)
        };
    }
    Ok(plan)
}

/// Restoration is all-or-nothing. Every member must have the same pin status.
#[must_use]
pub fn can_restore_split(group: &SplitGroup, restored: &[Tab]) -> bool {
    if !group.is_valid() {
        return false;
    }
    let mut pinned = None;
    for id in group.tabs() {
        let Some(tab) = restored.iter().find(|tab| tab.id == *id) else {
            return false;
        };
        if tab.space != group.space || tab.flags.has(TabFlag::Favorite) {
            return false;
        }
        let member_pinned = tab.flags.has(TabFlag::Pinned);
        if pinned.is_some_and(|p| p != member_pinned) {
            return false;
        }
        pinned = Some(member_pinned);
    }
    true
}
