//! Visual option cards and controls for Appearance Settings: icon packs,
//! corner styles, interface font/size, row height, motion controls, and layout
//! schematic cards (`settings_appearance_options.cpp:1-399`,
//! `layout_preview.cpp:15-245`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Entity, Pixels, Role, SharedString, Window, div, px, svg};
use kr_core::{
    layout::shell_layout::{ShellLayoutInput, compute_layout},
    model::{
        appearance::{AppearanceEdit, AppearanceFlag, IconPack as CoreIconPack},
        appearance_controls::{
            AnimationSpeed, MAXIMUM_INTERFACE_FONT, MINIMUM_INTERFACE_FONT, ReduceMotion, RowHeight,
        },
        layout::{LayoutFlag, LayoutPrefs, TabLayout, tab_layout_of},
        settings::{LayoutChoice, LayoutEdit},
        window::WindowState,
    },
    presentation::settings::layout::{
        LayoutOption, SETTINGS_LAYOUTS, layout_option_available, layout_option_value, select_layout,
    },
};
use kr_ui::{
    ActiveTheme as _, BUNDLED_FONTS, ComboBox, ComboBoxItem, CornerStyle as UiCornerStyle,
    IconPack as UiIconPack, IconRole, LayoutPreview, LayoutPreviewSpec, PreviewBlock, PreviewFill,
    PreviewRect, RadioCard, SegmentedChoice, SettingsCard, SettingsRow, SettingsSectionView,
    TextInput, ToggleSwitch,
    assets::icon_pack_asset_path,
    tokens::settings::{APPEARANCE_CONTROLS, SETTINGS, SETTINGS_LAYOUT_PREVIEW},
};

use super::{general::BrowserSettingHandler, style::SettingsStyle};

pub(crate) type DropdownToggleHandler = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
pub(crate) type AppearanceEditHandler = Rc<dyn Fn(AppearanceEdit, &mut Window, &mut App)>;
pub(crate) type InterfaceFontHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub(crate) type LayoutChoiceHandler = Rc<dyn Fn(LayoutChoice, &mut Window, &mut App)>;
pub(crate) type LayoutEditHandler = Rc<dyn Fn(LayoutEdit, &mut Window, &mut App)>;
pub(crate) type SidebarWidthHandler = Rc<dyn Fn(f32, &mut Window, &mut App)>;

/// Shared callbacks and state for Appearance option sections.
#[derive(Clone)]
pub(crate) struct AppearanceCallbacks {
    pub open_dropdown: Option<SharedString>,
    pub on_toggle_dropdown: DropdownToggleHandler,
    pub on_appearance_edit: AppearanceEditHandler,
    pub on_browser_setting: BrowserSettingHandler,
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
                        .p(SETTINGS.row_inset)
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
        items.push(ComboBoxItem::header(kr_i18n::t!(
            "settings-installed-fonts"
        )));
        values.push(None);
        let system_fonts = ["Segoe UI Variable", "Segoe UI", "Calibri", "Arial"];
        for fam in system_fonts {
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
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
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
                    .text_size(cx.theme().scale_font(SETTINGS.body_size))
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
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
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
        let preview_spec = build_layout_preview_spec(layout_prefs, item.choice);
        let card = RadioCard::new(
            SharedString::from(format!("settings-layout-{}", item.label.fluent_id())),
            kr_i18n::text(item.label.fluent_id()),
            is_selected,
        )
        .height(None)
        .padding(px(10.0))
        .max_width(SETTINGS_LAYOUT_PREVIEW.card_width)
        .surface_color(style.surface)
        .border_color(style.border)
        .selected_border_color(style.accent)
        .text_color(style.foreground)
        .secondary_color(style.secondary)
        .preview(
            LayoutPreview::new(preview_spec)
                .size(
                    SETTINGS_LAYOUT_PREVIEW.diagram_width,
                    SETTINGS_LAYOUT_PREVIEW.diagram_height,
                )
                .colors(style.surface, style.foreground),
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
            .p(SETTINGS.row_inset)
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

/// Computes a schematic preview for `choice` using `kr_core::layout::compute_layout`
/// on the canonical `860×460` preview viewport (`layout_preview.cpp:100-190`).
pub(crate) fn build_layout_preview_spec(
    base: &LayoutPrefs,
    choice: LayoutChoice,
) -> LayoutPreviewSpec {
    let mut prefs = select_layout(*base, choice);
    prefs.flags.set(LayoutFlag::CompactMode, false);
    prefs.flags.set(LayoutFlag::FramelessMode, false);
    let window = WindowState {
        client: kr_core::core::geometry::Rect {
            x: 0.0,
            y: 0.0,
            width: SETTINGS_LAYOUT_PREVIEW.width,
            height: SETTINGS_LAYOUT_PREVIEW.height,
        },
        ..WindowState::default()
    };
    let layout = compute_layout(
        &window,
        &prefs,
        ShellLayoutInput {
            tab_count: 4,
            show_shadows: false,
            ..ShellLayoutInput::default()
        },
    );
    let mut blocks = vec![PreviewBlock {
        rect: PreviewRect::new(
            0.0,
            0.0,
            SETTINGS_LAYOUT_PREVIEW.width,
            SETTINGS_LAYOUT_PREVIEW.height,
        ),
        radius: SETTINGS_LAYOUT_PREVIEW.window_radius,
        fill: PreviewFill::Chrome,
        stroke_width: SETTINGS_LAYOUT_PREVIEW.frame_stroke,
    }];
    if layout.card.width > 0.0 && layout.card.height > 0.0 {
        blocks.push(PreviewBlock {
            rect: PreviewRect::new(
                layout.card.x,
                layout.card.y,
                layout.card.width,
                layout.card.height,
            ),
            radius: SETTINGS_LAYOUT_PREVIEW.chrome_radius,
            fill: PreviewFill::Page,
            stroke_width: SETTINGS_LAYOUT_PREVIEW.chrome_stroke,
        });
    }
    if layout.sidebar_visible && layout.sidebar.width > 0.0 && layout.sidebar.height > 0.0 {
        let sx = layout.sidebar.x + 12.0;
        let sw = (layout.sidebar.width - 24.0).max(20.0);
        for row in 0..4 {
            let y = layout.sidebar.y + 62.0 + row as f32 * 34.0;
            if y + 20.0 > layout.sidebar.bottom() {
                break;
            }
            blocks.push(PreviewBlock {
                rect: PreviewRect::new(sx, y, sw, 22.0),
                radius: SETTINGS_LAYOUT_PREVIEW.chrome_radius,
                fill: if row == 1 {
                    PreviewFill::Active
                } else {
                    PreviewFill::Control
                },
                stroke_width: 0.0,
            });
        }
    }
    if layout.tab_strip_visible && layout.tab_strip.width > 0.0 && layout.tab_strip.height > 0.0 {
        let count = 4usize;
        let gap = 8.0;
        let tab_w = ((layout.tab_strip.width - gap * 3.0) / count as f32).max(24.0);
        let h = (layout.tab_strip.height - 10.0).max(16.0);
        let y = layout.tab_strip.y + 5.0;
        for idx in 0..count {
            let x = layout.tab_strip.x + idx as f32 * (tab_w + gap);
            blocks.push(PreviewBlock {
                rect: PreviewRect::new(x, y, tab_w, h),
                radius: SETTINGS_LAYOUT_PREVIEW.chrome_radius,
                fill: if idx == 1 {
                    PreviewFill::Active
                } else {
                    PreviewFill::Control
                },
                stroke_width: 0.0,
            });
        }
    }
    if layout.toolbar.width > 0.0 && layout.toolbar.height > 0.0 {
        let addr_w = (layout.toolbar.width * 0.45).clamp(80.0, 260.0);
        let addr_h = (layout.toolbar.height - 12.0).max(16.0);
        let addr_x = layout.toolbar.x + (layout.toolbar.width - addr_w) * 0.5;
        let addr_y = layout.toolbar.y + (layout.toolbar.height - addr_h) * 0.5;
        blocks.push(PreviewBlock {
            rect: PreviewRect::new(addr_x, addr_y, addr_w, addr_h),
            radius: SETTINGS_LAYOUT_PREVIEW.chrome_radius,
            fill: PreviewFill::Control,
            stroke_width: 0.0,
        });
    }
    if tab_layout_of(prefs.flags) == TabLayout::Vertical
        && !layout.sidebar_visible
        && layout.toolbar.height > 0.0
    {
        blocks.push(PreviewBlock {
            rect: PreviewRect::new(16.0, layout.toolbar.y + 8.0, 24.0, 24.0),
            radius: SETTINGS_LAYOUT_PREVIEW.chrome_radius,
            fill: PreviewFill::Mark,
            stroke_width: 0.0,
        });
    }
    LayoutPreviewSpec { blocks }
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
