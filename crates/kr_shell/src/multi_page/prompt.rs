//! First-use Glance card. Its containing popup never takes focus from a pointer press.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, FocusHandle, FontWeight, MouseButton, Rgba, Role, Stateful,
    WeakEntity, Window, div, transparent_black,
};
use kr_core::{
    model::multi_page::glance::GlanceIdentity, presentation::library::palette::library_palette,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconView, Theme,
    tokens::{
        multi_page::GLANCE_BUTTON_FADE_MS,
        settings::{QUICK_WINDOW, SETTINGS},
    },
};

use crate::{
    ShellSession,
    chrome::backdrop::{core_color_to_rgba, rgba_to_core_color},
    header::seamless_motion::SeamlessBandMotion,
};

use super::PageView;

pub(super) struct Prompt {
    pub(super) session: WeakEntity<ShellSession>,
    pub(super) identity: GlanceIdentity,
    keep: FocusHandle,
    disable: FocusHandle,
    dismiss: FocusHandle,
    keep_brush: Rc<ButtonBrush>,
    disable_brush: Rc<ButtonBrush>,
}

#[derive(Default)]
struct ButtonBrush {
    hovered: Cell<bool>,
    pressed: Cell<bool>,
    tween: RefCell<SeamlessBandMotion>,
}

impl ButtonBrush {
    fn color(&self, theme: &Theme, window: Option<&Window>, cx: &App) -> Rgba {
        let target = if self.hovered.get() {
            if self.pressed.get() {
                theme.palette.button_pressed
            } else {
                theme.palette.button_hover
            }
        } else {
            transparent_black().into()
        };
        let Some(window) = window else { return target };
        if !theme.animations_enabled(cx) {
            *self.tween.borrow_mut() = SeamlessBandMotion::default();
            return target;
        }
        self.tween
            .borrow_mut()
            .sample(Some(target), theme.duration(GLANCE_BUTTON_FADE_MS), window)
            .unwrap_or(target)
    }
}

impl Prompt {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        identity: GlanceIdentity,
        cx: &Context<PageView>,
    ) -> Self {
        Self {
            session,
            identity,
            keep: cx.focus_handle().tab_stop(true),
            disable: cx.focus_handle().tab_stop(true),
            dismiss: cx.focus_handle().tab_stop(true),
            keep_brush: Rc::default(),
            disable_brush: Rc::default(),
        }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) -> bool {
        window.focus(&self.keep, cx);
        true
    }

    pub(super) fn card(&self, window: Option<&Window>, cx: &App) -> Stateful<Div> {
        let session = self.session.upgrade();
        let theme = session
            .as_ref()
            .map_or_else(|| cx.theme(), |s| s.read(cx).resolved_theme(cx));
        let appearance = session.as_ref().map(|s| s.read(cx).store().window().theme);
        let dark = appearance.map_or(theme.appearance == kr_ui::Appearance::Dark, |style| {
            style.dark
        });
        let high_contrast = theme.system.high_contrast;
        let accent =
            appearance.map_or_else(|| rgba_to_core_color(theme.accent), |style| style.accent);
        let fill = if high_contrast {
            theme.palette.overlay
        } else {
            core_color_to_rgba(
                library_palette(accent, dark, rgba_to_core_color(theme.palette.text)).accent,
            )
        };
        let ink = if high_contrast {
            theme.palette.text
        } else {
            QUICK_WINDOW.intro_ink
        };
        let label = t!("glance-prompt-dismiss");
        div()
            .id("glance-first-use")
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            })
            .flex()
            .items_start()
            .gap(QUICK_WINDOW.intro_gap)
            .px(QUICK_WINDOW.intro_padding_inline)
            .py(QUICK_WINDOW.intro_padding_block)
            .rounded(theme.corner(|corners| corners.card, QUICK_WINDOW.intro_radius))
            .bg(fill)
            .font_family(theme.typography.family.clone())
            .text_color(ink)
            .when(
                session
                    .as_ref()
                    .is_some_and(|s| s.read(cx).store().window().right_to_left),
                Styled::flex_row_reverse,
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(QUICK_WINDOW.gap)
                    .child(
                        div()
                            .text_size(QUICK_WINDOW.intro_title_size)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("glance-prompt-title")),
                    )
                    .child(
                        div()
                            .text_size(QUICK_WINDOW.card_text_size)
                            .child(t!("glance-prompt-detail")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(QUICK_WINDOW.gap)
                            .child(self.button(true, theme, window, cx))
                            .child(self.button(false, theme, window, cx)),
                    ),
            )
            .child(
                div()
                    .id("glance-prompt-dismiss")
                    .role(Role::Button)
                    .aria_label(label)
                    .track_focus(&self.dismiss)
                    .capture_any_mouse_down(|_, window, _| window.prevent_default())
                    .rounded(theme.corner(|corners| corners.small, QUICK_WINDOW.dismiss_radius))
                    .p(QUICK_WINDOW.dismiss_padding)
                    .flex_none()
                    .hover(|style| style.bg(theme.palette.button_hover))
                    .child(
                        IconView::new(Icon::Close)
                            .size(QUICK_WINDOW.chevron_size)
                            .color(ink),
                    )
                    .on_click(self.answer(true)),
            )
    }

    fn button(
        &self,
        keep: bool,
        theme: &Theme,
        window: Option<&Window>,
        cx: &App,
    ) -> impl IntoElement {
        let (id, label, focus, brush) = if keep {
            (
                "glance-prompt-keep",
                t!("glance-prompt-keep"),
                &self.keep,
                &self.keep_brush,
            )
        } else {
            (
                "glance-prompt-turn-off",
                t!("glance-prompt-turn-off"),
                &self.disable,
                &self.disable_brush,
            )
        };
        let fill = brush.color(theme, window, cx);
        let hover = Rc::clone(brush);
        let press = Rc::clone(brush);
        let release = Rc::clone(brush);
        let outside = Rc::clone(brush);
        let capture = Rc::clone(brush);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .track_focus(focus)
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .px(theme.sizes.settings.button_padding_inline)
            .py(SETTINGS.button_padding_block)
            .rounded(theme.resolve_radius(theme.radii.button))
            // The island's Brushes::Install makes the WinUI button fill and border transparent.
            .border_1()
            .border_color(transparent_black())
            .text_color(theme.palette.text)
            .focus_visible(|style| style.border_color(theme.palette.text))
            .bg(fill)
            .on_hover(move |&inside, window, _| {
                if hover.hovered.replace(inside) != inside {
                    window.refresh();
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                press.pressed.set(true);
                window.refresh();
            })
            .on_mouse_up(MouseButton::Left, move |_, window, _| {
                release.pressed.set(false);
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, _| {
                if outside.pressed.replace(false) {
                    window.refresh();
                }
            })
            .on_mouse_move(move |event, window, _| {
                if event.pressed_button != Some(MouseButton::Left) && capture.pressed.replace(false)
                {
                    window.refresh();
                }
            })
            .child(label)
            .on_click(self.answer(keep))
    }

    fn answer(&self, keep: bool) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let session = self.session.clone();
        let identity = self.identity;
        move |_, _, cx| {
            let session = session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, |s, cx| s.answer_glance_prompt(identity, keep, cx)));
            });
        }
    }
}
