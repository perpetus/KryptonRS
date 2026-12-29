//! Chrome tooltips in a passive popup window of their own, so a narrow chrome
//! surface never clips them. They follow XAML's default `ToolTip`, which
//! KryptonUI's chrome sets through `SetToolTip` (`xaml_factory.cpp`):
//! - one tooltip at a time;
//! - a pointer opens it after twice the hover time, or after one when another
//!   closed just before;
//! - it is centred on the pointer, 20 DIP above it, and flips below when the
//!   work area has no room;
//! - a press, the pointer leaving its owner, or five seconds closes it.
//!
//! The first one fades in. The next along a row of buttons take its place at
//! once, and closing is instant.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, ElementId, Font, Global, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Task, TextRun, WeakEntity,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div,
    point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size, transformed,
};
use kr_ui::{
    ActiveTheme as _,
    layout_rounding::round_layout,
    popup_entrance::AnchoredEntrance,
    tokens::{menus::MENU_LINE_HEIGHT, tooltip::TOOLTIP},
};

use crate::{ShellHost, ShellSession};

/// The process-wide tooltip: its owner, the pending open, and the open popup.
#[derive(Default)]
struct ChromeTooltip {
    generation: u64,
    owner: Option<ElementId>,
    pending: Option<Task<()>>,
    popup: Option<WindowHandle<TooltipView>>,
    last_closed: Option<Instant>,
}

impl Global for ChromeTooltip {}

/// The pointer entered `owner`: open `text` beside it after the hover delay.
pub(crate) fn tooltip_hover(
    owner: ElementId,
    text: SharedString,
    host: Rc<dyn ShellHost>,
    window: &Window,
    cx: &mut App,
) {
    if text.is_empty() {
        return;
    }
    let parent = window.window_handle();
    let state = cx.default_global::<ChromeTooltip>();
    let reshow = state.popup.is_some()
        || state.last_closed.is_some_and(|closed| {
            closed.elapsed() < Duration::from_millis(TOOLTIP.between_show_delay_ms)
        });
    close_popup(cx);
    let state = cx.global_mut::<ChromeTooltip>();
    state.generation = state.generation.wrapping_add(1);
    state.owner = Some(owner);
    let generation = state.generation;
    let delay = Duration::from_millis(TOOLTIP.hover_time_ms * if reshow { 1 } else { 2 });
    let pending = cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|cx| open(generation, parent, text, !reshow, host, cx));
    });
    cx.global_mut::<ChromeTooltip>().pending = Some(pending);
}

/// The pointer left `owner`: close its tooltip, pending or open.
pub(crate) fn tooltip_leave(owner: &ElementId, cx: &mut App) {
    if cx
        .try_global::<ChromeTooltip>()
        .is_some_and(|state| state.owner.as_ref() == Some(owner))
    {
        tooltip_dismiss(cx);
    }
}

/// A hover listener that shows `label` in the chrome tooltip.
pub(crate) fn hover_tooltip(
    session: &WeakEntity<ShellSession>,
    id: impl Into<ElementId>,
    label: SharedString,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let session = session.clone();
    let id = id.into();
    move |hovered, window, cx| {
        if !*hovered {
            tooltip_leave(&id, cx);
        } else if let Some(session) = session.upgrade() {
            let host = Rc::clone(session.read(cx).host());
            tooltip_hover(id.clone(), label.clone(), host, window, cx);
        }
    }
}

/// Closes any tooltip, pending or open (a press, a menu, a hidden surface).
pub(crate) fn tooltip_dismiss(cx: &mut App) {
    if !cx.has_global::<ChromeTooltip>() {
        return;
    }
    let state = cx.global_mut::<ChromeTooltip>();
    state.generation = state.generation.wrapping_add(1);
    state.owner = None;
    state.pending = None;
    close_popup(cx);
}

/// Removes the open popup, if any. Callers hold no borrow of its window.
fn close_popup(cx: &mut App) {
    let state = cx.global_mut::<ChromeTooltip>();
    let Some(popup) = state.popup.take() else {
        return;
    };
    state.last_closed = Some(Instant::now());
    let _removed = popup.update(cx, |_, window, _| window.remove_window());
}

/// Card metrics measured in the owner's window.
#[derive(Clone, Copy)]
struct Card {
    cursor: gpui::Point<Pixels>,
    size: gpui::Size<Pixels>,
    border: Pixels,
    line_height: Pixels,
}

fn measure(text: &SharedString, window: &Window, cx: &App) -> Option<Card> {
    let theme = cx.theme();
    let font_size = TOOLTIP.font_size;
    let line_height = px((f32::from(font_size) * MENU_LINE_HEIGHT).round());
    let border = round_layout(TOOLTIP.border_width, window);
    let inline = TOOLTIP.padding_left + TOOLTIP.padding_right + border * 2.0;
    let block = TOOLTIP.padding_top + TOOLTIP.padding_bottom + border * 2.0;
    let run = TextRun {
        len: text.len(),
        font: Font {
            family: theme.typography.family.clone(),
            ..Font::default()
        },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window
        .text_system()
        .shape_text(
            text.clone(),
            font_size,
            &[run],
            Some(TOOLTIP.max_width - inline),
            None,
        )
        .ok()?;
    let (width, height) = lines.iter().fold((px(0.0), px(0.0)), |(w, h), line| {
        let extent = line.size(line_height);
        (w.max(extent.width), h + extent.height)
    });
    Some(Card {
        cursor: window.mouse_position(),
        size: size(px(f32::from(width).ceil()) + inline, height + block),
        border,
        line_height,
    })
}

fn open(
    generation: u64,
    parent: AnyWindowHandle,
    text: SharedString,
    fades: bool,
    host: Rc<dyn ShellHost>,
    cx: &mut App,
) {
    if cx.default_global::<ChromeTooltip>().generation != generation {
        return;
    }
    cx.global_mut::<ChromeTooltip>().pending = None;
    let Ok(Some(card)) = parent.update(cx, |_, window, cx| measure(&text, window, cx)) else {
        return;
    };
    let offset = TOOLTIP.mouse_offset;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            card.size,
        ))),
        titlebar: None,
        focus: false,
        kind: WindowKind::AnchoredPopup(PopupOptions {
            parent,
            anchor_rect: Bounds::new(
                point(card.cursor.x - offset, card.cursor.y - offset),
                size(offset * 2.0, offset * 2.0),
            ),
            anchor: PopupAnchor::Top,
            gravity: PopupGravity::Top,
            constraint_adjustment: PopupConstraintAdjustment::FLIP_Y
                | PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::SLIDE_Y,
            offset: point(px(0.0), px(0.0)),
            grab: false,
        }),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        topmost_direct_composition: true,
        ..WindowOptions::default()
    };
    let open = cx.open_window(options, move |window, cx| {
        host.configure_passive_popup(window);
        let entrance = fades
            .then(|| {
                let mut entrance = AnchoredEntrance::on_new_window(window);
                entrance.start_fade(TOOLTIP.fade_ms, cx).map(|_| entrance)
            })
            .flatten();
        cx.new(|_| TooltipView {
            text,
            entrance,
            border: card.border,
            line_height: card.line_height,
        })
    });
    let task = cx.spawn(async move |cx| {
        let Ok(popup) = open.await else {
            return;
        };
        let current = cx.update(|cx| {
            let state = cx.default_global::<ChromeTooltip>();
            let current = state.generation == generation;
            if current {
                state.popup = Some(popup);
            }
            current
        });
        if !current {
            let _removed = popup.update(cx, |_, window, _| window.remove_window());
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(TOOLTIP.show_duration_ms))
            .await;
        cx.update(|cx| {
            if cx.default_global::<ChromeTooltip>().generation == generation {
                tooltip_dismiss(cx);
            }
        });
    });
    cx.global_mut::<ChromeTooltip>().pending = Some(task);
}

/// The tooltip card filling its popup window.
struct TooltipView {
    text: SharedString,
    entrance: Option<AnchoredEntrance>,
    border: Pixels,
    line_height: Pixels,
}

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layer = Bounds::new(gpui::Point::default(), window.viewport_size());
        let sample = self
            .entrance
            .as_mut()
            .and_then(|entrance| entrance.sample(layer, window, cx));
        let theme = cx.theme();
        let colors = theme.tooltip;
        let card = div()
            .size_full()
            .font_family(theme.typography.family.clone())
            .text_size(TOOLTIP.font_size)
            .line_height(self.line_height)
            .text_color(colors.text)
            .bg(colors.background)
            .border(self.border)
            .border_color(colors.border)
            .rounded(theme.corner(|corners| corners.tooltip, TOOLTIP.radius))
            .pl(TOOLTIP.padding_left)
            .pt(TOOLTIP.padding_top)
            .pr(TOOLTIP.padding_right)
            .pb(TOOLTIP.padding_bottom)
            .child(self.text.clone());
        match sample {
            Some(sample) => transformed(card, sample.transform).into_any_element(),
            None => card.into_any_element(),
        }
    }
}
