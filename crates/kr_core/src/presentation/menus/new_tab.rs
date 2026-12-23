//! The New Tab button's menu: tab commands, this Space's open tabs, and the
//! browser's recently closed tabs.

use crate::{
    core::ids::{SpaceId, TabId},
    model::{
        menu::{IconRole, MenuIcon, MenuItem, MenuItemType, MenuTree},
        settings::ShortcutCommand,
        tabs::{TabCommand, TabFlag},
    },
    presentation::clear_tabs::{all_unpinned_tabs, duplicate_tabs, idle_tabs},
    state::{containers::ContainerState, multi_page_state::MultiPageState, tabs::TabsState},
};

/// Rows in the open-tabs level. Searching reaches the rest.
const OPEN_TAB_LIMIT: usize = 50;

// Browser command IDs are positive, so the rows built here count down from -1.
const SEARCH: i32 = -1;
const CLEAN_UP: i32 = -2;
const CLOSE_DUPLICATES: i32 = -3;
const CLOSE_ALL: i32 = -4;
const OPEN_TABS: i32 = -5;
const RECENTLY_CLOSED: i32 = -6;
const SEARCH_MORE: i32 = -7;
const FIRST_TAB: i32 = -100;

/// Browser commands whose shortcuts label the rows.
const SEARCH_SHORTCUT: u32 = 52500;
const CLEAN_UP_SHORTCUT: u32 = 0x4b52_000c;
const CLOSE_ALL_SHORTCUT: u32 = 0x4b52_000d;

/// The browser's submenu that lists recently closed tabs.
const RECENT_TABS_MENU: i32 = 57338;

const OPEN_TABS_LEVEL: usize = 1;
const RECENT_LEVEL: usize = 2;
const LOCAL_LEVELS: usize = 3;

/// Localized row labels.
#[derive(Clone, Debug, Default)]
pub struct NewTabMenuLabels {
    pub search: String,
    pub open_tabs: String,
    pub recently_closed: String,
    pub clean_up: String,
    pub close_duplicates: String,
    pub close_all: String,
}

/// The state the rows describe.
#[derive(Clone, Copy, Debug)]
pub struct NewTabMenuSource<'a> {
    pub tabs: &'a TabsState,
    pub pages: &'a MultiPageState,
    pub containers: &'a ContainerState,
    pub space: Option<SpaceId>,
    pub shortcuts: &'a [ShortcutCommand],
}

/// What a row built here does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewTabMenuAction {
    Run(TabCommand),
    Activate(TabId),
}

/// Builds the menu and the tabs behind its open-tab rows. `browser` is the
/// browser's Library menu, which carries the recently closed tabs, or empty.
#[must_use]
pub fn new_tab_menu(
    source: &NewTabMenuSource<'_>,
    labels: NewTabMenuLabels,
    browser: MenuTree,
) -> (MenuTree, Vec<TabId>) {
    let mut listed = Vec::new();
    let open_tabs = open_tab_rows(source, &labels, &mut listed);
    let (recent, browser_levels) = recently_closed(browser);

    let mut tabs = Vec::new();
    idle_tabs(source.tabs, source.pages, source.space, &mut tabs);
    let can_clean_up = !tabs.is_empty();
    duplicate_tabs(
        source.tabs,
        source.pages,
        source.containers,
        source.space,
        &mut tabs,
    );
    let has_duplicates = !tabs.is_empty();
    all_unpinned_tabs(source.tabs, source.pages, source.space, &mut tabs);
    let can_close = !tabs.is_empty();

    let shortcut = |id| {
        source
            .shortcuts
            .iter()
            .find(|command| command.id == id)
            .map_or_else(String::new, |command| command.binding.clone())
    };
    let root = vec![
        MenuItem {
            accelerator: shortcut(SEARCH_SHORTCUT),
            ..row(SEARCH, labels.search, "search", true)
        },
        separator(),
        submenu(
            OPEN_TABS,
            labels.open_tabs,
            "tab_desktop_multiple",
            OPEN_TABS_LEVEL,
            !open_tabs.is_empty(),
        ),
        submenu(
            RECENTLY_CLOSED,
            labels.recently_closed,
            "history",
            RECENT_LEVEL,
            !recent.is_empty(),
        ),
        separator(),
        MenuItem {
            accelerator: shortcut(CLEAN_UP_SHORTCUT),
            ..row(CLEAN_UP, labels.clean_up, "wand", can_clean_up)
        },
        row(
            CLOSE_DUPLICATES,
            labels.close_duplicates,
            "copy",
            has_duplicates,
        ),
        MenuItem {
            accelerator: shortcut(CLOSE_ALL_SHORTCUT),
            ..row(CLOSE_ALL, labels.close_all, "close", can_close)
        },
    ];
    let mut menus = vec![root, open_tabs, recent];
    menus.extend(browser_levels);
    let tree = MenuTree {
        menus,
        ..MenuTree::default()
    };
    (tree, listed)
}

/// Resolves a row built by [`new_tab_menu`]. Browser rows return `None`.
#[must_use]
pub fn new_tab_menu_action(command_id: i32, tabs: &[TabId]) -> Option<NewTabMenuAction> {
    let command = match command_id {
        SEARCH | SEARCH_MORE => TabCommand::Search,
        CLEAN_UP => TabCommand::CleanUp,
        CLOSE_DUPLICATES => TabCommand::CloseDuplicates,
        CLOSE_ALL => TabCommand::CloseAll,
        _ => {
            let index = usize::try_from(FIRST_TAB.checked_sub(command_id)?).ok()?;
            return tabs.get(index).copied().map(NewTabMenuAction::Activate);
        }
    };
    Some(NewTabMenuAction::Run(command))
}

/// Lists Essentials and the Space's tabs in sidebar order.
fn open_tab_rows(
    source: &NewTabMenuSource<'_>,
    labels: &NewTabMenuLabels,
    listed: &mut Vec<TabId>,
) -> Vec<MenuItem> {
    let mut tabs = source.tabs.tabs().iter().filter(|tab| {
        (tab.flags.has(TabFlag::Favorite) || source.space.is_none() || tab.space == source.space)
            && !source.pages.is_transient_tab(tab.id)
    });
    let mut rows = Vec::new();
    let mut command_id = FIRST_TAB;
    for tab in tabs.by_ref().take(OPEN_TAB_LIMIT) {
        let title = if tab.title.is_empty() {
            tab.url.as_str()
        } else {
            &*tab.title
        };
        rows.push(MenuItem {
            icon: tab.favicon,
            ..row(command_id, title.to_owned(), "tab", true)
        });
        listed.push(tab.id);
        command_id -= 1;
    }
    if tabs.next().is_some() {
        rows.push(separator());
        rows.push(row(SEARCH_MORE, labels.search.clone(), "search", true));
    }
    rows
}

/// Takes the closed tabs out of the browser's Library menu. Its levels follow
/// ours, so their submenu indices move by [`LOCAL_LEVELS`].
fn recently_closed(mut browser: MenuTree) -> (Vec<MenuItem>, Vec<Vec<MenuItem>>) {
    let level = browser
        .menus
        .iter()
        .flatten()
        .find(|item| {
            item.metadata
                .as_ref()
                .is_some_and(|source| source.source_command_id == RECENT_TABS_MENU)
        })
        .and_then(|item| item.submenu);
    for item in browser.menus.iter_mut().flatten() {
        if let Some(level) = &mut item.submenu {
            *level += LOCAL_LEVELS;
        }
    }
    let rows = level
        .and_then(|level| browser.menus.get(level))
        .and_then(|level| closed_section(level))
        .unwrap_or_default();
    if rows.is_empty() {
        return (rows, Vec::new());
    }
    (rows, browser.menus)
}

/// The rows below the first title. With nothing closed, the browser replaces
/// that title with a lone disabled row and the first title names something else.
fn closed_section(level: &[MenuItem]) -> Option<Vec<MenuItem>> {
    let mut sections = level.split(|item| item.kind == MenuItemType::Separator);
    let mut previous: &[MenuItem] = &[];
    let section = sections.find(|section| {
        let titled = section
            .first()
            .is_some_and(|item| item.kind == MenuItemType::Title);
        if !titled {
            previous = section;
        }
        titled
    })?;
    let nothing_closed = matches!(previous, [only] if !only.enabled);
    (!nothing_closed).then(|| section.iter().skip(1).cloned().collect())
}

fn row(command_id: i32, label: String, icon: &'static str, enabled: bool) -> MenuItem {
    MenuItem {
        command_id,
        label,
        enabled,
        role_icon: Some(MenuIcon {
            role: IconRole(icon),
            mirror: false,
        }),
        ..MenuItem::default()
    }
}

fn submenu(
    command_id: i32,
    label: String,
    icon: &'static str,
    level: usize,
    enabled: bool,
) -> MenuItem {
    MenuItem {
        kind: MenuItemType::Submenu,
        submenu: enabled.then_some(level),
        ..row(command_id, label, icon, enabled)
    }
}

fn separator() -> MenuItem {
    MenuItem {
        kind: MenuItemType::Separator,
        ..MenuItem::default()
    }
}
