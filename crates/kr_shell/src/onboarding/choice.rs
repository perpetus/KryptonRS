//! Choice cards and the radio and check marks in them
//! (`MakeOnboardingChoice` in `onboarding_style.cpp`, with WinUI's own
//! `RadioButton` and `CheckBox` templates).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Div, KeyDownEvent, ObjectFit, Pixels, Rgba, Role, SharedString, div,
    img, px, svg,
};
use kr_core::presentation::onboarding::icons::OnboardingImage;
use kr_ui::{
    ActiveTheme as _, Appearance, FocusRing, IconRole, IconView, OnboardingArtwork,
    assets::onboarding_artwork, color::argb, tokens::settings::ONBOARDING,
};

use super::{
    controls::{Control, probe},
    style::{GAP, HALF_GAP, OnboardingStyle, rem},
    ui::{Ui, grown},
};

/// WinUI's `RadioButton` and `CheckBox` measures.
const MARK: Pixels = px(20.0);
const ROW: Pixels = px(32.0);
const DOT: Pixels = px(12.0);
const DOT_HOVERED: Pixels = px(14.0);
const CHECK: Pixels = px(12.0);
const CHECK_RADIUS: Pixels = px(4.0);
const CHECK_GAP: Pixels = px(8.0);
const DISABLED_OPACITY: f32 = 0.4;

/// The icon tile's side: the icon with half a gap around it.
pub(super) const TILE: Pixels = px(26.0 + 14.0);

pub(super) struct ChoiceSpec {
    pub control: Control,
    /// The group in reading order; arrow keys move through it.
    pub group: Rc<[Control]>,
    /// The group's chosen control.
    pub chosen: Option<Control>,
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub icon: Option<AnyElement>,
    pub illustration: Option<AnyElement>,
    pub compact: bool,
    pub enabled: bool,
}

/// The colours WinUI gives an unselected mark and what it draws on an accent.
struct MarkColors {
    rest: Rgba,
    on_accent: Rgba,
}

fn mark_colors(style: &OnboardingStyle) -> MarkColors {
    if style.high_contrast {
        return MarkColors {
            rest: style.card,
            on_accent: style.on_accent,
        };
    }
    match style.appearance {
        Appearance::Light => MarkColors {
            rest: argb(0x0600_0000),
            on_accent: argb(0xFFFF_FFFF),
        },
        Appearance::Dark => MarkColors {
            rest: argb(0x1900_0000),
            on_accent: argb(0xFF00_0000),
        },
    }
}

fn radio_mark(style: &OnboardingStyle, selected: bool, hovered: bool, enabled: bool) -> Div {
    let colors = mark_colors(style);
    let (fill, stroke) = if selected {
        (style.accent, style.accent)
    } else {
        (colors.rest, style.radio)
    };
    let dot = if hovered && enabled { DOT_HOVERED } else { DOT };
    // The mark keeps to the first line, as in WinUI's template.
    div()
        .flex_none()
        .h(ROW)
        .flex()
        .items_center()
        .when(!enabled, |mark| mark.opacity(DISABLED_OPACITY))
        .child(
            div()
                .size(MARK)
                .rounded_full()
                .border_1()
                .border_color(stroke)
                .bg(fill)
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |mark| {
                    mark.child(div().size(dot).rounded_full().bg(colors.on_accent))
                }),
        )
}

impl Ui<'_, '_> {
    /// A radio button drawn as a card.
    pub(super) fn choice(&mut self, spec: ChoiceSpec) -> AnyElement {
        let ChoiceSpec {
            control,
            group,
            chosen,
            label,
            detail,
            icon,
            illustration,
            compact,
            enabled,
        } = spec;
        let selected = chosen == Some(control);
        let drawn = self.draw(control);
        let ring = enabled && self.ringed(&drawn);
        let style = self.style;
        let theme = self.cx.theme();
        let radius = theme.corner(|corners| corners.card, ONBOARDING.option_radius);
        let (block, inline) = if compact {
            (HALF_GAP, HALF_GAP)
        } else {
            (
                rem(ONBOARDING.option_padding_block_rem) / 2.0,
                rem(ONBOARDING.option_padding_inline_rem) / 2.0,
            )
        };
        let size = if compact { 1.0 } else { ONBOARDING.option_rem };
        let ink = if selected { style.accent } else { style.text };
        let text = div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(self.aligned(style.label(size, ink, label.clone())))
            .children(detail.map(|detail| self.aligned(style.words(1.0, style.secondary, detail))));
        let line = match icon {
            Some(icon) => self
                .row()
                .items_center()
                .gap(GAP)
                .child(icon)
                .child(text.flex_1()),
            None => text,
        };
        // A group is one tab stop: its selection, or its first choice.
        let stop = enabled && chosen.as_ref().or_else(|| group.first()) == Some(&control);
        let right_to_left = self.right_to_left;
        let keys = Rc::clone(&group);
        let card = div()
            .id(control.id())
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .track_focus(&drawn.focus.tab_stop(stop))
            .relative()
            .occlude()
            .w_full()
            .rounded(radius)
            .border_1()
            .border_color(if selected { style.accent } else { style.border })
            .bg(style.card)
            .px(inline)
            .py(block)
            .on_hover(self.hover(control))
            .when(enabled, |card| {
                card.on_click(self.cx.listener(move |view, event, _, cx| {
                    // Enter continues instead, and Space is handled below.
                    if !matches!(event, ClickEvent::Keyboard(_)) {
                        view.activate(control, cx);
                    }
                }))
                .on_key_down(self.cx.listener(
                    move |view, event: &KeyDownEvent, window, cx| {
                        let (back, forward) = if right_to_left {
                            ("right", "left")
                        } else {
                            ("left", "right")
                        };
                        let key = event.keystroke.key.as_str();
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let step = if key == "space" {
                            Some(control)
                        } else if key == back || key == "up" {
                            neighbor(&keys, control, true)
                        } else if key == forward || key == "down" {
                            neighbor(&keys, control, false)
                        } else {
                            return;
                        };
                        cx.stop_propagation();
                        if let Some(chosen) = step {
                            view.focus_control(chosen, window, cx);
                            view.activate(chosen, cx);
                        }
                    },
                ))
            })
            .child(
                self.row()
                    .gap(HALF_GAP)
                    .child(radio_mark(style, selected, drawn.hovered, enabled))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h(ROW)
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(HALF_GAP)
                            .children(illustration)
                            .child(line),
                    ),
            )
            .child(probe(drawn.bounds))
            .when(ring, |card| card.child(FocusRing::new(radius)));
        grown(card, drawn.hover, ONBOARDING.card_scale)
    }

    /// A check box with its label.
    pub(super) fn check(
        &mut self,
        control: Control,
        label: SharedString,
        checked: bool,
        enabled: bool,
    ) -> AnyElement {
        let drawn = self.draw(control);
        let ring = enabled && self.ringed(&drawn);
        let style = self.style;
        let colors = mark_colors(style);
        let radius = self
            .cx
            .theme()
            .corner(|corners| corners.small, CHECK_RADIUS);
        let mark = div()
            .flex_none()
            .size(MARK)
            .rounded(radius)
            .border_1()
            .border_color(if checked { style.accent } else { style.radio })
            .bg(if checked { style.accent } else { colors.rest })
            .flex()
            .items_center()
            .justify_center()
            .when(checked, |mark| {
                mark.child(
                    IconView::new(IconRole::Check)
                        .size(CHECK)
                        .color(colors.on_accent),
                )
            });
        self.row()
            .id(control.id())
            .role(Role::CheckBox)
            .aria_label(label.clone())
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .track_focus(&drawn.focus.tab_stop(enabled))
            .relative()
            .occlude()
            .min_h(ROW)
            .items_center()
            .gap(CHECK_GAP)
            .when(!enabled, |row| row.opacity(DISABLED_OPACITY))
            .when(enabled, |row| {
                row.on_click(self.cx.listener(move |view, event, _, cx| {
                    if !matches!(event, ClickEvent::Keyboard(_)) {
                        view.activate(control, cx);
                    }
                }))
                .on_key_down(self.cx.listener(
                    move |view, event: &KeyDownEvent, _, cx| {
                        let plain = !event.keystroke.modifiers.modified();
                        if plain && event.keystroke.key == "space" {
                            cx.stop_propagation();
                            view.activate(control, cx);
                        }
                    },
                ))
            })
            .child(mark)
            .child(self.style.words(1.0, style.text, label))
            .child(probe(drawn.bounds))
            .when(ring, |row| row.child(FocusRing::new(radius)))
            .into_any_element()
    }

    /// An import source's or search engine's icon on its tile.
    pub(super) fn tile(&self, image: OnboardingImage) -> AnyElement {
        let style = self.style;
        let size = ONBOARDING.icon_size;
        let icon = image
            .resolve(
                |id| {
                    let image = self.session.resolve_image(id)?;
                    Some(
                        img(image)
                            .size(size)
                            .object_fit(ObjectFit::Contain)
                            .into_any_element(),
                    )
                },
                |id| {
                    onboarding_artwork(id.manifest_id())
                        .map(|artwork| bundled(artwork, size, style))
                },
            )
            .unwrap_or_else(|| {
                IconView::new(IconRole::Globe)
                    .size(size)
                    .color(style.text)
                    .into_any_element()
            });
        div()
            .flex_none()
            .size(TILE)
            .rounded(
                self.cx
                    .theme()
                    .corner(|corners| corners.tile, ONBOARDING.icon_radius),
            )
            .bg(style.tile)
            .flex()
            .items_center()
            .justify_center()
            .child(icon)
            .into_any_element()
    }
}

/// Artwork shipped with the browser, tinted when it is a plain outline.
fn bundled(
    artwork: &'static OnboardingArtwork,
    size: Pixels,
    style: &OnboardingStyle,
) -> AnyElement {
    let file = match style.appearance {
        Appearance::Dark => artwork.dark_file.unwrap_or(artwork.file),
        Appearance::Light => artwork.file,
    };
    let path = SharedString::from(format!("icons/{file}"));
    if artwork.tint {
        svg()
            .path(path)
            .size(size)
            .text_color(style.text)
            .into_any_element()
    } else {
        img(path)
            .size(size)
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    }
}

/// The next or previous choice, wrapping at the ends.
fn neighbor(group: &[Control], from: Control, back: bool) -> Option<Control> {
    let index = group.iter().position(|control| *control == from)?;
    let next = if back {
        index.checked_sub(1).unwrap_or(group.len() - 1)
    } else {
        (index + 1) % group.len()
    };
    group.get(next).copied()
}
