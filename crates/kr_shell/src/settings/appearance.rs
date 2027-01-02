//! Settings Appearance page in exact KryptonUI order:
//! Theme → Icons → Corners → Interface/Font → Layout → Sidebar → Address bar →
//! Tabs → Window (Frameless + pinned bars + margins) → Tab previews
//! (`settings_appearance.cpp:105-260, 560-690`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, SharedString, Window, div, px};
use kr_core::{
    layout::shell_layout::frameless,
    model::{
        appearance::{
            AppearanceEdit, AppearanceFlag, ColorScheme, MenuDensity, MenuMaterialKind,
            SearchBarBehavior, WindowMaterialKind, menu_density_of, selected_search_bar_behavior,
        },
        appearance_controls::{MAXIMUM_CHROME_OPACITY, MINIMUM_CHROME_OPACITY},
        browser_settings::{BrowserSetting, SettingsControl},
        glass::wants_live_glass,
        layout::{LayoutFlag, PageMargins, TabLayout, tab_layout_of},
        settings::LayoutEdit,
    },
    presentation::settings::{
        appearance::{SETTINGS_COLOR_SCHEMES, SETTINGS_MENU_MATERIALS},
        layout::{LayoutOption, layout_option_available, layout_option_value},
        pages::SettingsPanel,
    },
};
use kr_ui::{
    ComboBox, ComboBoxItem, NumberBox, SettingsCard, SettingsRow, SettingsSectionView, Slider,
    tokens::settings::APPEARANCE_CONTROLS,
};

use super::{
    appearance_options::{
        AppearanceCallbacks, flag_on, render_corners_section, render_icons_section,
        render_interface_section, render_layout_section, toggle_row,
    },
    glass_row::glass_row,
    interface_switch::interface_switch_rows,
    look_cards::look_row,
    style::SettingsStyle,
};

const FRAMELESS_CHILD_INDENT: f32 = 24.0;
const SIDEBAR_MAX_WIDTH: f32 = 420.0;

/// Renders the Appearance Settings page.
pub(crate) fn render_appearance(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
    plugin_looks: Vec<AnyElement>,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let prefs = panel.appearance;
    let layout = panel.layout;
    let appearance_editable = panel.state.appearance_editable;
    let layout_editable = panel.state.layout_editable;
    let advanced = prefs.customization.available;

    // 1. Theme
    if appearance_editable {
        let mut rows: Vec<AnyElement> = Vec::new();

        // Look
        if panel.state.look_editable {
            rows.push(look_row(panel.state, style, cb));
            rows.extend(plugin_looks);
        }

        // Color scheme
        let scheme_idx = SETTINGS_COLOR_SCHEMES
            .iter()
            .position(|(scheme, _)| *scheme == prefs.scheme)
            .unwrap_or(0);
        let scheme_items = SETTINGS_COLOR_SCHEMES
            .iter()
            .map(|(_, text)| ComboBoxItem::option(kr_i18n::text(text.fluent_id())))
            .collect();
        let dd_id = SharedString::new_static("settings-color-scheme");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_key = dd_id.clone();
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-color-scheme"),
                style.foreground,
                style.secondary,
            )
            .control(
                ComboBox::new(dd_id, kr_i18n::t!("settings-color-scheme"), scheme_items)
                    .selected(Some(scheme_idx))
                    .open(open)
                    .surface_color(style.surface)
                    .border_color(style.border)
                    .text_color(style.foreground)
                    .secondary_color(style.secondary)
                    .on_toggle_open(move |next, window, cx| {
                        on_toggle(next.then(|| dd_key.clone()), window, cx);
                    })
                    .on_select(move |idx, window, cx| {
                        let scheme = SETTINGS_COLOR_SCHEMES
                            .get(idx)
                            .map_or(ColorScheme::System, |(s, _)| *s);
                        on_edit(AppearanceEdit::ColorScheme(scheme), window, cx);
                    }),
            )
            .into_any_element(),
        );

        // Menu material
        let mat_idx = SETTINGS_MENU_MATERIALS
            .iter()
            .position(|(mat, _)| *mat == prefs.menu_material)
            .unwrap_or(0);
        let mat_items = SETTINGS_MENU_MATERIALS
            .iter()
            .map(|(_, text)| ComboBoxItem::option(kr_i18n::text(text.fluent_id())))
            .collect();
        let dd_id = SharedString::new_static("settings-menu-material");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_key = dd_id.clone();
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-menu-material"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::t!("settings-menu-help"))
            .control(
                ComboBox::new(dd_id, kr_i18n::t!("settings-menu-material"), mat_items)
                    .selected(Some(mat_idx))
                    .open(open)
                    .surface_color(style.surface)
                    .border_color(style.border)
                    .text_color(style.foreground)
                    .secondary_color(style.secondary)
                    .on_toggle_open(move |next, window, cx| {
                        on_toggle(next.then(|| dd_key.clone()), window, cx);
                    })
                    .on_select(move |idx, window, cx| {
                        let mat = SETTINGS_MENU_MATERIALS
                            .get(idx)
                            .map_or(MenuMaterialKind::Default, |(m, _)| *m);
                        on_edit(AppearanceEdit::MenuMaterial(mat), window, cx);
                    }),
            )
            .into_any_element(),
        );

        // Liquid glass, which changes how the material above is drawn
        rows.extend(glass_row(prefs.glass_mode, style, cb));

        // Menu density
        let density_idx = match menu_density_of(prefs.flags) {
            MenuDensity::Minimal => 0,
            MenuDensity::Compact => 1,
            MenuDensity::Normal => 2,
        };
        let dd_id = SharedString::new_static("settings-menu-density");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_key = dd_id.clone();
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-menu-density"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::t!("settings-menu-density-detail"))
            .control(
                ComboBox::new(
                    dd_id,
                    kr_i18n::t!("settings-menu-density"),
                    vec![
                        ComboBoxItem::option(kr_i18n::t!("settings-menu-density-minimal")),
                        ComboBoxItem::option(kr_i18n::t!("settings-menu-density-compact")),
                        ComboBoxItem::option(kr_i18n::t!("settings-menu-density-normal")),
                    ],
                )
                .selected(Some(density_idx))
                .open(open)
                .surface_color(style.surface)
                .border_color(style.border)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .on_toggle_open(move |next, window, cx| {
                    on_toggle(next.then(|| dd_key.clone()), window, cx);
                })
                .on_select(move |idx, window, cx| {
                    let density = match idx {
                        0 => MenuDensity::Minimal,
                        2 => MenuDensity::Normal,
                        _ => MenuDensity::Compact,
                    };
                    on_edit(AppearanceEdit::MenuDensity(density), window, cx);
                }),
            )
            .into_any_element(),
        );

        // Show shadows
        let on_shadows = Rc::clone(&cb.on_appearance_edit);
        rows.push(toggle_row(
            "settings-show-shadows",
            "settings-show-shadows",
            Some("settings-show-shadows-help"),
            !flag_on(prefs.flags, AppearanceFlag::HideShadows),
            true,
            px(0.0),
            style,
            move |next, window, cx| {
                on_shadows(AppearanceEdit::ShowShadows(next), window, cx);
            },
        ));

        // Use Windows accent colour
        let on_accent = Rc::clone(&cb.on_appearance_edit);
        rows.push(toggle_row(
            "settings-windows-accent",
            "settings-windows-accent",
            Some("settings-windows-accent-description"),
            flag_on(prefs.flags, AppearanceFlag::WindowsAccent),
            true,
            px(0.0),
            style,
            move |next, window, cx| {
                on_accent(AppearanceEdit::WindowsAccent(next), window, cx);
            },
        ));

        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-theme"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(rows))
                .into_any_element(),
        );

        // 2. Icons
        if panel.state.icon_pack_editable {
            sections.push(render_icons_section(
                prefs.icon_pack,
                !flag_on(prefs.flags, AppearanceFlag::MonochromeIcons),
                panel.state.icon_pack_editable,
                style,
                cb,
            ));
        }

        // 3. Corners
        if advanced {
            sections.push(render_corners_section(
                prefs.customization.corners,
                style,
                cb,
            ));
        }

        // 4. Interface & Font
        let switch_rows = interface_switch_rows(panel, style, cb, cx);
        if panel.interface_font.is_some() || advanced || !switch_rows.is_empty() {
            sections.push(render_interface_section(
                panel.interface_font,
                prefs.customization.font_size,
                prefs.customization.rows,
                prefs.customization.reduce_motion,
                prefs.customization.animation_speed,
                advanced,
                switch_rows,
                style,
                cb,
                cx,
            ));
        }
    }

    // 5. Layout
    if layout_editable {
        sections.push(render_layout_section(
            layout,
            panel.selected_layout,
            style,
            cb,
        ));

        // 6. Sidebar
        let mut sidebar_rows: Vec<AnyElement> = Vec::new();
        if layout_option_available(layout, LayoutOption::SidebarRight) {
            let on = layout_option_value(layout, LayoutOption::SidebarRight).unwrap_or(false);
            let on_edit = Rc::clone(&cb.on_layout_edit);
            sidebar_rows.push(toggle_row(
                "settings-sidebar-right",
                "settings-sidebar-right",
                None,
                on,
                true,
                px(0.0),
                style,
                move |next, window, cx| on_edit(LayoutEdit::SidebarRight(next), window, cx),
            ));
        }
        if tab_layout_of(layout.flags) == TabLayout::Vertical {
            let on_width = Rc::clone(&cb.on_sidebar_width);
            let min_w = panel.minimum_sidebar_width;
            sidebar_rows.push(
                SettingsRow::new(
                    kr_i18n::t!("settings-sidebar-width"),
                    style.foreground,
                    style.secondary,
                )
                .control(
                    NumberBox::new(
                        "settings-sidebar-width",
                        kr_i18n::t!("settings-sidebar-width"),
                        cb.sidebar_width_input.clone(),
                        layout.sidebar_width.unwrap_or(240.0),
                    )
                    .range(min_w, SIDEBAR_MAX_WIDTH)
                    .step(8.0)
                    .surface_color(style.surface)
                    .border_color(style.border)
                    .text_color(style.foreground)
                    .secondary_color(style.secondary)
                    .on_change(move |value, window, cx| {
                        on_width(value, window, cx);
                    }),
                )
                .into_any_element(),
            );
        }
        if layout_option_available(layout, LayoutOption::NarrowSidebarRail) {
            let on = layout_option_value(layout, LayoutOption::NarrowSidebarRail).unwrap_or(false);
            let on_edit = Rc::clone(&cb.on_layout_edit);
            sidebar_rows.push(toggle_row(
                "settings-narrow-rail",
                "settings-narrow-rail",
                Some("settings-narrow-rail-detail"),
                on,
                true,
                px(0.0),
                style,
                move |next, window, cx| on_edit(LayoutEdit::NarrowSidebarRail(next), window, cx),
            ));
        }
        if !sidebar_rows.is_empty() {
            sections.push(
                SettingsSectionView::new(kr_i18n::t!("settings-sidebar-group"), style.foreground)
                    .child(SettingsCard::new(style.surface, style.border).rows(sidebar_rows))
                    .into_any_element(),
            );
        }
    }

    // 7. Address bar
    let mut address_rows: Vec<AnyElement> = Vec::new();
    if layout_editable {
        if layout_option_available(layout, LayoutOption::CenteredAddress) {
            let on = layout_option_value(layout, LayoutOption::CenteredAddress).unwrap_or(false);
            let on_edit = Rc::clone(&cb.on_layout_edit);
            address_rows.push(toggle_row(
                "settings-centered-address",
                "settings-centered-address",
                None,
                on,
                true,
                px(0.0),
                style,
                move |next, window, cx| on_edit(LayoutEdit::CenteredAddress(next), window, cx),
            ));
        }
        if layout_option_available(layout, LayoutOption::MinimalAddress) {
            let on = layout_option_value(layout, LayoutOption::MinimalAddress).unwrap_or(false);
            let on_edit = Rc::clone(&cb.on_layout_edit);
            address_rows.push(toggle_row(
                "settings-minimal-address",
                "settings-minimal-address",
                None,
                on,
                true,
                px(0.0),
                style,
                move |next, window, cx| on_edit(LayoutEdit::MinimalAddress(next), window, cx),
            ));
        }
    }
    if appearance_editable {
        let behavior_idx = match selected_search_bar_behavior(prefs) {
            SearchBarBehavior::Normal => 0,
            SearchBarBehavior::FloatingOnType => 1,
            SearchBarBehavior::AlwaysFloating => 2,
        };
        let dd_id = SharedString::new_static("settings-search-bar-behavior");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_key = dd_id.clone();
        address_rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-search-bar-behavior"),
                style.foreground,
                style.secondary,
            )
            .control(
                ComboBox::new(
                    dd_id,
                    kr_i18n::t!("settings-search-bar-behavior"),
                    vec![
                        ComboBoxItem::option(kr_i18n::t!("search-bar-normal")),
                        ComboBoxItem::option(kr_i18n::t!("search-bar-floating-on-type")),
                        ComboBoxItem::option(kr_i18n::t!("search-bar-always-floating")),
                    ],
                )
                .selected(Some(behavior_idx))
                .open(open)
                .surface_color(style.surface)
                .border_color(style.border)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .on_toggle_open(move |next, window, cx| {
                    on_toggle(next.then(|| dd_key.clone()), window, cx);
                })
                .on_select(move |idx, window, cx| {
                    let next = match idx {
                        0 => SearchBarBehavior::Normal,
                        1 => SearchBarBehavior::FloatingOnType,
                        _ => SearchBarBehavior::AlwaysFloating,
                    };
                    on_edit(AppearanceEdit::SearchBarBehavior(next), window, cx);
                }),
            )
            .into_any_element(),
        );
        let on_backdrop = Rc::clone(&cb.on_appearance_edit);
        // Glass always lies over the menu material.
        let glass = wants_live_glass(prefs.glass_mode);
        address_rows.push(toggle_row(
            "settings-search-bar-backdrop",
            "settings-search-bar-menu-backdrop",
            Some("settings-menu-help"),
            flag_on(prefs.flags, AppearanceFlag::SearchBarMenuBackdrop) || glass,
            !glass,
            px(0.0),
            style,
            move |next, window, cx| {
                on_backdrop(AppearanceEdit::SearchBarMenuBackdrop(next), window, cx);
            },
        ));
        let on_glow = Rc::clone(&cb.on_appearance_edit);
        address_rows.push(toggle_row(
            "settings-address-glow",
            "settings-address-glow",
            Some("settings-address-glow-detail"),
            !flag_on(prefs.flags, AppearanceFlag::HideAddressGlow),
            true,
            px(0.0),
            style,
            move |next, window, cx| on_glow(AppearanceEdit::ShowAddressGlow(next), window, cx),
        ));
    }
    if !address_rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-address-group"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(address_rows))
                .into_any_element(),
        );
    }

    // 8. Tabs
    if appearance_editable {
        let on_sleep = Rc::clone(&cb.on_appearance_edit);
        let on_awake = Rc::clone(&cb.on_appearance_edit);
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-tabs-group"), style.foreground)
                .child(
                    SettingsCard::new(style.surface, style.border)
                        .row(toggle_row(
                            "settings-gray-sleeping-tabs",
                            "tabs-gray-sleeping-tabs",
                            Some("tabs-gray-sleeping-tabs-help"),
                            !flag_on(prefs.flags, AppearanceFlag::FullColorSleepingTabs),
                            true,
                            px(0.0),
                            style,
                            move |next, window, cx| {
                                on_sleep(AppearanceEdit::GraySleepingTabs(next), window, cx);
                            },
                        ))
                        .row(toggle_row(
                            "settings-switcher-awake-only",
                            "tabs-tab-switcher-awake-only",
                            Some("tabs-tab-switcher-awake-help"),
                            flag_on(prefs.flags, AppearanceFlag::SwitcherAwakeOnly),
                            true,
                            px(0.0),
                            style,
                            move |next, window, cx| {
                                on_awake(AppearanceEdit::SwitcherAwakeOnly(next), window, cx);
                            },
                        )),
                )
                .into_any_element(),
        );
    }

    // 9. Window (material, opacity slider when Acrylic, rounded frame, Frameless + pins, page margins)
    let mut window_rows: Vec<AnyElement> = Vec::new();
    if appearance_editable {
        let wm_idx = match prefs.window_material {
            WindowMaterialKind::Solid => 0,
            WindowMaterialKind::Mica => 1,
            WindowMaterialKind::MicaAlt => 2,
            WindowMaterialKind::Acrylic => 3,
        };
        let dd_id = SharedString::new_static("settings-window-material");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_appearance_edit);
        let dd_key = dd_id.clone();
        window_rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-window-material"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::t!("settings-window-material-detail"))
            .control(
                ComboBox::new(
                    dd_id,
                    kr_i18n::t!("settings-window-material"),
                    vec![
                        ComboBoxItem::option(kr_i18n::t!("settings-window-material-solid")),
                        ComboBoxItem::option(kr_i18n::t!("settings-window-material-mica")),
                        ComboBoxItem::option(kr_i18n::t!("settings-window-material-mica-alt")),
                        ComboBoxItem::option(kr_i18n::t!("settings-window-material-acrylic")),
                    ],
                )
                .selected(Some(wm_idx))
                .open(open)
                .surface_color(style.surface)
                .border_color(style.border)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .on_toggle_open(move |next, window, cx| {
                    on_toggle(next.then(|| dd_key.clone()), window, cx);
                })
                .on_select(move |idx, window, cx| {
                    let mat = match idx {
                        1 => WindowMaterialKind::Mica,
                        2 => WindowMaterialKind::MicaAlt,
                        3 => WindowMaterialKind::Acrylic,
                        _ => WindowMaterialKind::Solid,
                    };
                    on_edit(AppearanceEdit::WindowMaterial(mat), window, cx);
                }),
            )
            .into_any_element(),
        );

        if advanced && prefs.window_material == WindowMaterialKind::Acrylic {
            let opacity = if prefs.customization.opacity == 0 {
                APPEARANCE_CONTROLS.default_opacity_percent
            } else {
                prefs.customization.opacity
            };
            let span = (MAXIMUM_CHROME_OPACITY - MINIMUM_CHROME_OPACITY) as f32;
            let norm =
                ((opacity.saturating_sub(MINIMUM_CHROME_OPACITY)) as f32 / span).clamp(0.0, 1.0);
            let on_opacity = Rc::clone(&cb.on_appearance_edit);
            window_rows.push(
                SettingsRow::new(
                    kr_i18n::t!("settings-chrome-opacity"),
                    style.foreground,
                    style.secondary,
                )
                .description(kr_i18n::t!("settings-chrome-opacity-help"))
                .control(
                    div()
                        .flex_none()
                        .w(APPEARANCE_CONTROLS.slider_width)
                        .child(
                            Slider::new(
                                "settings-chrome-opacity",
                                kr_i18n::t!("settings-chrome-opacity"),
                                norm,
                            )
                            .fill_color(style.accent)
                            .thumb_color(style.accent)
                            .on_change(move |value, window, cx| {
                                #[expect(
                                    clippy::cast_possible_truncation,
                                    clippy::cast_sign_loss,
                                    reason = "value is clamped to 0.0..=1.0 before scaling to opacity percent"
                                )]
                                let pct = MINIMUM_CHROME_OPACITY
                                    + (value.clamp(0.0, 1.0) * span).round() as u32;
                                on_opacity(AppearanceEdit::ChromeOpacity(pct), window, cx);
                            }),
                        ),
                )
                .into_any_element(),
            );
        }
    }
    if layout_editable {
        if layout_option_available(layout, LayoutOption::RoundedFrame) {
            let on = layout_option_value(layout, LayoutOption::RoundedFrame).unwrap_or(true);
            let on_edit = Rc::clone(&cb.on_layout_edit);
            window_rows.push(toggle_row(
                "settings-rounded-frame",
                "settings-rounded-frame",
                None,
                on,
                true,
                px(0.0),
                style,
                move |next, window, cx| on_edit(LayoutEdit::RoundedFrame(next), window, cx),
            ));
        }

        let is_frameless = layout.flags.has(LayoutFlag::CompactMode);
        let on_frameless = Rc::clone(&cb.on_layout_edit);
        window_rows.push(toggle_row(
            "settings-frameless",
            "settings-frameless",
            Some("settings-frameless-detail"),
            is_frameless,
            true,
            px(0.0),
            style,
            move |next, window, cx| on_edit_compact(&on_frameless, next, window, cx),
        ));
        if is_frameless {
            if layout_option_available(layout, LayoutOption::PinSidebar) {
                let on = layout_option_value(layout, LayoutOption::PinSidebar).unwrap_or(false);
                let on_edit = Rc::clone(&cb.on_layout_edit);
                window_rows.push(toggle_row(
                    "settings-frameless-pin-sidebar",
                    "settings-frameless-pin-sidebar",
                    None,
                    on,
                    true,
                    px(FRAMELESS_CHILD_INDENT),
                    style,
                    move |next, window, cx| on_edit(LayoutEdit::PinSidebar(next), window, cx),
                ));
            }
            if layout_option_available(layout, LayoutOption::PinTop) {
                let on = layout_option_value(layout, LayoutOption::PinTop).unwrap_or(false);
                let on_edit = Rc::clone(&cb.on_layout_edit);
                window_rows.push(toggle_row(
                    "settings-frameless-pin-top",
                    "settings-frameless-pin-top",
                    None,
                    on,
                    true,
                    px(FRAMELESS_CHILD_INDENT),
                    style,
                    move |next, window, cx| on_edit(LayoutEdit::PinTop(next), window, cx),
                ));
            }
        }

        let margins_enabled = !frameless(layout.flags);
        let margins_idx = if layout.flags.has(LayoutFlag::MinimalMargins) {
            2
        } else {
            usize::from(layout.flags.has(LayoutFlag::CompactPageBorders))
        };
        let dd_id = SharedString::new_static("settings-page-margins");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_edit = Rc::clone(&cb.on_layout_edit);
        let dd_key = dd_id.clone();
        window_rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-page-margins"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::text(if margins_enabled {
                "settings-page-margins-detail"
            } else {
                "settings-page-margins-frameless"
            }))
            .control(
                ComboBox::new(
                    dd_id,
                    kr_i18n::t!("settings-page-margins"),
                    vec![
                        ComboBoxItem::option(kr_i18n::t!("settings-page-margins-standard")),
                        ComboBoxItem::option(kr_i18n::t!("settings-page-margins-compact")),
                        ComboBoxItem::option(kr_i18n::t!("settings-page-margins-minimal")),
                    ],
                )
                .selected(Some(margins_idx))
                .open(open)
                .enabled(margins_enabled)
                .surface_color(style.surface)
                .border_color(style.border)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .on_toggle_open(move |next, window, cx| {
                    on_toggle(next.then(|| dd_key.clone()), window, cx);
                })
                .on_select(move |idx, window, cx| {
                    let next = match idx {
                        1 => PageMargins::Compact,
                        2 => PageMargins::Minimal,
                        _ => PageMargins::Standard,
                    };
                    on_edit(LayoutEdit::PageMargins(next), window, cx);
                }),
            )
            .into_any_element(),
        );
    }
    if !window_rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-window-group"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(window_rows))
                .into_any_element(),
        );
    }

    // 10. Tab previews
    if appearance_editable {
        let on_images = Rc::clone(&cb.on_appearance_edit);
        let on_mem = Rc::clone(&cb.on_appearance_edit);
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-tab-previews-group"), style.foreground)
                .child(
                    SettingsCard::new(style.surface, style.border)
                        .row(toggle_row(
                            "settings-hover-images",
                            "settings-hover-images",
                            Some("settings-hover-help"),
                            !flag_on(prefs.flags, AppearanceFlag::HideHoverImages),
                            true,
                            px(0.0),
                            style,
                            move |next, window, cx| {
                                on_images(AppearanceEdit::HoverImages(next), window, cx);
                            },
                        ))
                        .row(toggle_row(
                            "settings-hover-memory",
                            "settings-hover-memory",
                            None,
                            !flag_on(prefs.flags, AppearanceFlag::HideHoverMemory),
                            true,
                            px(0.0),
                            style,
                            move |next, window, cx| {
                                on_mem(AppearanceEdit::HoverMemory(next), window, cx);
                            },
                        ))
                        .rows(inbox_previews_row(panel, style, cb)),
                )
                .into_any_element(),
        );
    }

    sections
}

/// The unread mail toggle, when the browser can read a mail site.
fn inbox_previews_row(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> Option<AnyElement> {
    let browser = panel.browser;
    let snapshot = browser
        .snapshot()
        .filter(|_| browser.supports_control(SettingsControl::InboxPreviews))?;
    let managed = browser.managed(SettingsControl::InboxPreviews);
    let pending = browser.pending(BrowserSetting::InboxPreviews);
    let description = if managed {
        "settings-managed"
    } else if pending {
        "settings-pending"
    } else {
        "settings-inbox-previews-help"
    };
    let on_change = Rc::clone(&cb.on_browser_setting);
    Some(toggle_row(
        "settings-inbox-previews",
        "settings-inbox-previews",
        Some(description),
        snapshot.inbox_previews,
        browser.editable && !managed && !pending,
        px(0.0),
        style,
        move |on, window, cx| {
            on_change(BrowserSetting::InboxPreviews, u32::from(on), window, cx);
        },
    ))
}

fn on_edit_compact(
    handler: &super::appearance_options::LayoutEditHandler,
    next: bool,
    window: &mut Window,
    cx: &mut App,
) {
    handler(LayoutEdit::CompactMode(next), window, cx);
}
