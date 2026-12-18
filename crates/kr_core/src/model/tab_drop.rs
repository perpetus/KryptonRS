use crate::core::{flags::Flags, ids::TabId};
use crate::model::tabs::{Tab, TabFlag};

/// Finds the drop index after removing the moved tab. Prefer the next neighbour.
#[must_use]
pub fn tab_drop_index(
    tabs: &[Tab],
    tab: TabId,
    previous: Option<TabId>,
    next: Option<TabId>,
) -> Option<usize> {
    let mut after_previous = None;
    for (index, item) in tabs.iter().filter(|item| item.id != tab).enumerate() {
        if Some(item.id) == next {
            return Some(index);
        }
        if Some(item.id) == previous {
            after_previous = Some(index + 1);
        }
    }
    after_previous
}

/// The sidebar section receiving a dropped tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TabDropSection {
    Keep,
    Essentials,
    Pinned,
    Regular,
}

/// Bits modified by a drop and the new values for those bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabFlagChange {
    pub mask: Flags<TabFlag>,
    pub values: Flags<TabFlag>,
}

/// Computes only the flag changes needed to enter the destination section.
#[must_use]
pub fn tab_drop_flags(flags: Flags<TabFlag>, section: TabDropSection) -> TabFlagChange {
    let mut change = TabFlagChange::default();
    let targets: &[(TabFlag, bool)] = match section {
        TabDropSection::Keep => &[],
        TabDropSection::Essentials => &[(TabFlag::Favorite, true)],
        TabDropSection::Pinned => &[(TabFlag::Favorite, false), (TabFlag::Pinned, true)],
        TabDropSection::Regular => &[(TabFlag::Favorite, false), (TabFlag::Pinned, false)],
    };
    for &(flag, target) in targets {
        if flags.has(flag) != target {
            change.mask.set(flag, true);
            change.values.set(flag, target);
        }
    }
    change
}
