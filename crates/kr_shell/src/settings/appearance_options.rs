//! Visual option cards and controls for Appearance Settings: icon packs,
//! corner styles, interface font/size, row height, motion controls, and layout
//! cards (`settings_appearance_options.cpp:1-399`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Entity, Pixels, Role, SharedString, Window, div, px, svg};
use kr_core::{
    model::{
        appearance::{AppearanceEdit, AppearanceFlag, IconPack as CoreIconPack},
        appearance_controls::{
            AnimationSpeed, MAXIMUM_INTERFACE_FONT, MINIMUM_INTERFACE_FONT, ReduceMotion, RowHeight,
        },
        layout::LayoutPrefs,
        look::InterfaceLook,
        settings::{LayoutChoice, LayoutEdit},
    },
    presentation::settings::layout::{
        LayoutOption, SETTINGS_LAYOUTS, layout_option_available, layout_option_value,
    },
};
use kr_ui::{
    ActiveTheme as _, BUNDLED_FONTS, ComboBox, ComboBoxItem, CornerStyle as UiCornerStyle,
    IconPack as UiIconPack, IconRole, InstalledFonts, LayoutPreview, RadioCard, SegmentedChoice,
    SettingsCard, SettingsRow, SettingsSectionView, Spacing, TextInput, ToggleSwitch,
    assets::icon_pack_asset_path,
    tokens::settings::{APPEARANCE_CONTROLS, SETTINGS, SETTINGS_LAYOUT_PREVIEW},
};

use super::{
    general::{BrowserSettingHandler, SettingsActionHandler},
    layout_diagram::layout_diagram,
    style::SettingsStyle,
};

pub(crate) type DropdownToggleHandler = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
pub(crate) type AppearanceEditHandler = Rc<dyn Fn(AppearanceEdit, &mut Window, &mut App)>;
pub(crate) type LookHandler = Rc<dyn Fn(InterfaceLook, &mut Window, &mut App)>;
pub(crate) type InterfaceFontHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub(crate) type LayoutChoiceHandler = Rc<dyn Fn(LayoutChoice, &mut Window, &mut App)>;
pub(crate) type LayoutEditHandler = Rc<dyn Fn(LayoutEdit, &mut Window, &mut App)>;
pub(crate) type SidebarWidthHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// Shared callbacks and state for Appearance option sections.
#[derive(Clone)]
pub(crate) struct AppearanceCallbacks {
    pub open_dropdown: Option<SharedString>,
    pub on_toggle_dropdown: DropdownToggleHandler,
    pub on_look: LookHandler,
    pub on_appearance_edit: AppearanceEditHandler,
    pub on_browser_setting: BrowserSettingHandler,
    pub on_action: SettingsActionHandler,
    pub on_interface_font: InterfaceFontHandler,
    pub on_layout_choice: LayoutChoiceHandler,
    pub on_layout_edit: LayoutEditHandler,
    pub on_sidebar_width: SidebarWidthHandler,
    pub sidebar_width_input: Entity<TextInput>,
}

const ICON_PACK_LABELS: [(CoreIconPack, UiIconPack, &str); 5] = [
    (CoreIconPack::Fluent, UiIconPack::Fluent, "Fluent"),
    (CoreIconPack::Lucide, UiIconPack::Lucide, "Lucide"),
    (CoreIconPack::Phosphor, UiIconPack::Phosphor, "Phosphor"),
    (CoreIconPack::Tabler, UiIconPack::Tabler, "Tabler"),
    (CoreIconPack::Radix, UiIconPack::Radix, "Radix"),
];

const PREVIEW_ICON_ROLES: [IconRole; 3] = [IconRole::Back, IconRole::Reload, IconRole::Settings];

/// Renders the Icons section (5 icon-pack radio cards + Two-tone toggle).
pub(crate) fn render_icons_section(
    active_pack: CoreIconPack,
    two_tone: bool,
    pack_editable: bool,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> AnyElement {
    let cards: Vec<AnyElement> = ICON_PACK_LABELS
        .into_iter()
        .map(|(core_pack, ui_pack, name)| {
            let selected = active_pack == core_pack;
            let on_edit = Rc::clone(&cb.on_appearance_edit);
            let ink = if selected {
                style.foreground
            } else {
                style.secondary
            };
            let preview = div().flex().items_center().gap(px(6.0)).children(
                PREVIEW_ICON_ROLES.into_iter().filter_map(|role| {
                    icon_pack_asset_path(ui_pack, role.as_str()).map(|path| {
                        svg()
                            .path(path)
                            .size(APPEARANCE_CONTROLS.preview_icon_size)
                            .text_color(ink)
                    })
                }),
            );
            RadioCard::new(
                SharedString::from(format!("settings-icon-pack-{}", ui_pack.id())),
                SharedString::new_static(name),
                selected,
            )
            .enabled(pack_editable)
            .surface_color(style.surface)
            .border_color(style.border)
            .selected_border_color(style.accent)
            .text_color(style.foreground)
            .secondary_color(style.secondary)
            .preview(preview)
            .on_select(move |window, cx| {
                on_edit(AppearanceEdit::IconPack(core_pack), window, cx);
            })
            .into_any_element()
        })
        .collect();

    let on_two_tone = Rc::clone(&cb.on_appearance_edit);
    let two_tone_row = SettingsRow::new(
        kr_i18n::t!("settings-two-tone-icons"),
        style.foreground,
        style.secondary,
    )
    .description(kr_i18n::t!("settings-two-tone-icons-description"))
    .control(
        ToggleSwitch::new(
            "settings-two-tone-icons",
            kr_i18n::t!("settings-two-tone-icons"),
            two_tone,
        )
        .fill_on(style.accent)
        .thumb_on(style.accent_ink)
        .border_off(style.secondary)
        .thumb_off(style.secondary)
        .on_toggle(move |next, window, cx| {
            on_two_tone(AppearanceEdit::TwoToneIcons(next), window, cx);
        }),
    );

    SettingsSectionView::new(kr_i18n::t!("settings-appearance-icons"), style.foreground)
        .child(
            SettingsCard::new(style.surface, style.border)
                .row(
                    div()
                        .w_full()
                        .p(style.row_inset)
                        .flex()
                        .flex_col()
                        .gap(SETTINGS.row_gap)
                        .child(
                            div()
                                .text_size(SETTINGS.description_size)
                                .text_color(style.secondary)
                                .child(kr_i18n::t!("settings-icons-description")),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(APPEARANCE_CONTROLS.card_gap)
                                .children(cards),
                        ),
                )
                .row(two_tone_row),
        )
        .into_any_element()
}

/// Renders the Corners section (Square, Subtle, Rounded, Round radio cards).
pub(crate) fn render_corners_section(
    active: kr_core::model::appearance_controls::CornerStyle,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> AnyElement {
    use kr_core::model::appearance_controls::CornerStyle as CoreCorner;
    let items = [
        (
            CoreCorner::Square,
            UiCornerStyle::Square,
            "settings-corner-square",
        ),
        (
            CoreCorner::Subtle,
            UiCornerStyle::Subtle,
            "settings-corner-subtle",
        ),
        (
            CoreCorner::Rounded,
            UiCornerStyle::Rounded,
            "settings-corner-rounded",
        ),
        (
            CoreCorner::Round,
            UiCornerStyle::Round,
            "settings-corner-round",
        ),
    ];
    let cards: Vec<AnyElement> = items
        .into_iter()
        .map(|(core_style, ui_style, key)| {
            let selected = active == core_style;
            let on_edit = Rc::clone(&cb.on_appearance_edit);
            let corner_radius = ui_style.resolve(px(8.0));
            let preview = div()
                .size(APPEARANCE_CONTROLS.preview_corner_size)
                .border_t(px(2.0))
                .border_l(px(2.0))
                .rounded_tl(corner_radius)
                .border_color(if selected {
                    style.accent
                } else {
                    style.secondary
                });
            RadioCard::new(SharedString::new_static(key), kr_i18n::text(key), selected)
                .surface_color(style.surface)
                .border_color(style.border)
                .selected_border_color(style.accent)
                .text_color(style.foreground)
                .secondary_color(style.secondary)
                .preview(preview)
                .on_select(move |window, cx| {
                    on_edit(AppearanceEdit::CornerStyle(core_style), window, cx);
                })
                .into_any_element()
        })
        .collect();

    SettingsSectionView::new(kr_i18n::t!("settings-appearance-corners"), style.foreground)
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(APPEARANCE_CONTROLS.card_gap)
                .children(cards),
        )
        .into_any_element()
}

/// The system's own fonts that the picker offers.
fn installed_fonts(cx: &App) -> Vec<&'static str> {
    if cfg!(target_os = "windows") {
        // Every Windows that Krypton runs on has them.
        return vec!["Segoe UI Variable", "Segoe UI", "Calibri", "Arial"];
    }
    InstalledFonts::among(
        &[
            "Adwaita Sans",
            "Cantarell",
            "Noto Sans",
            "Ubuntu Sans",
            "Ubuntu",
            "DejaVu Sans",
            "Liberation Sans",
            "Helvetica Neue",
            "Avenir Next",
            "Arial",
        ],
        cx,
    )
}

/// Renders Font & Interface controls (interface font picker, font size stepper,
/// row height, reduce motion, animation speed).
#[expect(
    clippy::too_many_arguments,
    reason = "renders the grouped interface appearance rows from current preferences"
)]
pub(crate) fn render_interface_section(
    interface_font: Option<&str>,
    font_size: u32,
    row_height: RowHeight,
    reduce_motion: ReduceMotion,
    animation_speed: AnimationSpeed,
    advanced: bool,
    switch_rows: Vec<AnyElement>,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
    cx: &App,
) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();

    if let Some(current_font) = interface_font {
        let mut items: Vec<ComboBoxItem> = Vec::new();
        let mut values: Vec<Option<String>> = Vec::new();
        items.push(ComboBoxItem::header(kr_i18n::t!("settings-bundled-fonts")));
        values.push(None);
        let mut selected = 0usize;
        for spec in BUNDLED_FONTS {
            if current_font.eq_ignore_ascii_case(spec.family)
                || current_font.eq_ignore_ascii_case(spec.name)
            {
                selected = items.len();
            }
            items.push(ComboBoxItem::with_font(spec.name, spec.family));
            values.push(Some(spec.family.to_owned()));
        }
        let installed = installed_fonts(cx);
        if !installed.is_empty() {
            items.push(ComboBoxItem::header(kr_i18n::t!(
                "settings-installed-fonts"
            )));
            values.push(None);
        }
        for fam in installed {
            if current_font.eq_ignore_ascii_case(fam) {
                selected = items.len();
            }
            items.push(ComboBoxItem::with_font(fam, fam));
            values.push(Some(fam.to_owned()));
        }
        let dd_id = SharedString::new_static("settings-interface-font");
        let open = cb.open_dropdown.as_ref() == Some(&dd_id);
        let on_toggle = Rc::clone(&cb.on_toggle_dropdown);
        let on_font = Rc::clone(&cb.on_interface_font);
        let dd_key = dd_id.clone();
        let control = ComboBox::new(dd_id, kr_i18n::t!("settings-interface-font"), items)
            .selected(Some(selected))
            .open(open)
            .surface_color(style.surface)
            .border_color(style.border)
            .text_color(style.foreground)
            .secondary_color(style.secondary)
            .on_toggle_open(move |next, window, cx| {
                on_toggle(next.then(|| dd_key.clone()), window, cx);
            })
            .on_select(move |idx, window, cx| {
                if let Some(Some(family)) = values.get(idx) {
                    on_font(family.clone(), window, cx);
                }
            });
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-interface-font"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::t!("settings-interface-font-detail"))
            .control(control)
            .into_any_element(),
        );
    }

    if advanced {
        let effective_size = if font_size == 0 { 14 } else { font_size };
        let on_dec = Rc::clone(&cb.on_appearance_edit);
        let on_inc = Rc::clone(&cb.on_appearance_edit);
        let hover_bg = cx.theme().palette.button_hover;
        let can_dec = effective_size > MINIMUM_INTERFACE_FONT;
        let can_inc = effective_size < MAXIMUM_INTERFACE_FONT;
        let stepper = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("settings-font-dec")
                    .role(Role::Button)
                    .aria_label(kr_i18n::t!("settings-smaller-font"))
                    .size(APPEARANCE_CONTROLS.step_button_size)
                    .rounded(
                        cx.theme()
                            .resolve_radius(cx.theme().sizes.settings.card_radius),
                    )
                    .border(SETTINGS.border_width)
                    .border_color(style.border)
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(style.foreground)
                    .when(!can_dec, |el| el.opacity(0.4))
                    .when(can_dec, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .active(move |s| s.opacity(0.84))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                on_dec(
                                    AppearanceEdit::InterfaceFontSize(effective_size - 1),
                                    window,
                                    cx,
                                );
                            })
                    })
                    .child("−"),
            )
            .child(
                div()
                    .min_w(px(46.0))
                    .text_center()
                    .text_size(cx.theme().settings_font(SETTINGS.body_size))
                    .text_color(style.foreground)
                    .child(SharedString::from(format!(
                        "{effective_size}{}",
                        kr_i18n::t!("settings-font-pixels")
                    ))),
            )
            .child(
                div()
                    .id("settings-font-inc")
                    .role(Role::Button)
                    .aria_label(kr_i18n::t!("settings-larger-font"))
                    .size(APPEARANCE_CONTROLS.step_button_size)
                    .rounded(
                        cx.theme()
                            .resolve_radius(cx.theme().sizes.settings.card_radius),
                    )
                    .border(SETTINGS.border_width)
                    .border_color(style.border)
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(style.foreground)
                    .when(!can_inc, |el| el.opacity(0.4))
                    .when(can_inc, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .active(move |s| s.opacity(0.84))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                on_inc(
                                    AppearanceEdit::InterfaceFontSize(effective_size + 1),
                                    window,
                                    cx,
                                );
                            })
                    })
                    .child("+"),
            );
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-appearance-font"),
                style.foreground,
                style.secondary,
            )
            .control(stepper)
            .into_any_element(),
        );

        let rh_idx = match row_height {
            RowHeight::Compact => 0,
            RowHeight::Regular => 1,
            RowHeight::Spacious => 2,
        };
        let on_rh = Rc::clone(&cb.on_appearance_edit);
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-row-height"),
                style.foreground,
                style.secondary,
            )
            .control(
                SegmentedChoice::new(
                    "settings-row-height",
                    vec![
                        kr_i18n::t!("settings-row-height-compact"),
                        kr_i18n::t!("settings-row-height-regular"),
                        kr_i18n::t!("settings-row-height-spacious"),
                    ],
                    rh_idx,
                )
                .surface_color(style.surface)
                .border_color(style.border)
                .selected_fill_color(style.accent)
                .text_color(style.accent_ink)
                .secondary_color(style.secondary)
                .on_select(move |idx, window, cx| {
                    let next = match idx {
                        0 => RowHeight::Compact,
                        2 => RowHeight::Spacious,
                        _ => RowHeight::Regular,
                    };
                    on_rh(AppearanceEdit::RowHeight(next), window, cx);
                }),
            )
            .into_any_element(),
        );

        let rm_idx = match reduce_motion {
            ReduceMotion::System => 0,
            ReduceMotion::Always => 1,
            ReduceMotion::Never => 2,
        };
        let on_rm = Rc::clone(&cb.on_appearance_edit);
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-reduce-motion"),
                style.foreground,
                style.secondary,
            )
            .control(
                SegmentedChoice::new(
                    "settings-reduce-motion",
                    vec![
                        kr_i18n::t!("settings-motion-system"),
                        kr_i18n::t!("settings-motion-always"),
                        kr_i18n::t!("settings-motion-never"),
                    ],
                    rm_idx,
                )
                .surface_color(style.surface)
                .border_color(style.border)
                .selected_fill_color(style.accent)
                .text_color(style.accent_ink)
                .secondary_color(style.secondary)
                .on_select(move |idx, window, cx| {
                    let next = match idx {
                        1 => ReduceMotion::Always,
                        2 => ReduceMotion::Never,
                        _ => ReduceMotion::System,
                    };
                    on_rm(AppearanceEdit::ReduceMotion(next), window, cx);
                }),
            )
            .into_any_element(),
        );

        let sp_idx = match animation_speed {
            AnimationSpeed::Slow => 0,
            AnimationSpeed::Standard => 1,
            AnimationSpeed::Quick => 2,
        };
        let on_sp = Rc::clone(&cb.on_appearance_edit);
        rows.push(
            SettingsRow::new(
                kr_i18n::t!("settings-animation-speed"),
                style.foreground,
                style.secondary,
            )
            .control(
                SegmentedChoice::new(
                    "settings-animation-speed",
                    vec![
                        kr_i18n::t!("settings-motion-slow"),
                        kr_i18n::t!("settings-motion-standard"),
                        kr_i18n::t!("settings-motion-quick"),
                    ],
                    sp_idx,
                )
                .surface_color(style.surface)
                .border_color(style.border)
                .selected_fill_color(style.accent)
                .text_color(style.accent_ink)
                .secondary_color(style.secondary)
                .on_select(move |idx, window, cx| {
                    let next = match idx {
                        0 => AnimationSpeed::Slow,
                        2 => AnimationSpeed::Quick,
                        _ => AnimationSpeed::Standard,
                    };
                    on_sp(AppearanceEdit::AnimationSpeed(next), window, cx);
                }),
            )
            .into_any_element(),
        );
    }

    rows.extend(switch_rows);

    SettingsSectionView::new(
        kr_i18n::t!("settings-appearance-interface"),
        style.foreground,
    )
    .child(SettingsCard::new(style.surface, style.border).rows(rows))
    .into_any_element()
}

/// Renders the Layout section with the 6 `LayoutPreview` schematic radio cards
/// (3 horizontal, 3 vertical) and the Seamless Toolbar toggle.
pub(crate) fn render_layout_section(
    layout_prefs: &LayoutPrefs,
    selected: LayoutChoice,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> AnyElement {
    let mut horizontal_cards: Vec<AnyElement> = Vec::new();
    let mut vertical_cards: Vec<AnyElement> = Vec::new();

    for item in SETTINGS_LAYOUTS {
        let is_selected = item.choice == selected;
        let on_choice = Rc::clone(&cb.on_layout_choice);
        let card = RadioCard::new(
            SharedString::from(format!("settings-layout-{}", item.label.fluent_id())),
            kr_i18n::text(item.label.fluent_id()),
            is_selected,
        )
        .height(None)
        .padding(Spacing::KRYPTON.tab_padding)
        .max_width(SETTINGS_LAYOUT_PREVIEW.card_width)
        .surface_color(style.surface)
        .border_color(style.border)
        .selected_border_color(style.accent)
        .text_color(style.foreground)
        .secondary_color(style.secondary)
        .preview(
            LayoutPreview::new(layout_diagram(item.choice)).colors(style.surface, style.foreground),
        )
        .on_select(move |window, cx| {
            on_choice(item.choice, window, cx);
        })
        .into_any_element();
        if item.horizontal {
            horizontal_cards.push(card);
        } else {
            vertical_cards.push(card);
        }
    }

    let mut card = SettingsCard::new(style.surface, style.border).row(
        div()
            .w_full()
            .p(style.row_inset)
            .flex()
            .flex_col()
            .gap(APPEARANCE_CONTROLS.card_gap)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(APPEARANCE_CONTROLS.card_gap)
                    .children(horizontal_cards),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(APPEARANCE_CONTROLS.card_gap)
                    .children(vertical_cards),
            ),
    );

    if layout_option_available(layout_prefs, LayoutOption::SeamlessToolbar) {
        let on = layout_option_value(layout_prefs, LayoutOption::SeamlessToolbar).unwrap_or(false);
        let on_edit = Rc::clone(&cb.on_layout_edit);
        card = card.row(
            SettingsRow::new(
                kr_i18n::t!("layout-seamless-toolbar"),
                style.foreground,
                style.secondary,
            )
            .description(kr_i18n::t!("layout-seamless-toolbar-detail"))
            .control(
                ToggleSwitch::new(
                    "settings-seamless-toolbar",
                    kr_i18n::t!("layout-seamless-toolbar"),
                    on,
                )
                .fill_on(style.accent)
                .thumb_on(style.accent_ink)
                .border_off(style.secondary)
                .thumb_off(style.secondary)
                .on_toggle(move |next, window, cx| {
                    on_edit(LayoutEdit::SeamlessToolbar(next), window, cx);
                }),
            ),
        );
    }

    SettingsSectionView::new(kr_i18n::t!("settings-layout"), style.foreground)
        .child(card)
        .into_any_element()
}

/// Converts a `kr_core::model::appearance::AppearanceFlag` boolean switch into
/// a themed [`ToggleSwitch`] row.
#[expect(
    clippy::too_many_arguments,
    reason = "helper builds one labeled toggle row with palette and callback"
)]
pub(crate) fn toggle_row(
    id: &'static str,
    label_key: &'static str,
    description_key: Option<&'static str>,
    checked: bool,
    enabled: bool,
    indent: Pixels,
    style: SettingsStyle,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    SettingsRow::new(kr_i18n::text(label_key), style.foreground, style.secondary)
        .when_some(description_key, |row, key| {
            row.description(kr_i18n::text(key))
        })
        .indented(indent > px(0.0))
        .control(
            ToggleSwitch::new(id, kr_i18n::text(label_key), checked)
                .enabled(enabled)
                .fill_on(style.accent)
                .thumb_on(style.accent_ink)
                .border_off(style.secondary)
                .thumb_off(style.secondary)
                .on_toggle(on_toggle),
        )
        .into_any_element()
}

/// Helper reading whether `flag` is enabled (not hidden) on `prefs`.
#[must_use]
pub(crate) fn flag_on(
    flags: kr_core::core::flags::Flags<AppearanceFlag>,
    flag: AppearanceFlag,
) -> bool {
    flags.has(flag)
}
