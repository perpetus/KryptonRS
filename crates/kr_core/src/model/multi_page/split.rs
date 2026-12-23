use crate::core::ids::{SpaceId, SplitGroupId, TabId};
use crate::model::tabs::{Tab, TabFlag};

use super::{MultiPageError, split_layout::reset_weights};

/// Maximum number of visible pages per split.
pub const MAX_SPLIT_MEMBERS: usize = 4;
/// A split needs one fewer divider than members.
pub const MAX_SPLIT_DIVIDERS: usize = MAX_SPLIT_MEMBERS - 1;
const MINIMUM_WEIGHT: f32 = 0.07;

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
}

impl SplitLayout {
    /// Whether this arrangement is available as a snap layout.
    #[must_use]
    pub const fn is_snap(self) -> bool {
        !matches!(self, Self::Columns | Self::Rows | Self::Grid)
    }
}

/// A window-scoped split. Each accepted edit advances its revision.
#[derive(Clone, Copy, Debug)]
pub struct SplitGroup {
    pub id: SplitGroupId,
    pub space: Option<SpaceId>,
    pub revision: u64,
    pub layout: SplitLayout,
    count: usize,
    members: [TabId; MAX_SPLIT_MEMBERS],
    pub active: TabId,
    pub weights: [f32; MAX_SPLIT_DIVIDERS],
}

impl PartialEq for SplitGroup {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.space == other.space
            && self.revision == other.revision
            && self.layout == other.layout
            && self.tabs() == other.tabs()
            && self.active == other.active
            && self.weights == other.weights
    }
}

impl SplitGroup {
    /// Validates a published revision and preserves its pane weights.
    pub fn from_publication(
        id: SplitGroupId,
        space: Option<SpaceId>,
        revision: u64,
        layout: SplitLayout,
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
    }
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
            next.layout = layout;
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
            reset_weights(&mut next);
        }
        SplitEdit::Detach(tab) => {
            let index = position(tab).ok_or(InvalidTab)?;
            if next.count == 2 {
                return Ok(None);
            }
            next.members.copy_within(index + 1..next.count, index);
            next.count -= 1;
            if next.active == tab {
                next.active = next.members[index.min(next.count - 1)];
            }
            reset_weights(&mut next);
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
            next.weights[divider] = weight.clamp(MINIMUM_WEIGHT, 1.0 - MINIMUM_WEIGHT);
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
