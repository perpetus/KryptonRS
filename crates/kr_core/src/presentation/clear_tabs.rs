//! Decide which tabs the sidebar's Clear action closes.

use crate::core::ids::{SpaceId, TabId};
use crate::model::tabs::{Tab, TabFlag};
use crate::state::{multi_page_state::MultiPageState, tabs::TabsState};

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
    out.clear();
    let selected = tabs.active();
    let presented = pages.presented_tab(selected);
    out.extend(
        unpinned_tabs(tabs, pages, space)
            .filter(|tab| !in_use(tab, tabs, pages, presented))
            .map(|tab| tab.id),
    );
    if !out.is_empty() {
        return;
    }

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
