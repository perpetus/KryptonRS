//! Decide which tabs the sidebar's Clear action and the tab commands close.

use std::collections::HashSet;

use crate::core::ids::{SpaceId, TabId};
use crate::model::{
    containers::ContainerKey,
    tabs::{Tab, TabFlag},
};
use crate::state::{containers::ContainerState, multi_page_state::MultiPageState, tabs::TabsState};

/// Show the Clear button's arrow if the active space has unpinned tabs and
/// none is active, playing sound, recording or sharing.
#[must_use]
pub fn unpinned_tabs_idle(
    tabs: &TabsState,
    pages: &MultiPageState,
    space: Option<SpaceId>,
) -> bool {
    let active = pages.presented_tab(tabs.active());
    let mut any = false;
    for tab in unpinned_tabs(tabs, pages, space) {
        if in_use(tab, tabs, pages, active) {
            return false;
        }
        any = true;
    }
    any
}

/// Write the idle unpinned tabs in browser order. If all are in use, close
/// them all and leave the selected tab until last so there is one successor.
pub fn tabs_to_clear(
    tabs: &TabsState,
    pages: &MultiPageState,
    space: Option<SpaceId>,
    out: &mut Vec<TabId>,
) {
    idle_tabs(tabs, pages, space, out);
    if out.is_empty() {
        all_unpinned_tabs(tabs, pages, space, out);
    }
}

/// Write the unpinned tabs that are neither shown nor busy, in browser order.
pub fn idle_tabs(
    tabs: &TabsState,
    pages: &MultiPageState,
    space: Option<SpaceId>,
    out: &mut Vec<TabId>,
) {
    out.clear();
    let presented = pages.presented_tab(tabs.active());
    out.extend(
        unpinned_tabs(tabs, pages, space)
            .filter(|tab| !in_use(tab, tabs, pages, presented))
            .map(|tab| tab.id),
    );
}

/// Write the unpinned tabs that repeat a page already open in the Space and
/// the same container. The kept copy is a pinned tab, else the shown or busy
/// one, else the first.
pub fn duplicate_tabs(
    tabs: &TabsState,
    pages: &MultiPageState,
    containers: &ContainerState,
    space: Option<SpaceId>,
    out: &mut Vec<TabId>,
) {
    out.clear();
    let presented = pages.presented_tab(tabs.active());
    let mut open = HashSet::new();
    for tab in tabs.tabs() {
        if (space.is_none() || tab.space == space)
            && !pages.is_transient_tab(tab.id)
            && (tab.flags.has(TabFlag::Favorite)
                || tab.flags.has(TabFlag::Pinned)
                || in_use(tab, tabs, pages, presented))
        {
            open.insert(page_key(tab, containers));
        }
    }
    out.extend(
        unpinned_tabs(tabs, pages, space)
            .filter(|tab| !tab.url.is_empty() && !in_use(tab, tabs, pages, presented))
            .filter(|tab| !open.insert(page_key(tab, containers)))
            .map(|tab| tab.id),
    );
}

/// Write every unpinned tab in browser order, the selected one last so there
/// is one successor.
pub fn all_unpinned_tabs(
    tabs: &TabsState,
    pages: &MultiPageState,
    space: Option<SpaceId>,
    out: &mut Vec<TabId>,
) {
    out.clear();
    let selected = tabs.active();
    let mut close_selected = None;
    for tab in unpinned_tabs(tabs, pages, space) {
        if Some(tab.id) == selected {
            close_selected = Some(tab.id);
        } else {
            out.push(tab.id);
        }
    }
    out.extend(close_selected);
}

fn page_key<'a>(
    tab: &'a Tab,
    containers: &'a ContainerState,
) -> (Option<&'a ContainerKey>, &'a str) {
    (containers.tab_binding(tab.id), tab.url.as_str())
}

fn unpinned_tabs<'a>(
    tabs: &'a TabsState,
    pages: &'a MultiPageState,
    space: Option<SpaceId>,
) -> impl Iterator<Item = &'a Tab> {
    tabs.tabs().iter().filter(move |tab| {
        !tab.flags.has(TabFlag::Favorite)
            && !tab.flags.has(TabFlag::Pinned)
            && (space.is_none() || tab.space == space)
            && !pages.is_transient_tab(tab.id)
    })
}

fn in_use(tab: &Tab, tabs: &TabsState, pages: &MultiPageState, active: Option<TabId>) -> bool {
    let busy = |tab: &Tab| {
        tab.flags.has(TabFlag::Audible)
            || tab.flags.has(TabFlag::Recording)
            || tab.flags.has(TabFlag::Capturing)
    };
    Some(tab.id) == active
        || busy(tab)
        || pages.split_for_tab(tab.id).is_some_and(|group| {
            group
                .tabs()
                .iter()
                .any(|&id| Some(id) == active || tabs.find(id).is_some_and(busy))
        })
}
