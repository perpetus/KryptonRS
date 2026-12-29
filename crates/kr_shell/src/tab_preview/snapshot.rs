//! What the hover card says about one tab, copied out of the session so the
//! card can still show it on the way to the next one.

use std::sync::Arc;

use gpui::{RenderImage, Rgba, SharedString};
use kr_core::{
    core::ids::TabId,
    model::ui_text::tab_preview::TabPreviewText,
    presentation::tab_preview::{
        PreviewMemoryAmount, PreviewMemoryLine, PreviewStatus, present_tab_preview,
    },
};

use crate::{ShellSession, chrome::backdrop::core_color_to_rgba};

pub(super) struct PreviewSnapshot {
    pub(super) tab: TabId,
    pub(super) title: SharedString,
    pub(super) domain: SharedString,
    /// The name and color of the container the tab is open in.
    pub(super) container: Option<(SharedString, Rgba)>,
    pub(super) favicon: Option<Arc<RenderImage>>,
    pub(super) thumbnail: Option<Arc<RenderImage>>,
    pub(super) show_image: bool,
    pub(super) memory: SharedString,
    pub(super) status: SharedString,
}

impl PreviewSnapshot {
    /// Reads the preview that the session has open, if any.
    pub(super) fn read(session: &ShellSession) -> Option<Self> {
        let store = session.store();
        let preview = present_tab_preview(
            store.tab_preview(),
            store.tabs(),
            store.settings().appearance().flags,
        )?;
        let memory = match preview.memory_line {
            PreviewMemoryLine::Hidden => String::new(),
            PreviewMemoryLine::Provided(text) => text.to_owned(),
            PreviewMemoryLine::Localized => {
                format_memory(preview.memory_label, preview.memory_amount)
            }
        };
        let status = match preview.status {
            PreviewStatus::Provided(text) => text.to_owned(),
            PreviewStatus::Localized(parts) => format_status(parts),
        };
        let container = store
            .containers()
            .tab_container(preview.tab)
            .filter(|container| !container.name.is_empty())
            .map(|container| {
                (
                    SharedString::from(container.name.clone()),
                    core_color_to_rgba(container.color),
                )
            });
        Some(Self {
            tab: preview.tab,
            title: SharedString::from(preview.title.to_owned()),
            domain: SharedString::from(preview.domain.to_owned()),
            container,
            favicon: preview.favicon.and_then(|id| session.resolve_image(id)),
            thumbnail: preview.thumbnail.and_then(|id| session.resolve_image(id)),
            show_image: preview.show_image,
            memory: SharedString::from(memory),
            status: SharedString::from(status),
        })
    }

    pub(super) fn has_footer(&self) -> bool {
        !self.memory.is_empty() || !self.status.is_empty()
    }
}

fn format_memory(label: TabPreviewText, amount: PreviewMemoryAmount) -> String {
    let label = text_for(label);
    let value = match amount {
        PreviewMemoryAmount::Unavailable => {
            return kr_i18n::t!("tab-preview-memory-unavailable").to_string();
        }
        PreviewMemoryAmount::Bytes(bytes) => {
            let unit = kr_i18n::t!("tab-preview-memory-bytes");
            let formatted = bytes.to_string();
            kr_i18n::t!("tab-preview-memory-value", amount = formatted, unit = &unit).to_string()
        }
        PreviewMemoryAmount::Scaled { amount, unit } => {
            let formatted = format!("{amount:.1}");
            let unit = text_for(unit);
            kr_i18n::t!("tab-preview-memory-value", amount = formatted, unit = &unit).to_string()
        }
    };
    kr_i18n::t!(
        "tab-preview-memory-with-label",
        label = label,
        value = value
    )
    .to_string()
}

fn format_status(parts: [Option<TabPreviewText>; 7]) -> String {
    let sep = kr_i18n::t!("tab-preview-status-separator");
    let mut out = String::new();
    for part in parts.into_iter().flatten() {
        if !out.is_empty() {
            out.push_str(&sep);
        }
        out.push_str(&text_for(part));
    }
    out
}

fn text_for(key: TabPreviewText) -> String {
    match key {
        TabPreviewText::MemoryUsage => kr_i18n::t!("tab-preview-memory-usage"),
        TabPreviewText::MemoryEstimated => kr_i18n::t!("tab-preview-memory-estimated"),
        TabPreviewText::MemoryUnavailable => kr_i18n::t!("tab-preview-memory-unavailable"),
        TabPreviewText::MemoryValue => kr_i18n::t!("tab-preview-memory-value"),
        TabPreviewText::MemoryWithLabel => kr_i18n::t!("tab-preview-memory-with-label"),
        TabPreviewText::StatusSeparator => kr_i18n::t!("tab-preview-status-separator"),
        TabPreviewText::PreviewUnavailable => kr_i18n::t!("tab-preview-preview-unavailable"),
        TabPreviewText::PagePreview => kr_i18n::t!("tab-preview-page-preview"),
        TabPreviewText::Bytes => kr_i18n::t!("tab-preview-memory-bytes"),
        TabPreviewText::Kilobytes => kr_i18n::t!("tab-preview-memory-kilobytes"),
        TabPreviewText::Megabytes => kr_i18n::t!("tab-preview-memory-megabytes"),
        TabPreviewText::Gigabytes => kr_i18n::t!("tab-preview-memory-gigabytes"),
        TabPreviewText::Terabytes => kr_i18n::t!("tab-preview-memory-terabytes"),
        TabPreviewText::Petabytes => kr_i18n::t!("tab-preview-memory-petabytes"),
        TabPreviewText::Exabytes => kr_i18n::t!("tab-preview-memory-exabytes"),
        TabPreviewText::PreviewSample => kr_i18n::t!("tab-preview-preview-sample"),
        TabPreviewText::Sleeping => kr_i18n::t!("tab-preview-tab-sleeping"),
        TabPreviewText::TabCrashed => kr_i18n::t!("tab-preview-tab-crashed"),
        TabPreviewText::TabLoading => kr_i18n::t!("tab-preview-tab-loading"),
        TabPreviewText::PlayingAudio => kr_i18n::t!("tab-preview-playing-audio"),
        TabPreviewText::AudioMuted => kr_i18n::t!("tab-preview-audio-muted"),
        TabPreviewText::Recording => kr_i18n::t!("tab-preview-tab-recording"),
        TabPreviewText::Capturing => kr_i18n::t!("tab-preview-tab-capturing"),
        TabPreviewText::TabIconEditor => kr_i18n::t!("tab-preview-tab-icon-editor"),
    }
    .to_string()
}
