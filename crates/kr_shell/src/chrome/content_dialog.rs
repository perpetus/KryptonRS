//! A modal dialog's look and life (`ContentDialog`): the dimmed window, the
//! centred card with its scrolling body and command row, and the motion in and
//! out.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, Pixels, Rgba, Role, SharedString, Size, Stateful,
    Task, Window, div,
};
use kr_ui::{Appearance, ControlPaint, Theme, tokens::multi_page::dialog};

use super::dialog_motion::DialogMotion;

/// The colours of one dialog.
pub(crate) struct DialogLook {
    base: Rgba,
    content: Rgba,
    rule: Rgba,
    stroke: Rgba,
    stroke_width: Pixels,
    smoke: Rgba,
}

impl DialogLook {
    pub(crate) fn new(theme: &Theme) -> Self {
        if theme.system.high_contrast {
            return Self {
                base: theme.palette.overlay,
                content: theme.palette.overlay,
                rule: theme.palette.text,
                stroke: theme.palette.text,
                stroke_width: dialog::CONTRAST_STROKE_WIDTH,
                smoke: theme.palette.overlay.opacity(0.8),
            };
        }
        if theme.look_colors().is_some() {
            return Self {
                base: theme.palette.overlay,
                content: theme.palette.overlay,
                rule: theme.palette.separator,
                stroke: theme.palette.overlay_border,
                stroke_width: dialog::STROKE_WIDTH,
                smoke: dialog::SMOKE,
            };
        }
        let (base, content, rule) = if theme.appearance == Appearance::Dark {
            (dialog::BASE_DARK, dialog::CONTENT_DARK, dialog::RULE_DARK)
        } else {
            (
                dialog::BASE_LIGHT,
                dialog::CONTENT_LIGHT,
                dialog::RULE_LIGHT,
            )
        };
        Self {
            base,
            content,
            rule,
            stroke: dialog::STROKE,
            stroke_width: dialog::STROKE_WIDTH,
            smoke: dialog::SMOKE,
        }
    }

    /// Uses `base` as the dialog's own background.
    pub(crate) const fn with_base(mut self, base: Rgba) -> Self {
        self.base = base;
        self
    }

    pub(crate) const fn stroke_width(&self) -> Pixels {
        self.stroke_width
    }

    /// The card, as tall as its content up to the window's height. Its width is
    /// the caller's.
    pub(crate) fn card(&self, viewport: Size<Pixels>, theme: &Theme) -> Div {
        div()
            .min_h(dialog::MIN_HEIGHT.min(viewport.height))
            .max_h(dialog::MAX_HEIGHT.min(viewport.height))
            .flex()
            .flex_col()
            .rounded(theme.corner(|corners| corners.dialog, theme.radii.overlay_resource))
            .border(self.stroke_width)
            .border_color(self.stroke)
            .bg(self.base)
            .shadow(theme.surface_shadows(Vec::new()))
            .overflow_hidden()
    }

    pub(crate) const fn base(&self) -> Rgba {
        self.base
    }

    pub(crate) const fn rule(&self) -> Rgba {
        self.rule
    }

    pub(crate) const fn stroke(&self) -> Rgba {
        self.stroke
    }

    /// The scrolling part of the card, starting with its title.
    pub(crate) fn body(&self, id: &'static str, title: SharedString) -> Stateful<Div> {
        self.scrolling(id).child(dialog_title(title))
    }

    /// The scrolling part of a card with a header of its own.
    pub(crate) fn scrolling(&self, id: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .overflow_y_scroll()
            .w_full()
            .min_h_0()
            .bg(self.content)
            .border_b_1()
            .border_color(self.rule)
            .p(dialog::PADDING)
            .flex()
            .flex_col()
            .gap(dialog::HEADER_GAP)
    }

    /// The layer that dims the window behind the card.
    pub(crate) fn smoke(&self, opacity: f32) -> Div {
        div().absolute().size_full().bg(self.smoke.opacity(opacity))
    }
}

pub(crate) fn dialog_title(title: SharedString) -> Div {
    div()
        .text_size(dialog::TITLE_SIZE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// The row of commands under a card's body.
pub(crate) fn dialog_commands() -> Div {
    div()
        .w_full()
        .flex()
        .flex_none()
        .gap(dialog::BUTTON_GAP)
        .p(dialog::PADDING)
}

/// One command. The primary one uses the accent colour.
pub(crate) fn dialog_button(
    id: &'static str,
    label: SharedString,
    primary: bool,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let paint = theme.button_paint_or(ControlPaint::krypton(
        theme.palette.pill,
        theme.palette.pill,
        theme.palette.overlay_border,
    ));
    let (paint, ink) = if primary && enabled {
        let (fill, ink) = theme.accent_fill(theme.accent, theme.palette.overlay);
        (ControlPaint::krypton(fill, fill, paint.border), ink)
    } else {
        (paint, theme.palette.text)
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_disabled(!enabled)
        .flex_1()
        .h(dialog::BUTTON_HEIGHT)
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.corner(|corners| corners.button, theme.radii.button))
        .border_1()
        .border_color(paint.border)
        .bg(paint.rest)
        .text_color(ink)
        .when(enabled, |button| {
            button.hover(move |style| paint.hovered(style).opacity(0.9))
        })
        .when(!enabled, |button| button.opacity(0.45))
        .child(label)
}

/// A dialog's motion, and its window's last moments on screen.
pub(crate) struct DialogPresence {
    motion: DialogMotion,
    exit: Option<Task<()>>,
}

impl DialogPresence {
    pub(crate) fn new(window: &Window) -> Self {
        Self {
            motion: DialogMotion::new(window),
            exit: None,
        }
    }

    /// Whether the dialog is only still drawn for its closing motion.
    pub(crate) const fn leaving(&self) -> bool {
        self.exit.is_some()
    }

    /// Takes input over the whole window and starts the opening motion.
    pub(crate) fn enter(&mut self, window: &Window, theme: &Theme, cx: &App) {
        self.exit = None;
        window.set_anchored_popup_hit_bounds(None);
        self.motion.start(window, theme, cx);
    }

    /// Gives input back and starts the closing motion, then runs `finish`,
    /// which hides the window. Returns false when there is no motion to wait
    /// for.
    pub(crate) fn leave<T: 'static>(
        &mut self,
        window: &Window,
        theme: &Theme,
        finish: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut Context<T>,
    ) -> bool {
        let Some(duration) = self.motion.retire(window, theme, cx) else {
            return false;
        };
        self.finish_after(duration, window, finish, cx);
        true
    }

    /// `enter` for a dialog that draws its own opening motion.
    pub(crate) fn enter_drawn(&mut self, window: &Window) {
        self.exit = None;
        window.set_anchored_popup_hit_bounds(None);
        self.motion.reset(window);
    }

    /// `leave` for a dialog that draws its own closing motion, which takes
    /// `duration`.
    pub(crate) fn leave_drawn<T: 'static>(
        &mut self,
        duration: Duration,
        window: &Window,
        finish: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut Context<T>,
    ) -> bool {
        if duration.is_zero() || !window.retire_anchored_popup_input() {
            return false;
        }
        self.finish_after(duration, window, finish, cx);
        true
    }

    fn finish_after<T: 'static>(
        &mut self,
        duration: Duration,
        window: &Window,
        finish: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut Context<T>,
    ) {
        let handle = window.window_handle();
        self.exit = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(duration).await;
            drop(handle.update(cx, |_, window, cx| finish(window, cx)));
        }));
        cx.notify();
    }

    /// The card at this moment of its motion, with the smoke's opacity.
    pub(crate) fn render(
        &mut self,
        card: impl IntoElement,
        theme: &Theme,
        window: &Window,
        cx: &App,
    ) -> (f32, AnyElement) {
        self.motion.render(card, theme, window, cx)
    }
}
