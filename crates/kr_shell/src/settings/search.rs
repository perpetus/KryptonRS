//! ASCII-insensitive Settings search matching KryptonUI's `AutoSuggestBox`
//! flow (`settings_window.cpp:141-151, 560-610`).

use kr_core::{
    model::settings::SettingsSection,
    presentation::settings::pages::{SettingsPages, settings_text_matches},
};

/// One resolved search hit linking a Settings row back to its owning section.
#[derive(Clone, Debug)]
pub(crate) struct SettingsSearchHit {
    pub section: SettingsSection,
    pub title: String,
    pub section_title: String,
}

/// Filters all visible `SettingsPages::rows()` using `settings_text_matches`
/// (case-insensitive ASCII substring match on resolved label, description, and
/// section heading).
pub(crate) fn search_settings(pages: &SettingsPages, query: &str) -> Vec<SettingsSearchHit> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for entry in pages.rows() {
        let title = kr_i18n::text(entry.label.fluent_id()).to_string();
        let description = kr_i18n::text(entry.description.fluent_id()).to_string();
        let section_item = pages
            .sections()
            .iter()
            .find(|item| item.section == entry.section);
        let section_title =
            section_item.map_or_default(|item| kr_i18n::text(item.label.fluent_id()).to_string());
        if settings_text_matches(&title, trimmed)
            || settings_text_matches(&description, trimmed)
            || settings_text_matches(&section_title, trimmed)
        {
            hits.push(SettingsSearchHit {
                section: entry.section,
                title,
                section_title,
            });
        }
    }
    hits
}
