use crate::{
    core::{
        flags::Flags,
        ids::{SpaceId, SplitGroupId, TabId},
    },
    model::{
        multi_page::split::{MAX_SPLIT_MEMBERS, SplitEdit, SplitLayout},
        tabs::TabFlag,
    },
    presentation::multi_page::SplitDrop,
    state::store::Store,
};

/// Where a dropped tab lands beside the tab under the pointer, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitSide {
    Before,
    After,
}

impl SplitSide {
    /// The new member's index, given its neighbour's.
    #[must_use]
    pub const fn index(self, neighbour: usize) -> usize {
        match self {
            Self::Before => neighbour,
            Self::After => neighbour + 1,
        }
    }
}

/// The multi-page browser command produced by a drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitDropCommand {
    /// Reuses the browser's normal split creation flow for saved or split tabs.
    Create {
        dragged: TabId,
        /// Members in display order. Unused trailing entries are empty.
        members: [Option<TabId>; MAX_SPLIT_MEMBERS],
        layout: SplitLayout,
    },
    /// Edits the current split at the revision captured when the drag commits.
    Edit {
        tab: TabId,
        group: SplitGroupId,
        revision: u64,
        space: Option<SpaceId>,
        layout: SplitLayout,
        edit: SplitEdit,
        /// For an insert, activate the dragged tab only after host acceptance.
        activate_on_success: bool,
    },
}

impl Store {
    /// Classifies a hovered split target against the current browser model.
    #[must_use]
    pub fn split_drop_at(&self, dragged: TabId, target: TabId, can_multi_page: bool) -> SplitDrop {
        if !can_multi_page || self.onboarding.open || dragged == target {
            return SplitDrop::Reorder;
        }
        let active_space = self.workspaces.active();
        let available = |id| {
            self.tabs.find(id).is_some_and(|tab| {
                !self.multi_page.is_transient_tab(id)
                    && (active_space.is_none()
                        || tab.space == active_space
                        || tab.flags.has(TabFlag::Favorite))
            })
        };
        if !available(dragged) || !available(target) {
            return SplitDrop::Reorder;
        }
        if self.multi_page.split_for_tab(target).is_some_and(|group| {
            group.tabs().len() >= MAX_SPLIT_MEMBERS
                || self
                    .multi_page
                    .split_for_tab(dragged)
                    .is_some_and(|source| source.id == group.id)
        }) {
            return SplitDrop::Blocked;
        }
        SplitDrop::Available
    }

    /// Revalidates a split drop at commit time and chooses insert or creation.
    #[must_use]
    pub fn drop_tab_to_split(
        &self,
        dragged: TabId,
        target: TabId,
        side: SplitSide,
        can_multi_page: bool,
    ) -> Option<SplitDropCommand> {
        if self.split_drop_at(dragged, target, can_multi_page) != SplitDrop::Available {
            return None;
        }
        let Some(group) = self.multi_page.split_for_tab(target) else {
            let (first, second) = match side {
                SplitSide::Before => (dragged, target),
                SplitSide::After => (target, dragged),
            };
            return Some(SplitDropCommand::Create {
                dragged,
                members: [Some(first), Some(second), None, None],
                layout: SplitLayout::Columns,
            });
        };
        let members = group.tabs();
        let index = side.index(members.iter().position(|&tab| tab == target)?);
        let source = self.tabs.find(dragged)?;
        let target = self.tabs.find(target)?;
        let saved = Flags::from(TabFlag::Favorite) | TabFlag::Pinned.into();
        if self.multi_page.split_for_tab(dragged).is_none()
            && !source.flags.has_any(saved)
            && !target.flags.has(TabFlag::Pinned)
        {
            return Some(SplitDropCommand::Edit {
                tab: dragged,
                group: group.id,
                revision: group.revision,
                space: group.space,
                layout: group.layout,
                edit: SplitEdit::Insert {
                    tab: dragged,
                    space: group.space,
                    index,
                },
                activate_on_success: true,
            });
        }
        let (before, after) = members.split_at(index);
        let mut order = [None; MAX_SPLIT_MEMBERS];
        for (slot, id) in order.iter_mut().zip(
            before
                .iter()
                .copied()
                .chain([dragged])
                .chain(after.iter().copied()),
        ) {
            *slot = Some(id);
        }
        Some(SplitDropCommand::Create {
            dragged,
            members: order,
            layout: group.layout,
        })
    }

    /// A pane leaving its group must detach successfully before issuing its tab or folder drop.
    #[must_use]
    pub fn detach_split_pane_for_drop(&self, tab: TabId) -> Option<SplitDropCommand> {
        let group = self.multi_page.split_for_tab(tab)?;
        Some(SplitDropCommand::Edit {
            tab,
            group: group.id,
            revision: group.revision,
            space: group.space,
            layout: group.layout,
            edit: SplitEdit::Detach(tab),
            activate_on_success: false,
        })
    }
}
