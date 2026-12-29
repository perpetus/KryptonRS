//! Radio cards and segmented choice controls for Settings visual options
//! (ported from `settings_appearance_options.cpp:192-304` and
//! `settings_appearance.cpp:440-481`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, KeyDownEvent, Pixels,
    RenderOnce, Rgba, Role, SharedString, Window, div,
};

use crate::ActiveTheme as _;
use crate::tokens::settings::{APPEARANCE_CONTROLS, SETTINGS};

type SelectHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type SegmentSelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Visual radio card used for layouts, icon packs, and corner styles.
#[derive(IntoElement)]
pub struct RadioCard {
    id: ElementId,
    label: SharedString,
    selected: bool,
    enabled: bool,
    radius: Pixels,
    border_width: Pixels,
    height: Option<Pixels>,
    max_width: Option<Pixels>,
    padding: Option<Pixels>,
    surface_color: Option<Rgba>,
    border_color: Option<Rgba>,
    selected_border_color: Option<Rgba>,
    text_color: Option<Rgba>,
    secondary_color: Option<Rgba>,
    preview: Option<AnyElement>,
    on_select: Option<SelectHandler>,
}

impl RadioCard {
    /// Creates a radio card with a stable `id`, `label`, and `selected` flag.
    #[must_use]
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected,
            enabled: true,
            radius: APPEARANCE_CONTROLS.card_radius,
            border_width: APPEARANCE_CONTROLS.card_outline,
            height: Some(APPEARANCE_CONTROLS.card_height),
            max_width: None,
            padding: None,
            surface_color: None,
            border_color: None,
            selected_border_color: None,
            text_color: None,
            secondary_color: None,
            preview: None,
            on_select: None,
        }
    }

    /// Sets the visual preview element shown above the label.
    #[must_use]
    pub fn preview(mut self, preview: impl IntoElement) -> Self {
        self.preview = Some(preview.into_any_element());
        self
    }

    /// Enables or disables selection.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Overrides the corner radius.
    #[must_use]
    pub const fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// Overrides the border thickness.
    #[must_use]
    pub const fn border_width(mut self, width: Pixels) -> Self {
        self.border_width = width;
        self
    }

    /// Overrides or clears the fixed card height.
    #[must_use]
    pub const fn height(mut self, height: Option<Pixels>) -> Self {
        self.height = height;
        self
    }

    /// Constrains the card maximum width.
    #[must_use]
    pub const fn max_width(mut self, width: Pixels) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Sets uniform inner padding.
    #[must_use]
    pub const fn padding(mut self, padding: Pixels) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Overrides the card background fill.
    #[must_use]
    pub const fn surface_color(mut self, color: Rgba) -> Self {
        self.surface_color = Some(color);
        self
    }

    /// Overrides the unselected border colour.
    #[must_use]
    pub const fn border_color(mut self, color: Rgba) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Overrides the selected border colour.
    #[must_use]
    pub const fn selected_border_color(mut self, color: Rgba) -> Self {
        self.selected_border_color = Some(color);
        self
    }

    /// Overrides the selected text colour.
    #[must_use]
    pub const fn text_color(mut self, color: Rgba) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Overrides the unselected text colour.
    #[must_use]
    pub const fn secondary_color(mut self, color: Rgba) -> Self {
        self.secondary_color = Some(color);
        self
    }

    /// Called when the user clicks or presses Space/Enter on the card.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RadioCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let surface = self.surface_color.unwrap_or(theme.palette.overlay);
        let border = if self.selected {
            self.selected_border_color.unwrap_or(theme.palette.text)
        } else {
            self.border_color.unwrap_or(theme.palette.overlay_border)
        };
        let ink = if self.selected {
            self.text_color.unwrap_or(theme.palette.text)
        } else {
            self.secondary_color.unwrap_or(theme.palette.text_muted)
        };
        let hover_bg = theme.palette.button_hover;

        let enabled = self.enabled;
        // A card without a fixed height grows with its label and lines its
        // preview up with the cards beside it.
        let grows = self.height.is_none();
        let on_click = self.on_select.clone();
        let on_key = self.on_select;

        div()
            .id(self.id)
            .role(Role::RadioButton)
            .aria_label(self.label.clone())
            .flex_1()
            .min_w_0()
            .when_some(self.height, Styled::h)
            .when_some(self.max_width, Styled::max_w)
            .when_some(self.padding, Styled::p)
            .rounded(theme.corner(|corners| corners.card, self.radius))
            .border(self.border_width)
            .border_color(border)
            .bg(surface)
            .flex()
            .flex_col()
            .items_center()
            .when(!grows, Styled::justify_center)
            .gap(APPEARANCE_CONTROLS.card_gap)
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .active(move |s| s.opacity(0.86))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        if let Some(handler) = &on_click {
                            handler(window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            if let Some(handler) = &on_key {
                                handler(window, cx);
                            }
                        }
                    })
            })
            .when_some(self.preview, ParentElement::child)
            .child(
                div()
                    .max_w_full()
                    .when_else(grows, Styled::text_center, |label| {
                        label.overflow_hidden().text_ellipsis()
                    })
                    .text_size(theme.settings_font(SETTINGS.body_size))
                    .font_weight(if self.selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(ink)
                    .child(self.label),
            )
    }
}

/// Horizontal segmented choice control (`RowHeight`, `ReduceMotion`, `AnimationSpeed`
/// in `settings_appearance_options.cpp:107-137`).
#[derive(IntoElement)]
pub struct SegmentedChoice {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    enabled: bool,
    surface_color: Option<Rgba>,
    border_color: Option<Rgba>,
    selected_fill_color: Option<Rgba>,
    text_color: Option<Rgba>,
    secondary_color: Option<Rgba>,
    on_select: Option<SegmentSelectHandler>,
}

impl SegmentedChoice {
    /// Creates a segmented control with `options` and the active `selected` index.
    #[must_use]
    pub fn new(id: impl Into<ElementId>, options: Vec<SharedString>, selected: usize) -> Self {
        Self {
            id: id.into(),
            options,
            selected,
            enabled: true,
            surface_color: None,
            border_color: None,
            selected_fill_color: None,
            text_color: None,
            secondary_color: None,
            on_select: None,
        }
    }

    /// Enables or disables interaction.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Overrides the container surface fill.
    #[must_use]
    pub const fn surface_color(mut self, color: Rgba) -> Self {
        self.surface_color = Some(color);
        self
    }

    /// Overrides the outer border colour.
    #[must_use]
    pub const fn border_color(mut self, color: Rgba) -> Self {
        self.border_color = Some(color);
        self
    }

    /// Overrides the active segment fill colour.
    #[must_use]
    pub const fn selected_fill_color(mut self, color: Rgba) -> Self {
        self.selected_fill_color = Some(color);
        self
    }

    /// Overrides the active segment text colour.
    #[must_use]
    pub const fn text_color(mut self, color: Rgba) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Overrides the inactive segment text colour.
    #[must_use]
    pub const fn secondary_color(mut self, color: Rgba) -> Self {
        self.secondary_color = Some(color);
        self
    }

    /// Called with the selected visual segment index.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SegmentedChoice {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let surface = self.surface_color.unwrap_or(theme.palette.overlay);
        let border = self.border_color.unwrap_or(theme.palette.overlay_border);
        let active_fill = self.selected_fill_color.unwrap_or(border);
        let text = self.text_color.unwrap_or(theme.palette.text);
        let secondary = self.secondary_color.unwrap_or(theme.palette.text_muted);
        let hover_bg = theme.palette.button_hover;
        let look = theme.look.style().zip(theme.look_colors());
        let (_, active_outline) = theme.row_selection();

        let enabled = self.enabled;
        let selected = self.selected;
        let count = self.options.len();
        let on_select = self.on_select.clone();
        let on_key = self.on_select;
        let id_prefix = format!("{:?}", self.id);

        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .flex_none()
            .flex()
            .items_center()
            .map(|el| match look {
                Some((style, colors)) => el
                    .h(style.segments.height)
                    .p(style.segments.inset)
                    .gap(style.segments.gap)
                    .rounded(theme.resolve_radius(style.segments.radius))
                    .bg(colors.groove),
                None => el
                    .rounded(theme.resolve_radius(APPEARANCE_CONTROLS.segmented_radius))
                    .border(SETTINGS.border_width)
                    .border_color(border)
                    .bg(surface)
                    .overflow_hidden(),
            })
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled && count > 0, |el| {
                el.on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let prev = matches!(event.keystroke.key.as_str(), "left" | "up");
                    let next = matches!(event.keystroke.key.as_str(), "right" | "down");
                    if !prev && !next {
                        return;
                    }
                    cx.stop_propagation();
                    let next_idx = (selected + if prev { count - 1 } else { 1 }) % count;
                    if let Some(handler) = &on_key {
                        handler(next_idx, window, cx);
                    }
                })
            })
            .children(self.options.into_iter().enumerate().map(|(idx, label)| {
                let active = idx == selected;
                let on_click = on_select.clone();
                div()
                    .id(SharedString::from(format!("{id_prefix}-seg-{idx}")))
                    .role(Role::RadioButton)
                    .aria_label(label.clone())
                    .text_size(theme.settings_font(SETTINGS.body_size))
                    .map(|el| match look {
                        Some((style, colors)) => el
                            .h_full()
                            .flex()
                            .items_center()
                            .px(style.segments.padding)
                            .rounded(theme.resolve_radius(style.segments.item_radius))
                            // `text_color` is for the accent, which looks don't fill with.
                            .text_color(theme.settings.foreground)
                            .when(active, |el| match active_outline {
                                Some(outline) => el
                                    .bg(theme.row_selection().0)
                                    .border_1()
                                    .border_color(outline),
                                None => el.bg(colors.segment).shadow_sm(),
                            }),
                        None => el
                            .p(APPEARANCE_CONTROLS.segment_padding)
                            .rounded(theme.resolve_radius(APPEARANCE_CONTROLS.segmented_radius))
                            .bg(if active { active_fill } else { surface })
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { text } else { secondary }),
                    })
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .when(!active, |el| el.hover(move |s| s.bg(hover_bg)))
                            .active(move |s| s.opacity(0.86))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                if let Some(handler) = &on_click {
                                    handler(idx, window, cx);
                                }
                            })
                    })
                    .child(label)
            }))
    }
}
