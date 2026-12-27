//! What each Boost flyout shows (`BoostEditor::Details`, `ColorSettings`,
//! `Size`, `Case`, `Code` and `Colors`) and the size WinUI gives it.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, Font, Pixels, SharedString, TextRun, Window, div, px,
};
use kr_core::{
    metrics::boost as metrics,
    model::boost::{BoostAppearance, BoostDraft, BoostEdit, BoostLetterCase},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusRing, IconRole, NativeSlider, TextInput, Theme,
    combo_box::{ComboBox, ComboBoxItem},
    keyboard_focused,
    tokens::{
        boost_editor::{self as tokens, text_box},
        native_controls::{TEXT_LINE, color_picker, flyout as presenter, slider},
        settings::SETTINGS,
    },
};

use super::super::field;
use super::{
    BoostEditor, ColorRole, MATCH_KINDS, Section,
    button::{Action, ButtonLook},
    colors,
};

/// Space a combo box adds beside its label: its padding, border and chevron.
const COMBO_CHROME: f32 = 50.0;
/// `TextControlThemeMinWidth`.
const FIELD_MIN_WIDTH: f32 = 64.0;
/// Room for the caret after a field's text.
const CARET_ROOM: f32 = 2.0;

/// Widths and heights of the panel's text, measured like the text system
/// will lay it out.
struct Measure<'a> {
    theme: &'a Theme,
    window: &'a Window,
}

impl Measure<'_> {
    fn extent(&self, text: SharedString, size: Pixels, wrap: Option<f32>) -> (f32, usize) {
        let run = TextRun {
            len: text.len(),
            font: Font {
                family: self.theme.typography.family.clone(),
                ..Font::default()
            },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = tokens::LABEL_LINE;
        self.window
            .text_system()
            .shape_text(text, size, &[run], wrap.map(px), None)
            .map_or((0.0, 1), |lines| {
                lines.iter().fold((0.0_f32, 0), |(width, rows), shaped| {
                    let extent = shaped.size(line);
                    (
                        width.max(f32::from(extent.width).ceil()),
                        rows + shaped.wrap_boundaries().len() + 1,
                    )
                })
            })
    }

    fn width(&self, text: SharedString, size: Pixels) -> f32 {
        self.extent(text, size, None).0
    }

    /// A button's natural width: its padding, label and icon.
    fn button(&self, label: SharedString, icon: bool) -> f32 {
        let icon = if icon {
            f32::from(tokens::ICON_SIZE)
        } else {
            0.0
        };
        2.0 * metrics::PADDING + self.width(label, tokens::FONT_SIZE) + icon
    }
}

fn case_options() -> [(BoostLetterCase, SharedString); 4] {
    [
        (BoostLetterCase::Site, t!("boost-original")),
        (BoostLetterCase::Uppercase, t!("boost-uppercase")),
        (BoostLetterCase::Lowercase, t!("boost-lowercase")),
        (BoostLetterCase::Capitalize, t!("boost-title-case")),
    ]
}

fn match_labels() -> [SharedString; 4] {
    [
        t!("boost-domain"),
        t!("boost-url-contains"),
        t!("boost-url-equals"),
        t!("boost-regular-expression"),
    ]
}

impl BoostEditor {
    /// The card size of `section`: its content inside the default presenter.
    pub(super) fn section_size(&self, section: Section, window: &Window, cx: &App) -> (f32, f32) {
        let inline = 2.0 * (f32::from(presenter::PADDING_X) + presenter::BORDER);
        let block =
            f32::from(presenter::PADDING_TOP + presenter::PADDING_BOTTOM) + 2.0 * presenter::BORDER;
        let measure = Measure {
            theme: cx.theme(),
            window,
        };
        let slider_height = f32::from(slider::HEIGHT);
        let (width, height) = match section {
            Section::Details => self.details_size(&measure, presenter::MAX_WIDTH - inline, cx),
            Section::ColorSettings => (
                metrics::COLOR_CONTROLS_WIDTH,
                3.0 * (f32::from(TEXT_LINE + slider::HEADER_GAP) + slider_height)
                    + 2.0 * metrics::GAP,
            ),
            Section::Size => (metrics::PALETTE_SIZE, slider_height),
            Section::Case => {
                let options = case_options();
                let rows = options.len() as f32;
                let width = options.into_iter().fold(0.0_f32, |width, (_, label)| {
                    width.max(measure.button(label, false))
                });
                (width, rows * metrics::BUTTON_HEIGHT)
            }
            Section::Code => (metrics::CODE_WIDTH, f32::from(tokens::CODE_HEIGHT)),
            Section::Color(_) => (
                color_picker::WIDTH,
                color_picker::HEIGHT + metrics::BUTTON_HEIGHT,
            ),
        };
        (
            (width + inline).clamp(presenter::MIN_WIDTH, presenter::MAX_WIDTH),
            (height + block).clamp(presenter::MIN_HEIGHT, presenter::MAX_HEIGHT),
        )
    }

    fn match_width(&self, measure: &Measure<'_>) -> f32 {
        let selected = MATCH_KINDS
            .iter()
            .zip(match_labels())
            .find(|(kind, _)| **kind == self.match_kind)
            .map_or_default(|(_, label)| label);
        COMBO_CHROME + measure.width(selected, SETTINGS.body_size)
    }

    fn details_size(&self, measure: &Measure<'_>, max: f32, cx: &App) -> (f32, f32) {
        let field = |input: &Entity<TextInput>| {
            let text = SharedString::from(input.read(cx).value().to_owned());
            let chrome =
                f32::from(text_box::PADDING_LEFT + text_box::PADDING_RIGHT) + 2.0 + CARET_ROOM;
            (chrome + measure.width(text, text_box::TEXT_SIZE)).max(FIELD_MIN_WIDTH)
        };
        let header = |label| measure.width(label, text_box::HEADER_SIZE);
        let width = [
            field(&self.name),
            field(&self.pattern),
            header(t!("boost-name")),
            header(t!("boost-site-or-url-pattern")),
            header(t!("boost-match")),
            self.match_width(measure),
            measure.button(t!("boost-save"), false),
            measure.button(t!("boost-delete-boost"), true),
        ]
        .into_iter()
        .fold(0.0_f32, f32::max);
        let error = self
            .details_error
            .then(|| t!("boost-enter-aname-and-avalid-site-or-url-pattern"));
        let width = error
            .clone()
            .map_or(width, |text| {
                width.max(measure.width(text, tokens::LABEL_SIZE))
            })
            .min(max);
        let gap = metrics::GAP / 2.0;
        let row = f32::from(TEXT_LINE + text_box::HEADER_GAP + text_box::MIN_HEIGHT);
        let error = error.map_or(0.0, |text| {
            let (_, rows) = measure.extent(text, tokens::LABEL_SIZE, Some(width));
            rows as f32 * f32::from(tokens::LABEL_LINE) + gap
        });
        (
            width,
            3.0 * row + 2.0 * metrics::BUTTON_HEIGHT + 4.0 * gap + error,
        )
    }

    /// Fits an open details flyout to its text, as the native one resizes.
    pub(super) fn refit_details(&self, window: &Window, cx: &mut Context<Self>) {
        if self.section == Some(Section::Details) {
            let size = self.section_size(Section::Details, window, cx);
            self.flyout.resize(size, cx);
        }
    }

    pub(super) fn render_section(
        &self,
        section: Section,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let palette = colors(theme);
        let look = ButtonLook::flyout(&palette, theme);
        let content = match section {
            Section::Details => self.details(look, window, cx),
            Section::ColorSettings => self.color_settings(cx),
            Section::Size => self.size_section(cx),
            Section::Case => self.case_section(look, window, cx),
            Section::Code => field::text_box(&self.css, None, Some(tokens::CODE_HEIGHT), theme),
            Section::Color(role) => self.color_section(role, look, window, cx),
        };
        div()
            .id("boost-flyout")
            .track_focus(&self.flyout_root)
            .on_key_down(super::super::focus::navigate)
            .on_any_mouse_down(|_, _, cx| crate::chrome::tooltip::tooltip_dismiss(cx))
            .size_full()
            .px(presenter::PADDING_X)
            .pt(presenter::PADDING_TOP)
            .pb(presenter::PADDING_BOTTOM)
            .font_family(theme.typography.family.clone())
            .line_height(TEXT_LINE)
            .text_color(palette.text)
            .child(content)
            .into_any_element()
    }

    /// One slider over a draft value, under its header when it has one.
    fn slider(
        &self,
        id: &'static str,
        label: SharedString,
        value: f32,
        range: [f32; 3],
        edit: impl Fn(&mut BoostDraft, f32) + 'static,
        cx: &Context<Self>,
    ) -> NativeSlider {
        let this = cx.weak_entity();
        let [min, max, step] = range;
        NativeSlider::new(id, label, value, self.stops.handle(id, cx))
            .range(min, max, step)
            .on_change(move |value, window, cx| {
                drop(this.update(cx, |view, cx| {
                    view.mutate(|draft| edit(draft, value), window, cx);
                }));
            })
    }

    fn details(&self, look: ButtonLook, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let this = cx.weak_entity();
        let focus = self.stops.handle("boost-match", cx);
        let measure = Measure { theme, window };
        let matches = ComboBox::new(
            "boost-match",
            t!("boost-match"),
            match_labels()
                .into_iter()
                .map(ComboBoxItem::option)
                .collect(),
        )
        .width(px(self.match_width(&measure)))
        .focus_handle(focus.clone())
        .selected(MATCH_KINDS.iter().position(|kind| *kind == self.match_kind))
        .on_select(move |index, window, cx| {
            if let Some(kind) = MATCH_KINDS.get(index).copied() {
                drop(this.update(cx, |view, cx| {
                    view.match_kind = kind;
                    view.refit_details(window, cx);
                    cx.notify();
                }));
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP / 2.0))
            .child(field::text_box(
                &self.name,
                Some(t!("boost-name")),
                None,
                theme,
            ))
            .child(field::text_box(
                &self.pattern,
                Some(t!("boost-site-or-url-pattern")),
                None,
                theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_start()
                    .gap(text_box::HEADER_GAP)
                    .child(
                        div()
                            .text_size(text_box::HEADER_SIZE)
                            .child(t!("boost-match")),
                    )
                    .child(div().relative().child(matches).when(
                        keyboard_focused(&focus, window),
                        |field| {
                            field.child(FocusRing::new(
                                theme.corner(|corners| corners.field, text_box::RADIUS),
                            ))
                        },
                    )),
            )
            .when(self.details_error, |card| {
                card.child(
                    div()
                        .flex_none()
                        .text_size(tokens::LABEL_SIZE)
                        .line_height(tokens::LABEL_LINE)
                        .child(t!("boost-enter-aname-and-avalid-site-or-url-pattern")),
                )
            })
            .child(
                self.action(
                    Action::labelled("boost-save", t!("boost-save"), None),
                    look,
                    window,
                    cx,
                )
                .on_click(cx.listener(|editor, _, window, cx| editor.save_details(window, cx))),
            )
            .child(
                self.action(
                    Action::labelled(
                        "boost-delete",
                        t!("boost-delete-boost"),
                        Some(IconRole::Delete),
                    ),
                    look,
                    window,
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.dispatch(BoostEdit::Remove, cx))),
            )
            .into_any_element()
    }

    /// Contrast, brightness and saturation. Each also fixes the palette's
    /// current hue state into the draft (`BoostEditor::ColorSettings`).
    fn color_settings(&self, cx: &Context<Self>) -> AnyElement {
        use metrics::{CONTRAST_MAX, CONTRAST_MIN};
        let value = &self.draft;
        let palette = self.palette.state();
        let keep = move |draft: &mut BoostDraft| {
            draft.color_enabled = true;
            draft.appearance = BoostAppearance::Site;
            draft.palette_hue = palette.hue;
            draft.palette_distance = palette.saturation;
            draft.secondary_rotation = palette.secondary_delta;
            draft.palette_set = true;
        };
        let row = |label: SharedString, control: NativeSlider| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(slider::HEADER_GAP)
                .child(div().text_size(text_box::HEADER_SIZE).child(label))
                .child(control)
        };
        let unit = [0.0, 1.0, tokens::COLOR_STEP];
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .child(row(
                t!("boost-contrast"),
                self.slider(
                    "boost-contrast",
                    t!("boost-contrast"),
                    value.contrast,
                    [CONTRAST_MIN, CONTRAST_MAX, tokens::COLOR_STEP],
                    move |draft, value| {
                        draft.contrast = value;
                        keep(draft);
                    },
                    cx,
                ),
            ))
            .child(row(
                t!("boost-brightness"),
                self.slider(
                    "boost-brightness",
                    t!("boost-brightness"),
                    value.brightness,
                    unit,
                    move |draft, value| {
                        draft.brightness = value;
                        keep(draft);
                    },
                    cx,
                ),
            ))
            .child(row(
                t!("boost-original-saturation"),
                self.slider(
                    "boost-saturation",
                    t!("boost-original-saturation"),
                    value.saturation,
                    unit,
                    move |draft, value| {
                        draft.saturation = value;
                        keep(draft);
                    },
                    cx,
                ),
            ))
            .into_any_element()
    }

    fn size_section(&self, cx: &Context<Self>) -> AnyElement {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a value inside the size range"
        )]
        let edit = |draft: &mut BoostDraft, value: f32| draft.size = value.round() as u32;
        self.slider(
            "boost-text-size",
            t!("boost-text-size-percent"),
            self.draft.size as f32,
            [tokens::SIZE_MIN, tokens::SIZE_MAX, tokens::SIZE_STEP],
            edit,
            cx,
        )
        .into_any_element()
    }

    fn case_section(&self, look: ButtonLook, window: &Window, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .children(
                case_options()
                    .into_iter()
                    .enumerate()
                    .map(|(index, (case, label))| {
                        self.action(
                            Action::labelled(("boost-case-option", index), label, None),
                            look,
                            window,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |editor, _, window, cx| {
                                editor.close_child(cx);
                                editor.mutate(|draft| draft.letter_case = case, window, cx);
                            },
                        ))
                    }),
            )
            .into_any_element()
    }

    /// The colour picker for one knob, and the button that clears its colour
    /// (`BoostEditor::Colors`).
    fn color_section(
        &self,
        role: ColorRole,
        look: ButtonLook,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .children(self.picker.clone())
            .child(
                self.action(
                    Action::labelled("boost-use-site-color", t!("boost-use-site-color"), None),
                    look,
                    window,
                    cx,
                )
                .on_click(cx.listener(move |editor, _, window, cx| {
                    editor.close_child(cx);
                    editor.mutate(
                        |draft| *role.color_mut(draft) = kr_core::core::color::Color::default(),
                        window,
                        cx,
                    );
                })),
            )
            .into_any_element()
    }
}
