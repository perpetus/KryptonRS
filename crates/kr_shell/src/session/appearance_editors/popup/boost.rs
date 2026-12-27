//! Boost editor laid out like the native panel (`boost_editor.cpp`): a header
//! with shuffle, the Boost's name and close; the colour palette; the mode,
//! font, typography, Zap, Focus and Code rows; and the Share footer. Dragging
//! the header moves the panel and a click on the name opens its details.
//!
//! Secondary controls open in their own owned flyout.

mod button;
mod flyout;
mod palette;
mod sections;

use std::{
    cell::Cell,
    rc::Rc,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, DispatchPhase, Entity, FocusHandle, Focusable as _, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Rgba,
    SharedString, WeakEntity, Window, canvas, div, px,
};
use kr_core::{
    core::{color::Color, geometry::Point},
    metrics::boost as metrics,
    model::{
        boost::{BOOST_FONTS, BoostAppearance, BoostDraft, BoostEdit, BoostFont, valid_boost},
        routing::RoutingMatch,
    },
    presentation::boost::randomize_boost,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, ColorPicker, FocusRing, IconRole, IconView, TextInput,
    TextInputVariant, Theme, keyboard_focused,
    tokens::boost_editor::{self as tokens, BoostPalette},
};

use crate::ShellSession;

use super::{
    EditorKey,
    focus::{TabStops, keep_space, navigate, tooltip},
};
use button::{Action, ButtonLook};

/// Moves the panel towards an origin in client coordinates; the host clamps
/// it to the client area and publishes the clamped origin.
pub(super) type PlacePanel = Rc<dyn Fn(Point, &mut App)>;

const MATCH_KINDS: [RoutingMatch; 4] = [
    RoutingMatch::Domain,
    RoutingMatch::Contains,
    RoutingMatch::Exact,
    RoutingMatch::Regex,
];

/// The native secondary flyout selected by a panel control.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Details,
    ColorSettings,
    Size,
    Case,
    Code,
    /// A knob's colour picker, which only the keyboard opens: a press on a
    /// knob belongs to the palette.
    Color(ColorRole),
}

/// The colour a palette knob stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorRole {
    Background,
    Foreground,
}

impl ColorRole {
    const fn color_mut(self, draft: &mut BoostDraft) -> &mut Color {
        match self {
            Self::Background => &mut draft.background,
            Self::Foreground => &mut draft.foreground,
        }
    }
}

/// A header press: a drag past the threshold moves the panel; a click on the
/// name opens its details.
#[derive(Clone, Copy)]
struct HeaderDrag {
    /// Pointer in screen coordinates.
    start: gpui::Point<Pixels>,
    last: gpui::Point<Pixels>,
    /// Panel origin in client coordinates when the press began.
    origin: Point,
    title: bool,
    dragged: bool,
}

pub(super) struct BoostEditor {
    session: WeakEntity<ShellSession>,
    key: EditorKey,
    draft: BoostDraft,
    name: Entity<TextInput>,
    pattern: Entity<TextInput>,
    css: Entity<TextInput>,
    /// Match kind chosen in the details, applied on Save.
    match_kind: RoutingMatch,
    details_error: bool,
    section: Option<Section>,
    flyout: flyout::BoostFlyout,
    /// Picker of the open [`Section::Color`].
    picker: Option<Entity<ColorPicker>>,
    stops: TabStops,
    /// Focus of the panel and of its flyout when no control has it.
    root: FocusHandle,
    flyout_root: FocusHandle,
    frame_pending: bool,
    random: u32,
    palette: palette::Palette,
    header: Option<HeaderDrag>,
    panel: Rc<Cell<Point>>,
    place: PlacePanel,
    move_target: Option<Point>,
    move_pending: bool,
}

/// The card fill when no system backdrop draws behind the panel.
pub(super) fn surface_fill(theme: &Theme) -> Rgba {
    colors(theme).background
}

fn colors(theme: &Theme) -> BoostPalette {
    if theme.appearance == Appearance::Dark {
        BoostPalette::DARK
    } else {
        BoostPalette::LIGHT
    }
}

/// Whether a key presses the focused control.
fn activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
        && !event.keystroke.modifiers.modified()
        && !event.is_held
}

impl BoostEditor {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        key: EditorKey,
        panel: Rc<Cell<Point>>,
        place: PlacePanel,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = session.upgrade().map_or_else(BoostDraft::default, |shell| {
            shell.read(cx).store().boost_editor().draft.clone()
        });
        let name = Self::input("boost-name", &draft.name, cx);
        let pattern = Self::input("boost-pattern", &draft.pattern, cx);
        let css = Self::input("boost-code", &draft.css, cx);
        let weak = cx.weak_entity();
        css.update(cx, |input, cx| {
            input.set_multiline_height(tokens::CODE_HEIGHT, cx);
            input.on_change(move |value, window, _| {
                let weak = weak.clone();
                let value = value.to_owned();
                window.on_next_frame(move |window, cx| {
                    drop(weak.update(cx, |editor, cx| {
                        editor.mutate(|draft| draft.css = value, window, cx);
                    }));
                });
            });
        });
        for input in [&name, &pattern] {
            let weak = cx.weak_entity();
            input.update(cx, |input, _| {
                input.on_change(move |_, window, cx| {
                    let weak = weak.clone();
                    window.defer(cx, move |window, cx| {
                        drop(weak.update(cx, |editor, cx| editor.refit_details(window, cx)));
                    });
                });
            });
        }
        for input in [&name, &pattern, &css] {
            // The shared focus record keeps the tab stop.
            drop(input.read(cx).focus_handle(cx).tab_stop(true));
        }
        let entropy = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.subsec_nanos());
        let flyout = flyout::BoostFlyout::new(&session, cx);
        Self {
            session,
            key,
            name,
            pattern,
            css,
            match_kind: draft.match_kind,
            details_error: false,
            section: None,
            flyout,
            picker: None,
            stops: TabStops::default(),
            root: cx.focus_handle(),
            flyout_root: cx.focus_handle(),
            frame_pending: false,
            random: entropy ^ draft.serial,
            palette: palette::Palette::new(&draft),
            draft,
            header: None,
            panel,
            place,
            move_target: None,
            move_pending: false,
        }
    }

    fn input(id: &'static str, value: &str, cx: &mut Context<Self>) -> Entity<TextInput> {
        cx.new(|cx| {
            let mut input = TextInput::new(id, SharedString::default(), cx);
            input.set_variant(TextInputVariant::Bare, cx);
            input.set_value(value, cx);
            input
        })
    }

    /// Sends one preview per frame, as the native editor sends one per edit.
    fn queue(&mut self, window: &Window, cx: &Context<Self>) {
        if self.frame_pending {
            return;
        }
        self.frame_pending = true;
        let weak = cx.weak_entity();
        // `on_next_frame` schedules the frame itself; `request_animation_frame`
        // is render-only and panics in an input handler.
        window.on_next_frame(move |_, cx| {
            drop(weak.update(cx, |view, cx| {
                view.frame_pending = false;
                view.dispatch(BoostEdit::Preview, cx);
                cx.notify();
            }));
        });
    }

    /// Previews the draft. As natively (`BoostEditor::Send`), every edit but
    /// the power switch turns a switched-off Boost back on.
    fn preview(&mut self, enable: bool, window: &Window, cx: &mut Context<Self>) {
        if enable {
            self.draft.enabled = true;
        }
        self.queue(window, cx);
        cx.notify();
    }

    fn mutate(
        &mut self,
        edit: impl FnOnce(&mut BoostDraft),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        edit(&mut self.draft);
        self.preview(true, window, cx);
    }

    fn dispatch(&self, kind: BoostEdit, cx: &mut App) {
        let session = self.session.clone();
        let key = self.key;
        let draft = self.draft.clone();
        cx.defer(move |cx| {
            drop(session.update(cx, |shell, cx| {
                if EditorKey::current(shell) == Some(key) {
                    shell.submit_boost(kind, draft, cx);
                }
            }));
        });
    }

    /// Zap and Focus hand the page to the browser's picker.
    fn pick(&mut self, kind: BoostEdit, cx: &mut Context<Self>) {
        self.draft.enabled = true;
        self.dispatch(kind, cx);
    }

    fn close_editor(&self, cx: &mut App) {
        let session = self.session.clone();
        let key = self.key;
        cx.defer(move |cx| {
            drop(session.update(cx, |shell, cx| key.close(shell, cx)));
        });
    }

    /// Escape on the editor closes and commits it after closing its child.
    pub(super) fn escape(&mut self, cx: &mut Context<Self>) {
        if self.section.is_some() {
            self.close_child(cx);
        } else {
            let serial = self.key.boost_serial();
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: Escape requested close of serial {serial:?}");
            self.close_editor(cx);
        }
    }

    pub(super) fn close_child(&mut self, cx: &mut Context<Self>) {
        self.section = None;
        self.picker = None;
        self.flyout.close(cx);
    }

    /// Focuses Close, as the native panel does when it opens.
    pub(super) fn focus_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.stops.handle("boost-close", cx).focus(window, cx);
    }

    /// Applies a colour picked for one knob (`BoostEditor::Colors`).
    fn pick_color(
        &mut self,
        role: ColorRole,
        [r, g, b]: [u8; 3],
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.mutate(
            |draft| {
                *role.color_mut(draft) = Color::from_argb(u8::MAX, r, g, b);
                draft.palette_set = false;
                draft.auto_theme = false;
                draft.color_enabled = true;
            },
            window,
            cx,
        );
    }

    fn toggle_workspace_colors(&mut self, window: &Window, cx: &mut Context<Self>) {
        let accent = self
            .session
            .upgrade()
            .map(|shell| shell.read(cx).store().window().theme.accent);
        self.mutate(
            |draft| {
                draft.auto_theme = !draft.auto_theme;
                draft.appearance = BoostAppearance::Site;
                draft.color_enabled = true;
                if draft.auto_theme
                    && let Some(accent) = accent
                {
                    draft.accent = accent;
                }
            },
            window,
            cx,
        );
    }

    fn shuffle(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.random = self
            .random
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let entropy = self.random;
        self.mutate(|draft| randomize_boost(draft, entropy), window, cx);
    }

    fn toggle_enabled(&mut self, window: &Window, cx: &mut Context<Self>) {
        let draft = &mut self.draft;
        draft.enabled = !draft.enabled;
        // Turning it back on also restores colours switched off by older builds.
        if draft.enabled
            && (draft.palette_set
                || draft.background.a() != 0
                || draft.foreground.a() != 0
                || draft.auto_theme)
        {
            draft.color_enabled = true;
        }
        self.preview(false, window, cx);
    }

    fn save_details(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mut candidate = self.draft.clone();
        self.name.read(cx).value().clone_into(&mut candidate.name);
        self.pattern
            .read(cx)
            .value()
            .clone_into(&mut candidate.pattern);
        candidate.match_kind = self.match_kind;
        if !valid_boost(&candidate) {
            self.details_error = true;
            self.refit_details(window, cx);
            cx.notify();
            return;
        }
        self.draft = candidate;
        self.details_error = false;
        self.close_child(cx);
        self.preview(true, window, cx);
    }

    fn press_header(
        &mut self,
        event: &MouseDownEvent,
        title: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.palette.cancel();
        let screen = window.bounds().origin + event.position;
        self.header = Some(HeaderDrag {
            start: screen,
            last: screen,
            origin: self.panel.get(),
            title,
            dragged: false,
        });
        cx.stop_propagation();
        cx.notify();
    }

    fn header_to(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.header else {
            return;
        };
        let screen = window.bounds().origin + position;
        if screen == drag.last {
            return;
        }
        drag.last = screen;
        let dx = f32::from(screen.x - drag.start.x);
        let dy = f32::from(screen.y - drag.start.y);
        if !drag.dragged && dx.hypot(dy) < tokens::DRAG_THRESHOLD {
            return;
        }
        drag.dragged = true;
        self.move_target = Some(Point {
            x: drag.origin.x + dx,
            y: drag.origin.y + dy,
        });
        if self.move_pending {
            return;
        }
        self.move_pending = true;
        let weak = cx.weak_entity();
        let place = Rc::clone(&self.place);
        // The popup window is mid-dispatch; it moves once this event ends.
        cx.defer(move |cx| {
            let target = weak
                .update(cx, |view, _| {
                    view.move_pending = false;
                    view.move_target.take()
                })
                .ok()
                .flatten();
            if let Some(target) = target {
                place(target, cx);
            }
        });
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.header = None;
            self.palette.cancel();
            cx.notify();
            return;
        }
        if self.header.is_some() {
            self.header_to(event.position, window, cx);
        } else if self.palette.drag_to(event.position, &mut self.draft) {
            self.preview(true, window, cx);
        }
    }

    fn pointer_released(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        if self.header.is_some() {
            self.header_to(event.position, window, cx);
            let click = self
                .header
                .take()
                .is_some_and(|drag| !drag.dragged && drag.title);
            if click {
                self.toggle_section(Section::Details, window, cx);
            }
        } else if self.palette.dragging() && self.palette.release(event.position, &mut self.draft) {
            self.preview(true, window, cx);
        }
        cx.notify();
    }

    fn fonts(&self, colors: &BoostPalette, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let hover = theme.palette.button_hover;
        let pressed = theme.palette.button_pressed;
        let radius = theme.corner(|corners| corners.button, tokens::RADIUS);
        let (tile, text) = (colors.tile, colors.text);
        let cell = |index: usize, family: &'static str| {
            let aria = if family.is_empty() {
                t!("boost-site-font")
            } else {
                SharedString::new_static(family)
            };
            let focus = self.stops.handle(("boost-font", index), cx);
            div()
                .id(("boost-font", index))
                .track_focus(&focus)
                .on_key_down(keep_space)
                .on_hover(tooltip(
                    &self.session,
                    ("boost-font", index),
                    t!("boost-aa"),
                ))
                .relative()
                .role(gpui::Role::Button)
                .aria_label(aria)
                .occlude()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius)
                .bg(tile)
                .hover(move |cell| cell.bg(hover))
                .active(move |cell| cell.bg(pressed))
                .text_size(tokens::FONT_SIZE)
                .text_color(text)
                .when(!family.is_empty(), |cell| cell.font_family(family))
                .on_click(cx.listener(move |editor, _, window, cx| {
                    if let Some(font) = BoostFont::from_index(index) {
                        editor.mutate(|draft| draft.font = font, window, cx);
                    }
                }))
                .child(t!("boost-aa"))
                .when(keyboard_focused(&focus, window), |cell| {
                    cell.child(FocusRing::new(radius))
                })
        };
        div()
            .flex()
            .flex_col()
            .p(px(metrics::FONT_PANEL_PADDING))
            .rounded(radius)
            .bg(colors.tile)
            .children(BOOST_FONTS.chunks(metrics::FONT_COLUMNS).enumerate().map(
                |(row, families)| {
                    let first = row * metrics::FONT_COLUMNS;
                    div()
                        .flex()
                        .flex_row()
                        .h(px(metrics::FONT_CELL_HEIGHT))
                        .children(
                            families
                                .iter()
                                .enumerate()
                                .map(|(offset, family)| cell(first + offset, family)),
                        )
                },
            ))
            .into_any_element()
    }

    /// While a header or palette press is held, follows the pointer outside
    /// the element, as the native pointer capture does.
    fn tracker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.header.is_none() && !self.palette.dragging() {
            return None;
        }
        let view = cx.entity();
        Some(
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let moves = view.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            moves.update(cx, |this, cx| this.pointer_moved(event, window, cx));
                        }
                    });
                    let ups = view;
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                            ups.update(cx, |this, cx| this.pointer_released(event, window, cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
            .into_any_element(),
        )
    }
}

impl Render for BoostEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.palette.sync(&self.draft);
        let theme = cx.theme();
        let colors = colors(theme);
        let draft = &self.draft;
        let window = &*window;
        let look = ButtonLook::tile(&colors, theme);
        let title_focus = self.stops.handle("boost-title", cx);
        let header_button = |id: &'static str, icon: IconRole, aria: SharedString| {
            self.action(Action::icon(id, icon, aria), look, window, cx)
                .size(tokens::HEADER_BUTTON_SIZE)
                .p_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let header = div()
            .id("boost-header")
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .h(px(metrics::HEADER_HEIGHT))
            .bg(colors.header)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, event, window, cx| {
                    editor.press_header(event, false, window, cx);
                }),
            )
            .child(
                header_button(
                    "boost-shuffle",
                    IconRole::Shuffle,
                    t!("boost-randomize-boost"),
                )
                .on_click(cx.listener(|editor, _, window, cx| editor.shuffle(window, cx))),
            )
            .child(
                div()
                    .id("boost-title")
                    .role(gpui::Role::Button)
                    .aria_label(t!("boost-my-boost"))
                    .track_focus(&title_focus)
                    .on_key_down(cx.listener(|editor, event: &KeyDownEvent, window, cx| {
                        if activates(event) {
                            cx.stop_propagation();
                            editor.toggle_section(Section::Details, window, cx);
                        }
                    }))
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(px(metrics::HEADER_HEIGHT))
                    .p(px(metrics::FONT_PANEL_PADDING))
                    .rounded(theme.corner(|corners| corners.button, tokens::RADIUS))
                    .bg(colors.tile)
                    .relative()
                    .child(self.flyout.probe(Section::Details))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|editor, event, window, cx| {
                            editor.press_header(event, true, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(tokens::ICON_SIZE)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_center()
                            .text_size(tokens::HEADER_SIZE)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.text)
                            .child(SharedString::from(draft.name.clone())),
                    )
                    .child(
                        IconView::new(IconRole::ChevronDown)
                            .size(tokens::ICON_SIZE)
                            .color(colors.text),
                    )
                    .when(keyboard_focused(&title_focus, window), |title| {
                        title.child(FocusRing::new(
                            theme.corner(|corners| corners.button, tokens::RADIUS),
                        ))
                    }),
            )
            .child(
                header_button(
                    "boost-close",
                    IconRole::Close,
                    t!("boost-close-boost-editor"),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.close_editor(cx))),
            );

        let mode = |id: &'static str, icon: IconRole, aria: SharedString, on: bool| {
            self.action(Action::icon(id, icon, aria), look, window, cx)
                .flex_1()
                .min_w_0()
                .p(px(metrics::PADDING / 2.0))
                .opacity(if on { 1.0 } else { tokens::OFF_OPACITY })
        };
        let modes = div()
            .flex()
            .flex_row()
            .gap(px(metrics::GAP / 2.0))
            .child(
                mode(
                    "boost-appearance",
                    IconRole::Color,
                    t!("boost-page-appearance"),
                    draft.invert_colors,
                )
                .on_click(cx.listener(|editor, _, window, cx| {
                    editor.mutate(
                        |draft| draft.invert_colors = !draft.invert_colors,
                        window,
                        cx,
                    );
                })),
            )
            .child(
                mode(
                    "boost-color-settings",
                    IconRole::Options,
                    t!("boost-text-and-accent-colors"),
                    true,
                )
                .relative()
                .child(self.flyout.probe(Section::ColorSettings))
                .on_click(cx.listener(|editor, _, window, cx| {
                    editor.toggle_section(Section::ColorSettings, window, cx);
                })),
            )
            .child(
                mode(
                    "boost-enabled",
                    IconRole::Power,
                    t!("boost-enable-or-disable-boost"),
                    draft.enabled,
                )
                .on_click(cx.listener(|editor, _, window, cx| editor.toggle_enabled(window, cx))),
            );

        let typography = div()
            .flex()
            .flex_row()
            .gap(px(metrics::GAP / 2.0))
            .child(
                self.action(
                    Action::labelled("boost-size", t!("boost-size"), Some(IconRole::TextSize)),
                    look,
                    window,
                    cx,
                )
                .flex_1()
                .min_w_0()
                .p(px(metrics::FONT_PANEL_PADDING))
                .relative()
                .child(self.flyout.probe(Section::Size))
                .on_click(cx.listener(|editor, _, window, cx| {
                    editor.toggle_section(Section::Size, window, cx);
                })),
            )
            .child(
                self.action(
                    Action::labelled("boost-case", t!("boost-case"), Some(IconRole::TextCase)),
                    look,
                    window,
                    cx,
                )
                .flex_1()
                .min_w_0()
                .p(px(metrics::FONT_PANEL_PADDING))
                .relative()
                .child(self.flyout.probe(Section::Case))
                .on_click(cx.listener(|editor, _, window, cx| {
                    editor.toggle_section(Section::Case, window, cx);
                })),
            );

        let body = div()
            .flex()
            .flex_col()
            .gap(px(metrics::GAP))
            .pt(px(metrics::BODY_PADDING_TOP))
            .px(px(metrics::PADDING))
            .pb(px(metrics::PADDING))
            .child(palette::render(self, &colors, window, cx))
            .child(modes)
            .child(self.fonts(&colors, window, cx))
            .child(typography)
            .child(
                self.action(
                    Action::labelled("boost-zap", t!("boost-zap"), Some(IconRole::Flash)),
                    look,
                    window,
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.pick(BoostEdit::Zap, cx))),
            )
            .child(
                self.action(
                    Action::labelled("boost-focus", t!("boost-focus"), Some(IconRole::Target)),
                    look,
                    window,
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.pick(BoostEdit::Focus, cx))),
            )
            .child(
                self.action(
                    Action::labelled("boost-code", t!("boost-code"), Some(IconRole::Code)),
                    look,
                    window,
                    cx,
                )
                .relative()
                .child(self.flyout.probe(Section::Code))
                .on_click(cx.listener(|editor, _, window, cx| {
                    editor.toggle_section(Section::Code, window, cx);
                })),
            );

        let share = ButtonLook {
            fill: colors.accent,
            text: colors.accent_text,
            ..look
        };
        let footer = div()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .h(px(metrics::FOOTER_HEIGHT))
            .p(px(metrics::PADDING))
            .bg(colors.header)
            .child(
                self.action(
                    Action::labelled("boost-share", t!("boost-share"), Some(IconRole::Share)),
                    share,
                    window,
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.dispatch(BoostEdit::Share, cx))),
            );

        div()
            .id("boost-editor")
            .role(gpui::Role::Dialog)
            .aria_label(t!("boost-my-boost"))
            .track_focus(&self.root)
            .on_key_down(navigate)
            .on_any_mouse_down(|_, _, cx| crate::chrome::tooltip::tooltip_dismiss(cx))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font_family(theme.typography.family.clone())
            .text_color(colors.text)
            .child(header)
            .child(
                div()
                    .id("boost-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(footer)
            .children(self.tracker(cx))
    }
}
