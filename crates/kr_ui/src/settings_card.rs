//! Windows 11 Settings section headings, cards, rows, and expanders
//! (matching `settings_style.hpp:74-82` and `settings_appearance.cpp:28-77, 906-924`).

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement,
    RenderOnce, Rgba, Role, SharedString, Window, div,
};

use crate::ActiveTheme as _;
use crate::icon::{IconRole, IconView};
use crate::tokens::motion::curves;
use crate::tokens::settings::SETTINGS;

/// Section container with a heading (`heading_size` SemiBold, indented `row_inset`)
/// followed by one or more cards separated by `heading_gap`.
#[derive(IntoElement)]
pub struct SettingsSectionView {
    heading: SharedString,
    text_color: Rgba,
    children: Vec<AnyElement>,
}

impl SettingsSectionView {
    /// Creates a section with a heading and primary text colour.
    #[must_use]
    pub fn new(heading: impl Into<SharedString>, text_color: Rgba) -> Self {
        Self {
            heading: heading.into(),
            text_color,
            children: Vec::new(),
        }
    }

    /// Appends a card or group element beneath the heading.
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// Appends multiple card or group elements beneath the heading.
    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        self.children.extend(children);
        self
    }
}

impl RenderOnce for SettingsSectionView {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.sizes.settings.heading_gap)
            .child(
                div()
                    .pl(theme.sizes.settings.row_inset)
                    .text_size(theme.settings_font(theme.sizes.settings.heading_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.text_color)
                    .child(self.heading),
            )
            .children(self.children)
    }
}

/// Rounded bordered card grouping related rows with thin `border_width` dividers.
#[derive(IntoElement)]
pub struct SettingsCard {
    surface: Rgba,
    border: Rgba,
    rows: Vec<AnyElement>,
}

impl SettingsCard {
    /// Creates a card styled with Settings palette `surface` and `border` colours.
    #[must_use]
    pub const fn new(surface: Rgba, border: Rgba) -> Self {
        Self {
            surface,
            border,
            rows: Vec::new(),
        }
    }

    /// Appends a row element. Dividers are inserted between consecutive rows.
    #[must_use]
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// Appends multiple visible row elements.
    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = AnyElement>) -> Self {
        self.rows.extend(rows);
        self
    }
}

impl RenderOnce for SettingsCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let border = self.border;
        let mut container = div()
            .w_full()
            .rounded(
                cx.theme()
                    .resolve_radius(cx.theme().sizes.settings.card_radius),
            )
            .border(SETTINGS.border_width)
            .border_color(border)
            .bg(self.surface)
            .flex()
            .flex_col();
        for (idx, row) in self.rows.into_iter().enumerate() {
            container = container.child(
                div()
                    .w_full()
                    .when(idx > 0, |el| {
                        el.border_t(SETTINGS.border_width).border_color(border)
                    })
                    .child(row),
            );
        }
        container
    }
}

/// Standard two-column Settings row: label + optional description/state on the
/// left, control on the right. Stacks vertically when `stacked` is true.
#[derive(IntoElement)]
pub struct SettingsRow {
    label: SharedString,
    /// A symbol before the label and the font that has it.
    glyph: Option<(SharedString, SharedString)>,
    leading: Option<AnyElement>,
    description: Option<SharedString>,
    extra_description: Option<SharedString>,
    state: Option<SharedString>,
    text_color: Rgba,
    secondary_color: Rgba,
    indented: bool,
    stacked: bool,
    control: Option<AnyElement>,
}

impl SettingsRow {
    /// Creates a row with `label` and explicit Settings ink colours.
    #[must_use]
    pub fn new(label: impl Into<SharedString>, text_color: Rgba, secondary_color: Rgba) -> Self {
        Self {
            label: label.into(),
            glyph: None,
            leading: None,
            description: None,
            extra_description: None,
            state: None,
            text_color,
            secondary_color,
            indented: false,
            stacked: false,
            control: None,
        }
    }

    /// Shows a symbol before the label, in the font `family`. The label's own
    /// font has no icon symbols and draws an empty box for them.
    #[must_use]
    pub fn glyph(mut self, glyph: impl Into<SharedString>, family: SharedString) -> Self {
        let glyph: SharedString = glyph.into();
        self.glyph = (!glyph.is_empty()).then_some((glyph, family));
        self
    }

    /// Puts a picture before the label and its help text.
    #[must_use]
    pub fn leading(mut self, picture: impl IntoElement) -> Self {
        self.leading = Some(picture.into_any_element());
        self
    }

    /// Sets the secondary help line beneath the label.
    #[must_use]
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        let s: SharedString = text.into();
        if !s.is_empty() {
            self.description = Some(s);
        }
        self
    }

    /// Optional extra secondary line (used when frameless mode adds a note).
    #[must_use]
    pub fn extra_description(mut self, text: impl Into<SharedString>) -> Self {
        let s: SharedString = text.into();
        if !s.is_empty() {
            self.extra_description = Some(s);
        }
        self
    }

    /// Sets the transient status line ("Managed by your organization", "Applying change…").
    #[must_use]
    pub fn state(mut self, text: impl Into<SharedString>) -> Self {
        let s: SharedString = text.into();
        if !s.is_empty() {
            self.state = Some(s);
        }
        self
    }

    /// Indents the row by one extra `row_inset` for dependent settings.
    #[must_use]
    pub const fn indented(mut self, indented: bool) -> Self {
        self.indented = indented;
        self
    }

    /// Places the control below the label block in narrow windows.
    #[must_use]
    pub const fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// Attaches the right-side (or stacked bottom) control element.
    #[must_use]
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
}

impl RenderOnce for SettingsRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let left_pad = if self.indented {
            theme.sizes.settings.row_inset * 2.0
        } else {
            theme.sizes.settings.row_inset
        };
        let label_block = div()
            .flex_1()
            .min_w_0()
            .max_w(SETTINGS.label_max_width)
            .flex()
            .flex_col()
            .justify_center()
            .gap(SETTINGS.label_gap)
            .child(
                div()
                    .text_size(theme.settings_font(SETTINGS.body_size))
                    .text_color(self.text_color)
                    .when_some(self.glyph, |el, (glyph, family)| {
                        el.flex().items_center().gap(SETTINGS.row_gap).child(
                            div()
                                .flex_none()
                                .font_family(family)
                                .text_size(theme.spacing.icon_size)
                                .child(glyph),
                        )
                    })
                    .child(self.label),
            )
            .when_some(self.description, |el, desc| {
                el.child(
                    div()
                        .text_size(theme.settings_font(SETTINGS.description_size))
                        .text_color(self.secondary_color)
                        .child(desc),
                )
            })
            .when_some(self.extra_description, |el, desc| {
                el.child(
                    div()
                        .text_size(theme.settings_font(SETTINGS.description_size))
                        .text_color(self.secondary_color)
                        .child(desc),
                )
            })
            .when_some(self.state, |el, state| {
                el.child(
                    div()
                        .text_size(theme.settings_font(SETTINGS.description_size))
                        .text_color(self.secondary_color)
                        .child(state),
                )
            });

        div()
            .w_full()
            .min_h(theme.sizes.settings.row_min_height)
            .pl(left_pad)
            .pr(theme.sizes.settings.row_inset)
            .py(theme.sizes.settings.row_padding)
            .flex()
            .when(self.stacked, |el| {
                el.flex_col().items_start().gap(SETTINGS.row_gap)
            })
            .when(!self.stacked, |el| {
                el.flex_row()
                    .items_center()
                    .justify_between()
                    .gap(SETTINGS.control_gap)
            })
            .child(match self.leading {
                Some(picture) => div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(SETTINGS.control_gap)
                    .child(div().flex_none().child(picture))
                    .child(label_block),
                None => label_block,
            })
            .when_some(self.control, |el, control| {
                el.child(div().flex_none().flex().items_center().child(control))
            })
    }
}

type ExpanderToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Expandable Settings row revealing dependent child rows below its header.
#[derive(IntoElement)]
pub struct SettingsExpander {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    expanded: bool,
    surface: Rgba,
    border: Rgba,
    text_color: Rgba,
    secondary_color: Rgba,
    on_toggle: Option<ExpanderToggleHandler>,
    body: Vec<AnyElement>,
}

impl SettingsExpander {
    /// Creates an expander with a stable `id`, `label`, and explicit Settings colours.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        expanded: bool,
        surface: Rgba,
        border: Rgba,
        text_color: Rgba,
        secondary_color: Rgba,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            expanded,
            surface,
            border,
            text_color,
            secondary_color,
            on_toggle: None,
            body: Vec::new(),
        }
    }

    /// Sets the header description line.
    #[must_use]
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Invoked with `!expanded` when the header is clicked.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Appends a child row inside the expanded body.
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SettingsExpander {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover_bg = cx.theme().palette.button_hover;
        let expanded = self.expanded;
        let animate = cx.theme().animations_enabled(cx);
        let duration = cx.theme().duration(167.0);
        let body_font = cx.theme().settings_font(SETTINGS.body_size);
        let desc_font = cx.theme().settings_font(SETTINGS.description_size);
        let on_toggle = self.on_toggle;
        let border = self.border;
        let id = self.id;
        let mount_entity = window.use_keyed_state((id.clone(), "expander-mount"), cx, |_, _| {
            Cell::new(expanded)
        });
        let changed_since_mount = mount_entity.read(cx).get() != expanded;
        let icon_angle = if expanded { std::f32::consts::PI } else { 0.0 };
        let chevron = IconView::new(IconRole::ChevronDown)
            .size(gpui::px(14.0))
            .color(self.secondary_color)
            .rotation(gpui::radians(icon_angle));

        let mut container = div()
            .w_full()
            .rounded(
                cx.theme()
                    .resolve_radius(cx.theme().sizes.settings.card_radius),
            )
            .border(SETTINGS.border_width)
            .border_color(border)
            .bg(self.surface)
            .flex()
            .flex_col()
            .child(
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .aria_label(self.label.clone())
                    .w_full()
                    .min_h(cx.theme().sizes.settings.row_min_height)
                    .px(cx.theme().sizes.settings.row_inset)
                    .py(cx.theme().sizes.settings.row_padding)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(SETTINGS.control_gap)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .active(move |s| s.opacity(0.88))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        if let Some(handler) = &on_toggle {
                            handler(!expanded, window, cx);
                        }
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(SETTINGS.label_gap)
                            .child(
                                div()
                                    .text_size(body_font)
                                    .text_color(self.text_color)
                                    .child(self.label),
                            )
                            .when_some(self.description, |el, desc| {
                                el.child(
                                    div()
                                        .text_size(desc_font)
                                        .text_color(self.secondary_color)
                                        .child(desc),
                                )
                            }),
                    )
                    .child(chevron),
            );
        if expanded {
            let mut body_wrap = div().w_full().flex().flex_col();
            for row in self.body {
                body_wrap = body_wrap.child(
                    div()
                        .w_full()
                        .border_t(SETTINGS.border_width)
                        .border_color(border)
                        .child(row),
                );
            }
            if animate && changed_since_mount {
                container = container.child(body_wrap.with_animation(
                    SharedString::from(format!("{id:?}-body-open")),
                    Animation::new(duration).with_easing(curves::ICON_PACK_SWAP.easing()),
                    Styled::opacity,
                ));
            } else {
                container = container.child(body_wrap);
            }
        }
        container
    }
}
