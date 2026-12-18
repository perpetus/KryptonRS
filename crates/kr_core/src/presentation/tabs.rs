//! Tab rows and section membership in browser order.

use crate::core::flags::Flags;
use crate::model::appearance::AppearanceFlag;

/// Keep sleeping-tab tint tied to the user's appearance preference.
#[must_use]
pub fn gray_sleeping_tabs(appearance: Flags<AppearanceFlag>) -> bool {
    !appearance.has(AppearanceFlag::FullColorSleepingTabs)
}

use crate::core::ids::{FolderId, ImageId, SpaceId, SplitGroupId, TabId};
use crate::model::layout::TabLayout;
use crate::model::multi_page::split::SplitGroup;
use crate::model::tabs::{Tab, TabFlag};
use crate::presentation::folders::{FolderItem, FolderRow, FolderRows};
use crate::state::{folder_state::FolderState, multi_page_state::MultiPageState, tabs::TabsState};

/// Borrowed data for one displayed tab, including a split's selected member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabItem<'a> {
    pub id: TabId,
    pub title: &'a str,
    pub url: &'a str,
    pub favicon: Option<ImageId>,
    pub active: bool,
    pub audible: bool,
    pub muted: bool,
    pub crashed: bool,
    pub attention: bool,
    pub folder: Option<FolderId>,
    pub essential: bool,
    pub sleeping: bool,
    pub away_from_pin: bool,
    pub split_group: Option<SplitGroupId>,
}

impl<'a> TabItem<'a> {
    fn from_tab(tab: &'a Tab, active: Option<TabId>) -> Self {
        Self {
            id: tab.id,
            title: &tab.title,
            url: &tab.url,
            favicon: tab.favicon,
            active: Some(tab.id) == active,
            audible: tab.flags.has(TabFlag::Audible),
            muted: tab.flags.has(TabFlag::Muted),
            crashed: tab.flags.has(TabFlag::Crashed),
            attention: tab.flags.has(TabFlag::Attention),
            folder: tab.folder,
            essential: tab.flags.has(TabFlag::Favorite),
            sleeping: tab.flags.has(TabFlag::Sleeping),
            away_from_pin: tab.flags.has(TabFlag::AwayFromPin),
            split_group: None,
        }
    }
}

/// The smallest member ID gives each split row a stable identity when selection changes.
#[must_use]
pub fn split_representative(group: &SplitGroup) -> TabId {
    group.tabs().iter().copied().min().unwrap_or(group.active)
}

/// Present a single tab with its own ID and displayed data.
#[must_use]
pub fn present_tab_item(tab: &Tab, active: Option<TabId>) -> TabItem<'_> {
    TabItem::from_tab(tab, active)
}

/// Show the selected split member's data under the representative row ID.
#[must_use]
pub fn present_multi_page_tab<'a>(
    tabs: &'a TabsState,
    pages: &MultiPageState,
    tab: &'a Tab,
) -> TabItem<'a> {
    let active = pages.presented_tab(tabs.active());
    let Some(group) = pages.split_for_tab(tab.id) else {
        return present_tab_item(tab, active);
    };
    let selected = tabs.find(group.active).unwrap_or(tab);
    let mut item = present_tab_item(selected, active);
    item.id = split_representative(group);
    item.active = active.is_some_and(|id| group.tabs().contains(&id));
    item.split_group = Some(group.id);
    item
}

/// Identifies a displayed row and the tab that supplies its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabRow {
    pub id: TabId,
    pub folder: Option<FolderId>,
    pub active: bool,
    pub split_group: Option<SplitGroupId>,
    source: TabId,
}

impl TabRow {
    fn for_tab(
        tabs: &TabsState,
        split: Option<&SplitGroup>,
        tab: &Tab,
        active: Option<TabId>,
    ) -> Self {
        if let Some(group) = split {
            Self::for_split(tabs, group, tab, split_representative(group), active)
        } else {
            Self {
                id: tab.id,
                folder: tab.folder,
                active: Some(tab.id) == active,
                split_group: None,
                source: tab.id,
            }
        }
    }

    fn for_split(
        tabs: &TabsState,
        group: &SplitGroup,
        fallback: &Tab,
        representative: TabId,
        active: Option<TabId>,
    ) -> Self {
        let selected = tabs.find(group.active).unwrap_or(fallback);
        Self {
            id: representative,
            folder: selected.folder,
            active: active.is_some_and(|id| group.tabs().contains(&id)),
            split_group: Some(group.id),
            source: selected.id,
        }
    }

    /// Borrow labels and images from current tab state when a row is drawn.
    #[must_use]
    pub fn item(self, tabs: &TabsState) -> Option<TabItem<'_>> {
        let tab = tabs.find(self.source)?;
        let mut item = TabItem::from_tab(tab, None);
        item.id = self.id;
        item.active = self.active;
        item.split_group = self.split_group;
        Some(item)
    }
}

#[derive(Clone, Copy, Debug)]
enum Section {
    Favorites,
    Pinned,
    Today,
    Folder,
    Horizontal,
}

/// Reusable section buffers and the active split row's locations.
#[derive(Debug, Default)]
pub struct TabSections {
    favorites: Vec<TabRow>,
    pinned: Vec<TabRow>,
    today: Vec<TabRow>,
    folder_tabs: Vec<TabRow>,
    horizontal: Vec<TabRow>,
    folders: FolderRows,
    active_group: Option<SplitGroupId>,
    active_group_rows: [Option<(Section, usize)>; 2],
    active_tab_row: Option<TabId>,
}

impl TabSections {
    /// Rebuild sections on tab, folder, space or orientation changes.
    pub fn rebuild(
        &mut self,
        tabs: &TabsState,
        folders: &FolderState,
        pages: &MultiPageState,
        space: Option<SpaceId>,
        layout: TabLayout,
    ) {
        self.favorites.clear();
        self.pinned.clear();
        self.today.clear();
        self.folder_tabs.clear();
        self.horizontal.clear();

        let active = pages.presented_tab(tabs.active());
        let multi_page = pages.is_active();
        for tab in tabs.tabs() {
            let favorite = tab.flags.has(TabFlag::Favorite);
            if !favorite && space.is_some() && tab.space != space {
                continue;
            }
            if multi_page && pages.is_transient_tab(tab.id) {
                continue;
            }
            let group = if multi_page {
                pages.split_for_tab(tab.id)
            } else {
                None
            };
            let row = if let Some(group) = group {
                let representative = split_representative(group);
                if representative != tab.id {
                    continue;
                }
                TabRow::for_split(tabs, group, tab, representative, active)
            } else {
                TabRow::for_tab(tabs, None, tab, active)
            };

            if layout != TabLayout::Vertical {
                self.horizontal.push(row);
            }
            if favorite {
                self.favorites.push(row);
            } else if tab.folder.is_some_and(|id| folders.find(id).is_some()) {
                self.folder_tabs.push(row);
            } else if tab.flags.has(TabFlag::Pinned) {
                self.pinned.push(row);
            } else {
                self.today.push(row);
            }
        }
        self.folders.update(folders, space, &self.folder_tabs);
        self.cache_active_group(pages, active);
    }

    /// Refresh the active tab. Report a same-group update so the caller can
    /// retain derived values that only depend on which group is active.
    #[expect(
        clippy::indexing_slicing,
        reason = "The index is resolved against the same collection before access or rotation"
    )]
    pub fn update_active(
        &mut self,
        tabs: &TabsState,
        folders: &FolderState,
        pages: &MultiPageState,
        space: Option<SpaceId>,
    ) -> ActiveTabUpdate {
        let active = pages.presented_tab(tabs.active());
        let same_group = active
            .and_then(|id| pages.split_for_tab(id))
            .filter(|group| Some(group.id) == self.active_group)
            .and_then(|group| {
                tabs.find(split_representative(group))
                    .map(|tab| (group, tab))
            });

        let within_split = if let Some((group, tab)) = same_group {
            let row = TabRow::for_tab(tabs, Some(group), tab, active);
            for (section, index) in self.active_group_rows.into_iter().flatten() {
                self.section_mut(section)[index] = row;
            }
            true
        } else {
            let multi_page = pages.is_active();
            for section in [
                Section::Favorites,
                Section::Pinned,
                Section::Today,
                Section::Folder,
                Section::Horizontal,
            ] {
                for row in self.section_mut(section) {
                    if multi_page {
                        if let Some(tab) = tabs.find(row.id) {
                            *row = TabRow::for_tab(tabs, pages.split_for_tab(tab.id), tab, active);
                        }
                    } else {
                        row.active = Some(row.id) == active;
                    }
                }
            }
            self.cache_active_group(pages, active);
            false
        };

        let folders_changed =
            !folders.folders().is_empty() && self.folders.update(folders, space, &self.folder_tabs);
        ActiveTabUpdate {
            within_split,
            folders_changed,
        }
    }

    fn cache_active_group(&mut self, pages: &MultiPageState, active: Option<TabId>) {
        self.active_group = None;
        self.active_group_rows.fill(None);
        self.active_tab_row = active;
        let Some(group) = active.and_then(|id| pages.split_for_tab(id)) else {
            return;
        };
        let representative = split_representative(group);
        self.active_group = Some(group.id);
        self.active_tab_row = Some(representative);
        let mut slots = self.active_group_rows.iter_mut();
        for (section, rows) in [
            (Section::Pinned, &self.pinned),
            (Section::Today, &self.today),
            (Section::Folder, &self.folder_tabs),
            (Section::Horizontal, &self.horizontal),
        ] {
            for (index, row) in rows.iter().enumerate() {
                if row.id == representative {
                    let Some(slot) = slots.next() else { return };
                    *slot = Some((section, index));
                }
            }
        }
    }

    fn section_mut(&mut self, section: Section) -> &mut [TabRow] {
        match section {
            Section::Favorites => &mut self.favorites,
            Section::Pinned => &mut self.pinned,
            Section::Today => &mut self.today,
            Section::Folder => &mut self.folder_tabs,
            Section::Horizontal => &mut self.horizontal,
        }
    }

    /// Favorites are shared across spaces.
    #[must_use]
    pub fn favorites(&self) -> &[TabRow] {
        &self.favorites
    }

    /// Pinned tabs outside folders.
    #[must_use]
    pub fn pinned(&self) -> &[TabRow] {
        &self.pinned
    }

    /// Unpinned tabs outside folders.
    #[must_use]
    pub fn today(&self) -> &[TabRow] {
        &self.today
    }

    /// All visible rows in browser order when tabs are horizontal.
    #[must_use]
    pub fn horizontal(&self) -> &[TabRow] {
        &self.horizontal
    }

    /// Tabs assigned to folders in the active space.
    #[must_use]
    pub fn folder_tabs(&self) -> &[TabRow] {
        &self.folder_tabs
    }

    /// Flattened hierarchy with collapsed branches filtered out.
    #[must_use]
    pub fn folder_rows(&self) -> &[FolderRow] {
        self.folders.rows()
    }

    /// Folder metadata for the workspace represented by these sections.
    pub fn folder_items<'a>(
        &'a self,
        state: &'a FolderState,
    ) -> impl Iterator<Item = FolderItem<'a>> {
        self.folders.items(state)
    }

    /// Active row's stable ID, which may be a different split member.
    #[must_use]
    pub const fn active_tab_row(&self) -> Option<TabId> {
        self.active_tab_row
    }
}

/// Effects of refreshing activity without rebuilding all tab sections.
#[must_use]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActiveTabUpdate {
    pub within_split: bool,
    pub folders_changed: bool,
}
