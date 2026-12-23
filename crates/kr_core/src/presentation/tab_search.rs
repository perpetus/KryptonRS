//! Which open tabs match a search, and how their rows read.

use std::{cmp::Reverse, collections::VecDeque, ops::Range};

use crate::{
    core::{flags::Flags, ids::TabId},
    model::{
        address::display_url_authority,
        suggestions::{Suggestion, SuggestionClassification, SuggestionKind, SuggestionTextStyle},
        tabs::Tab,
    },
    state::{multi_page_state::MultiPageState, tabs::TabsState},
};

/// Rows kept for one search.
const RESULT_LIMIT: usize = 100;

/// Lists the tabs whose title or address contains every word of `query`. Tabs
/// matched by title come first, then the most recently used. The shown tab is
/// last, because selecting it changes nothing.
#[must_use]
pub fn matching_tabs(
    tabs: &TabsState,
    pages: &MultiPageState,
    recent: &VecDeque<TabId>,
    query: &str,
) -> Vec<Suggestion> {
    let query = query.to_lowercase();
    let words = query.split_whitespace().collect::<Vec<_>>();
    let shown = pages.presented_tab(tabs.active());

    let mut found = tabs
        .tabs()
        .iter()
        .filter(|tab| !pages.is_transient_tab(tab.id))
        .filter_map(|tab| {
            let title = tab.title.to_lowercase();
            let in_title = words.iter().all(|word| title.contains(word));
            if !in_title {
                let address = address(tab).to_lowercase();
                if !words
                    .iter()
                    .all(|word| title.contains(word) || address.contains(word))
                {
                    return None;
                }
            }
            let age = recent
                .iter()
                .position(|&id| id == tab.id)
                .unwrap_or(usize::MAX);
            Some(((Some(tab.id) == shown, Reverse(in_title), age), tab))
        })
        .collect::<Vec<_>>();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(RESULT_LIMIT)
        .map(|(_, tab)| row(tab, &words))
        .collect()
}

fn row(tab: &Tab, words: &[&str]) -> Suggestion {
    let site = display_url_authority(&tab.url);
    let (contents, description) = if tab.title.is_empty() {
        (tab.url.clone(), String::new())
    } else {
        (tab.title.to_string(), site.to_owned())
    };
    Suggestion {
        kind: SuggestionKind::OpenTab,
        icon: tab.favicon,
        tab: Some(tab.id),
        contents_class: match_classes(&contents, words),
        description_class: match_classes(&description, words),
        contents,
        description,
        ..Suggestion::default()
    }
}

/// The address without its scheme, which every web page shares.
fn address(tab: &Tab) -> &str {
    tab.url
        .split_once("://")
        .map_or(tab.url.as_str(), |(_, rest)| rest)
}

/// Marks each word found in `text`, in the UTF-16 offsets the rows use.
fn match_classes(text: &str, words: &[&str]) -> Vec<SuggestionClassification> {
    // Lowercasing can change a character's length, so keep each folded byte's
    // source character.
    let mut folded = String::with_capacity(text.len());
    let mut sources = Vec::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        folded.extend(character.to_lowercase());
        sources.resize(folded.len(), index);
    }
    let mut matched = vec![false; text.chars().count()];
    for range in words
        .iter()
        .flat_map(|word| folded.match_indices(word))
        .filter_map(|(start, word)| source_range(&sources, start, word.len()))
    {
        if let Some(characters) = matched.get_mut(range) {
            characters.fill(true);
        }
    }
    if !matched.contains(&true) {
        return Vec::new();
    }

    let mut classes = Vec::new();
    let mut offset = 0_u32;
    let mut previous = None;
    for (character, &is_match) in text.chars().zip(&matched) {
        if previous != Some(is_match) {
            let mut style = Flags::EMPTY;
            style.set(SuggestionTextStyle::Match, is_match);
            classes.push(SuggestionClassification { offset, style });
            previous = Some(is_match);
        }
        offset += if character.len_utf16() == 2 { 2 } else { 1 };
    }
    classes
}

fn source_range(sources: &[usize], start: usize, length: usize) -> Option<Range<usize>> {
    let first = *sources.get(start)?;
    let last = *sources.get((start + length).checked_sub(1)?)?;
    Some(first..last + 1)
}
