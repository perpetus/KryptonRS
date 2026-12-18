//! Settings Links page: Quick window and Glance behaviour toggles
//! (`entries.rs:482-505`, `settings_appearance.cpp`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, px};
use kr_core::{
    model::settings::LayoutEdit,
    presentation::settings::{
        layout::{LayoutOption, layout_option_value},
        pages::SettingsPanel,
    },
};
use kr_ui::{SettingsCard, SettingsSectionView};

use super::{appearance_options::toggle_row, general::LayoutEditHandler, style::SettingsStyle};

/// Renders the Links Settings page (Quick window + Glance toggles).
pub(crate) fn render_links(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    on_layout_edit: &LayoutEditHandler,
) -> Vec<AnyElement> {
    let layout = panel.layout;
    let editable = panel.state.layout_editable;

    let quick_shortcut =
        layout_option_value(layout, LayoutOption::QuickWindowGlobalShortcut).unwrap_or(true);
    let quick_external =
        layout_option_value(layout, LayoutOption::QuickWindowForExternalLinks).unwrap_or(true);
    let glance_shift = layout_option_value(layout, LayoutOption::GlanceShiftClick).unwrap_or(true);
    let glance_cross = layout_option_value(layout, LayoutOption::GlanceCrossSite).unwrap_or(true);

    let on_qs = Rc::clone(on_layout_edit);
    let on_qe = Rc::clone(on_layout_edit);
    let quick_rows = vec![
        toggle_row(
            "settings-quick-window-shortcut",
            "settings-quick-window-global-shortcut",
            None,
            quick_shortcut,
            editable,
            px(0.0),
            style,
            move |on, window, cx| on_qs(LayoutEdit::QuickWindowGlobalShortcut(on), window, cx),
        ),
        toggle_row(
            "settings-quick-window-external",
            "settings-quick-window",
            None,
            quick_external,
            editable,
            px(0.0),
            style,
            move |on, window, cx| on_qe(LayoutEdit::QuickWindowForExternalLinks(on), window, cx),
        ),
    ];

    let on_gs = Rc::clone(on_layout_edit);
    let on_gc = Rc::clone(on_layout_edit);
    let glance_rows = vec![
        toggle_row(
            "settings-glance-shift-click",
            "settings-glance-shift-click",
            None,
            glance_shift,
            editable,
            px(0.0),
            style,
            move |on, window, cx| on_gs(LayoutEdit::GlanceShiftClick(on), window, cx),
        ),
        toggle_row(
            "settings-glance-cross-site",
            "settings-glance-cross-site",
            Some("settings-glance-cross-site-detail"),
            glance_cross,
            editable,
            px(0.0),
            style,
            move |on, window, cx| on_gc(LayoutEdit::GlanceCrossSite(on), window, cx),
        ),
    ];

    vec![
        SettingsSectionView::new(kr_i18n::t!("settings-quick-window-group"), style.foreground)
            .child(SettingsCard::new(style.surface, style.border).rows(quick_rows))
            .into_any_element(),
        SettingsSectionView::new(kr_i18n::t!("settings-glance-group"), style.foreground)
            .child(SettingsCard::new(style.surface, style.border).rows(glance_rows))
            .into_any_element(),
    ]
}
