//! Workspace theme editor laid out like the native editor
//! (`theme_editor.cpp`, `theme_canvas.cpp` and `theme_controls.cpp`): a square
//! dotted board with scheme buttons above and point actions below, then a
//! controls card holding the preset pages, the opacity wave and the texture
//! dial. Pointer drags reach the store at most once per frame.

use std::{
    cell::{Cell, RefCell},
    f32::consts::TAU,
    rc::Rc,
    sync::OnceLock,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, DispatchPhase, Entity, FocusHandle, ImageSource,
    KeyDownEvent, LineCap, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    PathBuilder, PathStyle, Pixels, Render, Resource, Rgba, SharedString, StrokeOptions,
    Subscription, WeakEntity, Window, canvas, div, img, linear_color_stop, linear_gradient, point,
    px, relative, size, svg,
};
use kr_core::{
    core::geometry::Point,
    metrics::{
        theme_editor as metrics,
        theme_presets::{MAX_THEME_PRESETS_PER_PAGE, THEME_PRESETS},
        workspace_theme::{MAX_OPACITY, MIN_OPACITY, TEXTURE_STEPS},
    },
    model::workspace_theme::{ThemeEdit, ThemeHarmony, ThemeScheme, WorkspaceTheme},
    presentation::theme_editor::{
        ThemeEditorGeometry, hit_theme_point, measure_theme_editor, present_theme_editor,
    },
    state::theme_editor_state::edit_workspace_theme,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusRing, IconRole, IconView, Theme, keyboard_focused,
    tokens::{
        native_controls::focus::SLIDER_MARGIN,
        theme_editor::{self as tokens, EditorPalette},
    },
};

use crate::chrome::content_fade::ContentFade;
use crate::{
    DirtySignal, ShellSession,
    chrome::{
        backdrop::core_color_to_rgba,
        editor_palette::{disabled_button_fill, editor_colors},
    },
};

use super::{
    EditorKey,
    focus::{TabStops, keep_space, navigate, tooltip},
};

/// Board dot pattern, larger than any board and clipped to it.
const DOTS: &str = "icons/workspace-theme-dots.svg";
const DOTS_EXTENT: Pixels = px(360.0);
/// Radial preset glows from the swatch's top corners.
const SWATCH_START: &str = "icons/workspace-theme-swatch-start.svg";
const SWATCH_END: &str = "icons/workspace-theme-swatch-end.svg";
/// Grain shown one pixel per DIP in the texture dial's centre.
const DIAL_GRAIN: &str = "textures/theme-dial-grain.png";
/// The pointer interaction that owns the drag, as XAML's pointer capture would.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Moves the primary point, keeping the grab offset from its centre.
    Board { offset: Point },
    /// Drags the opacity thumb; `grab` is the pointer's offset from its centre.
    Opacity { grab: f32 },
    /// Turns the texture dial.
    Texture,
}

#[derive(Clone, Copy)]
enum ButtonLook {
    /// Scheme and point actions: editor hover and pressed fills.
    Editor,
    /// Remove: the chrome button's own hover and pressed fills.
    Plain,
    /// Page chevrons: transparent in every state, dimmed when disabled.
    Page,
}

/// One preset swatch: its base fill and, for three-point presets, the two
/// radial glows from its top corners.
#[derive(Clone, Copy)]
struct Swatch {
    base: Rgba,
    glows: Option<[Rgba; 2]>,
}

pub(super) struct ThemeEditor {
    session: WeakEntity<ShellSession>,
    key: EditorKey,
    geometry: ThemeEditorGeometry,
    board_focus: FocusHandle,
    opacity_focus: FocusHandle,
    texture_focus: FocusHandle,
    /// Focus of the editor when no control has it.
    root: FocusHandle,
    stops: TabStops,
    board: Rc<Cell<Bounds<Pixels>>>,
    opacity: Rc<Cell<Bounds<Pixels>>>,
    dial: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Drag>,
    last_pointer: Option<gpui::Point<Pixels>>,
    pending: Option<ThemeEdit>,
    frame_pending: bool,
    swatches: RefCell<(usize, bool, Vec<Swatch>)>,
    fade: Option<ContentFade>,
    _signal: Subscription,
}

impl ThemeEditor {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        key: EditorKey,
        width: f32,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            key,
            geometry: measure_theme_editor(width),
            board_focus: cx.focus_handle().tab_stop(true),
            opacity_focus: cx.focus_handle().tab_stop(true),
            texture_focus: cx.focus_handle().tab_stop(true),
            root: cx.focus_handle(),
            stops: TabStops::default(),
            board: Rc::default(),
            opacity: Rc::default(),
            dial: Rc::default(),
            drag: None,
            last_pointer: None,
            pending: None,
            frame_pending: false,
            swatches: RefCell::new((usize::MAX, false, Vec::new())),
            fade: None,
            _signal: cx.observe(signal, |_, _, cx| cx.notify()),
        }
    }

    /// The editor's natural height at `width`: board, gap and controls card
    /// inside the surface padding and border.
    pub(super) fn content_height(width: f32) -> f32 {
        let geometry = measure_theme_editor(width);
        let columns = geometry.preset_columns.max(1);
        let rows = MAX_THEME_PRESETS_PER_PAGE.div_ceil(columns) as f32;
        let swatches =
            rows * metrics::SWATCH_SIZE + (rows - 1.0).max(0.0) * f32::from(tokens::BUTTON_GAP);
        let page = swatches.max(metrics::PAGE_BUTTON_SIZE);
        let dial = metrics::DIAL_SIZE_REM * metrics::REFERENCE_FONT_SIZE;
        let row_gap = f32::from(tokens::ROW_GAP);
        let controls = if geometry.stacked_controls {
            2.0 * dial + row_gap
        } else {
            dial
        } + metrics::PADDING;
        let card = 2.0 * metrics::CONTROLS_BORDER_WIDTH
            + f32::from(tokens::CONTROLS_CARD_PADDING_TOP)
            + f32::from(tokens::CONTROLS_CARD_PADDING_BOTTOM)
            + page
            + row_gap
            + controls;
        2.0 * (metrics::PADDING + metrics::BORDER_WIDTH) + geometry.canvas_side + row_gap + card
    }

    /// Keyboard focus goes to the board when the editor opens, as natively.
    pub(super) fn board_focus(&self) -> FocusHandle {
        self.board_focus.clone()
    }

    fn queue(&mut self, edit: ThemeEdit, window: &Window, cx: &Context<Self>) {
        self.pending = Some(edit);
        if self.frame_pending {
            return;
        }
        self.frame_pending = true;
        let editor = cx.weak_entity();
        // `on_next_frame` schedules the frame itself. `request_animation_frame`
        // is render-only: it unwraps the view being rendered and panics in an
        // input handler.
        window.on_next_frame(move |_, cx| {
            drop(editor.update(cx, |view, cx| {
                view.frame_pending = false;
                if let Some(edit) = view.pending.take() {
                    view.apply(edit, cx);
                }
            }));
        });
    }

    fn apply(&self, edit: ThemeEdit, cx: &mut App) {
        let session = self.session.clone();
        let key = self.key;
        cx.defer(move |cx| {
            drop(session.update(cx, |shell, cx| {
                if EditorKey::current(shell) == Some(key) {
                    shell.edit_theme_editor(edit, cx);
                }
            }));
        });
    }

    /// Ends a drag after applying any edit still waiting for its frame.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.last_pointer = None;
        if let Some(edit) = self.pending.take() {
            self.apply(edit, cx);
        }
        cx.notify();
    }

    fn board_point(&self, position: gpui::Point<Pixels>) -> Option<Point> {
        let bounds = self.board.get();
        let side = f32::from(bounds.size.width);
        (side > 0.0).then(|| Point {
            x: f32::from(position.x - bounds.origin.x) / side,
            y: f32::from(position.y - bounds.origin.y) / side,
        })
    }

    fn press_board(
        &mut self,
        display: &WorkspaceTheme,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.board_point(event.position) else {
            return;
        };
        self.board_focus.focus(window, cx);
        let side = f32::from(self.board.get().size.width);
        let mut offset = Point::default();
        if let Some(index) = hit_theme_point(display, at, side)
            && let Some(center) = display.points.get(index).map(|point| point.position)
        {
            offset = Point {
                x: center.x - at.x,
                y: center.y - at.y,
            };
            self.apply(ThemeEdit::SelectPoint(index), cx);
        }
        self.drag = Some(Drag::Board { offset });
        self.last_pointer = Some(event.position);
        self.queue(
            ThemeEdit::MovePrimary(Point {
                x: at.x + offset.x,
                y: at.y + offset.y,
            }),
            window,
            cx,
        );
        cx.stop_propagation();
        cx.notify();
    }

    /// The opacity a pointer at `x` selects, keeping a thumb grab where it was.
    fn opacity_at(&self, x: Pixels, grab: f32, current: f32, rtl: bool) -> f32 {
        let bounds = self.opacity.get();
        let width = f32::from(bounds.size.width);
        let thumb = tokens::THUMB_WIDTH + tokens::THUMB_GROWTH * progress(current);
        let travel = (width - thumb).max(1.0);
        let mut center = f32::from(x - bounds.origin.x) - grab;
        if rtl {
            center = width - center;
        }
        let fraction = ((center - thumb / 2.0) / travel).clamp(0.0, 1.0);
        let steps = ((MAX_OPACITY - MIN_OPACITY) / tokens::OPACITY_STEP).round();
        MIN_OPACITY + (fraction * steps).round() / steps * (MAX_OPACITY - MIN_OPACITY)
    }

    fn press_opacity(
        &mut self,
        current: f32,
        rtl: bool,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = self.opacity.get();
        let width = f32::from(bounds.size.width);
        if width <= 0.0 {
            return;
        }
        self.opacity_focus.focus(window, cx);
        let p = progress(current);
        let thumb = tokens::THUMB_WIDTH + tokens::THUMB_GROWTH * p;
        let mut center = p * (width - thumb) + thumb / 2.0;
        if rtl {
            center = width - center;
        }
        let local = f32::from(event.position.x - bounds.origin.x);
        // A press on the thumb drags it from where it was taken; a press on
        // the track first moves the thumb under the pointer.
        let grab = if (local - center).abs() <= thumb / 2.0 {
            local - center
        } else {
            0.0
        };
        self.drag = Some(Drag::Opacity { grab });
        let value = self.opacity_at(event.position.x, grab, current, rtl);
        self.queue(ThemeEdit::Opacity(value), window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    fn texture_at(&self, position: gpui::Point<Pixels>) -> Option<f32> {
        let bounds = self.dial.get();
        if bounds.size.width <= Pixels::ZERO {
            return None;
        }
        let center = bounds.center();
        let angle = f32::from(position.y - center.y).atan2(f32::from(position.x - center.x));
        let value = (angle + TAU / 4.0) / TAU;
        Some(value - value.floor())
    }

    fn press_texture(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(value) = self.texture_at(event.position) else {
            return;
        };
        self.texture_focus.focus(window, cx);
        self.drag = Some(Drag::Texture);
        self.queue(ThemeEdit::Texture(value), window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_to(
        &mut self,
        event: &MouseMoveEvent,
        theme: &WorkspaceTheme,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            self.last_pointer = None;
            cx.notify();
            return;
        }
        // Layout can re-deliver a stationary pointer while a preview renders.
        if self.last_pointer == Some(event.position) {
            return;
        }
        self.last_pointer = Some(event.position);
        let edit = match drag {
            Drag::Board { offset } => self.board_point(event.position).map(|at| {
                ThemeEdit::MovePrimary(Point {
                    x: at.x + offset.x,
                    y: at.y + offset.y,
                })
            }),
            Drag::Opacity { grab } => Some(ThemeEdit::Opacity(self.opacity_at(
                event.position.x,
                grab,
                theme.opacity,
                rtl,
            ))),
            Drag::Texture => self.texture_at(event.position).map(ThemeEdit::Texture),
        };
        if let Some(edit) = edit {
            self.queue(edit, window, cx);
        }
    }

    fn board_key(&self, primary: Point, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let mut position = primary;
        let step = metrics::KEYBOARD_STEP;
        match event.keystroke.key.as_str() {
            "left" => position.x -= step,
            "right" => position.x += step,
            "up" => position.y -= step,
            "down" => position.y += step,
            "home" => position = Point { x: 0.5, y: 0.5 },
            "enter" => {}
            _ => return,
        }
        self.apply(ThemeEdit::MovePrimary(position), cx);
        cx.stop_propagation();
    }

    /// WinUI's Slider keys: arrows move by its default small change of one,
    /// which spans the whole range; Home and End go to the ends.
    fn range_key(
        &self,
        low: f32,
        high: f32,
        rtl: bool,
        edit: fn(f32) -> ThemeEdit,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let (back, forward) = if rtl {
            ("right", "left")
        } else {
            ("left", "right")
        };
        let key = event.keystroke.key.as_str();
        let value = if key == back || key == "down" || key == "home" {
            low
        } else if key == forward || key == "up" || key == "end" {
            high
        } else {
            return;
        };
        self.apply(edit(value), cx);
        cx.stop_propagation();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one builder covers the editor's three native button styles"
    )]
    fn button(
        &self,
        id: &'static str,
        role: IconRole,
        label: SharedString,
        edit: ThemeEdit,
        look: ButtonLook,
        enabled: bool,
        selected: bool,
        colors: &EditorPalette,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (hover, pressed) = match look {
            ButtonLook::Editor => (Some(colors.hover), Some(colors.selection)),
            ButtonLook::Plain => (
                Some(theme.palette.button_hover),
                Some(theme.palette.button_pressed),
            ),
            ButtonLook::Page => (None, None),
        };
        let side = if matches!(look, ButtonLook::Page) {
            px(metrics::PAGE_BUTTON_SIZE)
        } else {
            tokens::BUTTON_SIZE
        };
        let disabled_fill = disabled_button_fill(theme.appearance);
        let radius = theme.resolve_radius(tokens::BUTTON_RADIUS);
        // A disabled button isn't a tab stop.
        let focus = self.stops.handle(id, cx).tab_stop(enabled);
        let ring = keyboard_focused(&focus, window);
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .track_focus(&focus)
            .on_key_down(keep_space)
            .relative()
            .on_hover(tooltip(&self.session, id, label))
            .occlude()
            .size(side)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(radius)
            .when(selected, |button| button.bg(colors.selection))
            .when(
                !enabled && !selected && !matches!(look, ButtonLook::Page),
                |button| button.bg(disabled_fill),
            )
            .when(!enabled && matches!(look, ButtonLook::Page), |button| {
                button.opacity(tokens::PAGE_BUTTON_DISABLED_OPACITY)
            })
            .when(enabled, |button| {
                button
                    .when_some(hover, |button, hover| button.hover(move |s| s.bg(hover)))
                    .when_some(pressed, |button, pressed| {
                        button.active(move |s| s.bg(pressed))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.apply(edit, cx)))
            })
            .child(
                IconView::new(role)
                    .size(tokens::ICON_SIZE)
                    .color(colors.foreground)
                    .enabled(enabled),
            )
            .when(ring, |button| button.child(FocusRing::new(radius)))
            .into_any_element()
    }

    /// Swatch fills for the current page, recomputed only when it changes.
    fn swatches(&self, first: usize, count: usize, primary_only: bool) -> Vec<Swatch> {
        let mut cache = self.swatches.borrow_mut();
        if cache.0 != first || cache.1 != primary_only || cache.2.len() != count {
            cache.0 = first;
            cache.1 = primary_only;
            cache.2.clear();
            cache.2.extend((first..first + count).map(|index| {
                let mut sample = WorkspaceTheme::default();
                edit_workspace_theme(&mut sample, ThemeEdit::Preset(index), primary_only);
                let preset = THEME_PRESETS.get(index).map(|preset| preset.color);
                match (sample.point_count, sample.points.as_slice()) {
                    (3, [start, end, base, ..]) => Swatch {
                        base: core_color_to_rgba(base.color),
                        glows: Some([
                            core_color_to_rgba(start.color),
                            core_color_to_rgba(end.color),
                        ]),
                    },
                    (_, points) => Swatch {
                        base: core_color_to_rgba(
                            preset
                                .or_else(|| points.first().map(|point| point.color))
                                .unwrap_or_default(),
                        ),
                        glows: None,
                    },
                }
            }));
        }
        cache.2.clone()
    }
}

/// Opacity's position within the slider range.
fn progress(opacity: f32) -> f32 {
    ((opacity - MIN_OPACITY) / (MAX_OPACITY - MIN_OPACITY)).clamp(0.0, 1.0)
}

/// One wave figure: its start x and its cubic segments, as control points
/// and end point.
struct WaveFigure {
    start: f32,
    curves: Vec<[(f32, f32); 3]>,
}

/// The wave's figures with x measured from its first point.
struct Wave {
    figures: Vec<WaveFigure>,
    width: f32,
}

fn wave_number(words: &mut std::str::SplitWhitespace<'_>) -> Option<f32> {
    words.next().and_then(|word| word.parse().ok())
}

fn wave() -> &'static Wave {
    static WAVE: OnceLock<Wave> = OnceLock::new();
    WAVE.get_or_init(|| {
        let mut figures: Vec<WaveFigure> = Vec::new();
        let mut origin = None;
        let mut words = tokens::WAVE_PATH.split_whitespace();
        'parse: while let Some(command) = words.next() {
            match command {
                "M" => {
                    let (Some(x), Some(_)) = (wave_number(&mut words), wave_number(&mut words))
                    else {
                        break;
                    };
                    let origin = *origin.get_or_insert(x);
                    figures.push(WaveFigure {
                        start: x - origin,
                        curves: Vec::new(),
                    });
                }
                "C" => {
                    let origin = origin.unwrap_or_default();
                    let mut curve = [(0.0, 0.0); 3];
                    for point in &mut curve {
                        let (Some(x), Some(y)) = (wave_number(&mut words), wave_number(&mut words))
                        else {
                            break 'parse;
                        };
                        *point = (x - origin, y);
                    }
                    if let Some(figure) = figures.last_mut() {
                        figure.curves.push(curve);
                    }
                }
                _ => break,
            }
        }
        let width = figures
            .last()
            .and_then(|figure| figure.curves.last())
            .map_or(1.0, |curve| curve[2].0.max(1.0));
        Wave { figures, width }
    })
}

/// Strokes the wave flattened towards its reference line by `progress`, in
/// the full colour up to the thumb and muted after it.
fn paint_wave(
    bounds: Bounds<Pixels>,
    progress: f32,
    colors: EditorPalette,
    rtl: bool,
    window: &mut Window,
) {
    let shape = wave();
    let width = f32::from(bounds.size.width);
    if width <= 0.0 || shape.figures.is_empty() {
        return;
    }
    let scale_x = width / shape.width;
    let scale_y = f32::from(bounds.size.height) / tokens::WAVE_HEIGHT;
    let map = |x: f32, y: f32| {
        let x = if rtl { shape.width - x } else { x };
        point(px(x), px(y - tokens::WAVE_ORIGIN_Y))
    };
    let flatten = |y: f32| tokens::WAVE_REFERENCE_Y + (y - tokens::WAVE_REFERENCE_Y) * progress;
    // Stroke in canvas space, then stretch the complete outline as the
    // native Viewbox does. Round caps become ellipses under this transform.
    let mut builder = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: tokens::WAVE_STROKE,
        line_cap: LineCap::Round,
        ..StrokeOptions::default()
    }));
    for figure in &shape.figures {
        builder.move_to(map(figure.start, tokens::WAVE_REFERENCE_Y));
        for [first, second, end] in &figure.curves {
            builder.cubic_bezier_to(
                map(end.0, flatten(end.1)),
                map(first.0, flatten(first.1)),
                map(second.0, flatten(second.1)),
            );
        }
    }
    let Ok(path) = builder.build() else {
        return;
    };
    let path = path.scale_and_translate(size(scale_x, scale_y), bounds.origin);
    let split = width * progress;
    let overhang = px(tokens::WAVE_STROKE);
    let left = bounds.origin.x - overhang;
    let right = bounds.origin.x + bounds.size.width + overhang;
    let split = bounds.origin.x + px(if rtl { width - split } else { split });
    let (full, muted) = if rtl {
        ((split, right), (left, split))
    } else {
        ((left, split), (split, right))
    };
    let top = bounds.origin.y - overhang;
    let height = bounds.size.height + overhang * 2.0;
    for ((from, to), color) in [(full, colors.wave), (muted, colors.wave_muted)] {
        if to <= from {
            continue;
        }
        let mask = ContentMask {
            bounds: Bounds::new(point(from, top), size(to - from, height)),
        };
        window.with_content_mask(Some(mask), |window| window.paint_path(path.clone(), color));
    }
}

/// The texture dial's handle: a rounded bar turned with the dial.
fn paint_handler(
    bounds: Bounds<Pixels>,
    texture: f32,
    radius: f32,
    color: Rgba,
    window: &mut Window,
) {
    let dial = f32::from(bounds.size.width);
    let angle = texture * TAU - TAU / 4.0;
    let center = point(
        bounds.origin.x + px(dial / 2.0 * (1.0 + angle.cos())),
        bounds.origin.y + px(dial / 2.0 * (1.0 + angle.sin())),
    );
    let half_w = tokens::DIAL_HANDLER_WIDTH / 2.0;
    let half_h = tokens::DIAL_HANDLER_HEIGHT / 2.0;
    let r = radius.min(half_w).min(half_h);
    let at = |x: f32, y: f32| point(px(x), px(y));
    let corner = at(r, r);
    let mut builder = PathBuilder::fill();
    builder.move_to(at(-half_w + r, -half_h));
    builder.line_to(at(half_w - r, -half_h));
    builder.arc_to(corner, px(0.0), false, true, at(half_w, -half_h + r));
    builder.line_to(at(half_w, half_h - r));
    builder.arc_to(corner, px(0.0), false, true, at(half_w - r, half_h));
    builder.line_to(at(-half_w + r, half_h));
    builder.arc_to(corner, px(0.0), false, true, at(-half_w, half_h - r));
    builder.line_to(at(-half_w, -half_h + r));
    builder.arc_to(corner, px(0.0), false, true, at(-half_w + r, -half_h));
    builder.close();
    builder.rotate(texture * 360.0);
    builder.translate(center);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

impl Render for ThemeEditor {
    #[expect(
        clippy::too_many_lines,
        reason = "the editor's fixed native layout reads best as one tree"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let session = entity.read(cx);
        let store = session.store();
        let rtl = store.window().right_to_left;
        let Some(editor) = present_theme_editor(
            store.theme_editor(),
            store.workspaces(),
            store.settings().appearance().window_material,
        ) else {
            return div().into_any_element();
        };
        let value = editor.value.clone();
        let mut display = value.clone();
        if editor.primary_only {
            display.point_count = display.point_count.min(1);
            display.harmony = ThemeHarmony::Floating;
        }
        let (first_preset, preset_count) = (editor.first_preset, editor.presets.len());
        let flags = (
            editor.primary_only,
            editor.can_add,
            editor.can_remove,
            editor.can_harmonize,
            editor.previous_page,
            editor.next_page,
        );
        let (primary_only, can_add, can_remove, can_harmonize, previous_page, next_page) = flags;
        let theme = cx.theme().clone();
        let colors = editor_colors(&theme);
        let high_contrast = theme.system.high_contrast;
        let geometry = self.geometry;
        let side = px(geometry.canvas_side);
        let view = cx.entity().downgrade();

        if self.fade.is_none() {
            let mut fade = ContentFade::new(window);
            fade.start(window, cx);
            self.fade = Some(fade);
        }

        // Board: dots, handles, hint, and the scheme and point buttons.
        let point_border = colors.point_border;
        let handles = display
            .points
            .iter()
            .take(display.point_count)
            .enumerate()
            .map(|(index, handle)| {
                let (inner, rim) = if index == 0 {
                    (metrics::PRIMARY_SIZE, metrics::PRIMARY_BORDER)
                } else {
                    (metrics::SECONDARY_SIZE, metrics::SECONDARY_BORDER)
                };
                let outer = inner + 2.0 * rim;
                div()
                    .absolute()
                    .left(px(handle.position.x * geometry.canvas_side - outer / 2.0))
                    .top(px(handle.position.y * geometry.canvas_side - outer / 2.0))
                    .size(px(outer))
                    .rounded_full()
                    .border(px(rim))
                    .border_color(point_border)
                    .bg(core_color_to_rgba(handle.color))
            })
            .collect::<Vec<_>>();
        let schemes = [
            (
                "theme-scheme-system",
                IconRole::Sparkles,
                t!("theme-system"),
                ThemeScheme::System,
            ),
            (
                "theme-scheme-light",
                IconRole::Sun,
                t!("theme-light"),
                ThemeScheme::Light,
            ),
            (
                "theme-scheme-dark",
                IconRole::WeatherMoon,
                t!("theme-dark"),
                ThemeScheme::Dark,
            ),
        ]
        .map(|(id, role, label, scheme)| {
            self.button(
                id,
                role,
                label,
                ThemeEdit::Scheme(scheme),
                ButtonLook::Editor,
                true,
                value.scheme == scheme,
                &colors,
                &theme,
                window,
                cx,
            )
        });
        let mut actions = vec![];
        if !primary_only {
            actions.push(self.button(
                "theme-add-point",
                IconRole::Add,
                t!("theme-add"),
                ThemeEdit::AddPoint(Point::default()),
                ButtonLook::Editor,
                can_add,
                false,
                &colors,
                &theme,
                window,
                cx,
            ));
        }
        actions.push(self.button(
            "theme-remove-point",
            IconRole::Remove,
            t!("theme-remove"),
            ThemeEdit::RemovePoint(0),
            ButtonLook::Plain,
            can_remove,
            false,
            &colors,
            &theme,
            window,
            cx,
        ));
        if !primary_only {
            actions.push(self.button(
                "theme-harmony",
                IconRole::Options,
                t!("theme-harmony"),
                ThemeEdit::CycleHarmony,
                ButtonLook::Editor,
                can_harmonize,
                false,
                &colors,
                &theme,
                window,
                cx,
            ));
        }
        let measure_board = Rc::clone(&self.board);
        let primary = display
            .points
            .first()
            .filter(|_| display.point_count > 0)
            .map_or(Point { x: 0.5, y: 0.5 }, |handle| handle.position);
        let board_display = display.clone();
        let board =
            div()
                .id("workspace-theme-board")
                .role(gpui::Role::Slider)
                .aria_label(t!("theme-canvas"))
                .track_focus(&self.board_focus)
                .relative()
                .flex_none()
                .w(side)
                .h(side)
                .overflow_hidden()
                .rounded(theme.resolve_radius(
                    (tokens::RADIUS - tokens::BOARD_RADIUS_INSET).max(Pixels::ZERO),
                ))
                .bg(colors.board)
                .child(
                    svg()
                        .path(DOTS)
                        .text_color(colors.dots)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(DOTS_EXTENT),
                )
                .child(
                    canvas(
                        move |bounds, _, _| measure_board.set(bounds),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .children(handles)
                .when(display.point_count == 0, |board| {
                    board.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .font_family(theme.typography.family.clone())
                            .text_size(theme.scale_font(tokens::HINT_SIZE))
                            .text_color(colors.foreground)
                            .child(t!("theme-canvas-hint")),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.press_board(&board_display, event, window, cx);
                    }),
                )
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    this.board_key(primary, event, cx);
                }))
                .child(
                    div()
                        .absolute()
                        .top(tokens::SCHEME_TOP)
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .when(rtl, Styled::flex_row_reverse)
                                .gap(tokens::BUTTON_GAP)
                                .children(schemes),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(tokens::ACTION_BOTTOM)
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .when(rtl, Styled::flex_row_reverse)
                                .gap(tokens::BUTTON_GAP)
                                .children(actions),
                        ),
                );

        // Preset page: chevrons around a grid of swatches.
        let columns = geometry.preset_columns.min(preset_count).max(1);
        let swatches = self.swatches(first_preset, preset_count, primary_only);
        let swatch_side = px(metrics::SWATCH_SIZE);
        let rows = swatches
            .chunks(columns)
            .enumerate()
            .map(|(row, chunk)| {
                div()
                    .flex()
                    .when(rtl, Styled::flex_row_reverse)
                    .children((0..columns).map(|column| {
                        let cell = div().flex_1().flex().justify_center();
                        let Some(swatch) = chunk.get(column).copied() else {
                            return cell;
                        };
                        let index = first_preset + row * columns + column;
                        let focus = self.stops.handle(("workspace-theme-preset", index), cx);
                        let ring = keyboard_focused(&focus, window);
                        cell.child(
                            div()
                                .id(("workspace-theme-preset", index))
                                .role(gpui::Role::Button)
                                .aria_label(t!("theme-preset"))
                                .track_focus(&focus)
                                .on_key_down(keep_space)
                                .on_hover(tooltip(
                                    &self.session,
                                    ("workspace-theme-preset", index),
                                    t!("theme-preset"),
                                ))
                                .relative()
                                .size(swatch_side)
                                .rounded_full()
                                .bg(swatch.base)
                                .when_some(swatch.glows, |tile, [start, end]| {
                                    tile.child(
                                        svg()
                                            .path(SWATCH_START)
                                            .text_color(start)
                                            .absolute()
                                            .inset_0()
                                            .size(swatch_side),
                                    )
                                    .child(
                                        svg()
                                            .path(SWATCH_END)
                                            .text_color(end)
                                            .absolute()
                                            .inset_0()
                                            .size(swatch_side),
                                    )
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.apply(ThemeEdit::Preset(index), cx);
                                }))
                                .when(ring, |tile| tile.child(FocusRing::new(swatch_side / 2.0))),
                        )
                    }))
            })
            .collect::<Vec<_>>();
        let (previous_role, next_role) = if rtl {
            (IconRole::ChevronRight, IconRole::ChevronLeft)
        } else {
            (IconRole::ChevronLeft, IconRole::ChevronRight)
        };
        let page = div()
            .flex()
            .items_center()
            .when(rtl, Styled::flex_row_reverse)
            .child(self.button(
                "theme-previous-page",
                previous_role,
                t!("theme-previous"),
                ThemeEdit::PreviousPage,
                ButtonLook::Page,
                previous_page,
                false,
                &colors,
                &theme,
                window,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(px(metrics::PADDING))
                    .flex()
                    .flex_col()
                    .gap(tokens::BUTTON_GAP)
                    .children(rows),
            )
            .child(self.button(
                "theme-next-page",
                next_role,
                t!("theme-next"),
                ThemeEdit::NextPage,
                ButtonLook::Page,
                next_page,
                false,
                &colors,
                &theme,
                window,
                cx,
            ));

        // Opacity: track, wave and growing thumb.
        let has_points = value.point_count > 0;
        let wave_progress = if has_points {
            progress(value.opacity)
        } else {
            1.0
        };
        let dial_size = px(metrics::DIAL_SIZE_REM * metrics::REFERENCE_FONT_SIZE);
        let thumb_w = tokens::THUMB_WIDTH + tokens::THUMB_GROWTH * wave_progress;
        let thumb_h = tokens::THUMB_HEIGHT + tokens::THUMB_GROWTH * wave_progress;
        let thumb_at = if rtl {
            1.0 - wave_progress
        } else {
            wave_progress
        };
        let measure_opacity = Rc::clone(&self.opacity);
        let current_opacity = value.opacity;
        let opacity = div()
            .id("workspace-theme-opacity")
            .role(gpui::Role::Slider)
            .aria_label(t!("theme-opacity"))
            .track_focus(&self.opacity_focus)
            .relative()
            .h(dial_size)
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .absolute()
                    .left(tokens::OPACITY_TRACK_INSET_START)
                    .right(tokens::OPACITY_TRACK_INSET_END)
                    .top((dial_size - tokens::OPACITY_TRACK_HEIGHT) / 2.0)
                    .h(tokens::OPACITY_TRACK_HEIGHT)
                    .rounded(theme.resolve_radius(tokens::OPACITY_TRACK_HEIGHT / 2.0))
                    .bg(colors.opacity_track),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        measure_opacity.set(bounds);
                        bounds
                    },
                    move |_, bounds, window, _| {
                        paint_wave(bounds, wave_progress, colors, rtl, window);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when(has_points, |slider| {
                slider
                    .child(
                        div()
                            .absolute()
                            .top(px((f32::from(dial_size) - thumb_h) / 2.0))
                            .left(relative(thumb_at))
                            .ml(px(-thumb_at * thumb_w))
                            .w(px(thumb_w))
                            .h(px(thumb_h))
                            .rounded(theme.resolve_radius(px(thumb_w / 2.0)))
                            .bg(colors.thumb),
                    )
                    .when(keyboard_focused(&self.opacity_focus, window), |slider| {
                        slider.child(
                            FocusRing::new(theme.resolve_radius(tokens::BUTTON_RADIUS))
                                .margin(SLIDER_MARGIN, Pixels::ZERO),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.press_opacity(current_opacity, rtl, event, window, cx);
                        }),
                    )
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        this.range_key(
                            MIN_OPACITY,
                            MAX_OPACITY,
                            rtl,
                            ThemeEdit::Opacity,
                            event,
                            cx,
                        );
                    }))
            });

        // Texture dial: centre, grain, ticks and the turning handle.
        let (ticks, texture_max) = {
            let dial = f32::from(dial_size);
            let count = tokens::DIAL_DOTS as f32;
            let ticks = (0..tokens::DIAL_DOTS)
                .map(|index| {
                    let angle = index as f32 / count * TAU - TAU / 4.0;
                    let lit = (index as f32) < value.texture * count;
                    div()
                        .absolute()
                        .left(px(
                            dial / 2.0 * (1.0 + angle.cos()) - tokens::DIAL_DOT_SIZE / 2.0
                        ))
                        .top(px(
                            dial / 2.0 * (1.0 + angle.sin()) - tokens::DIAL_DOT_SIZE / 2.0
                        ))
                        .size(px(tokens::DIAL_DOT_SIZE))
                        .rounded_full()
                        .bg(colors.dial_dots)
                        .opacity(if lit {
                            1.0
                        } else {
                            tokens::DIAL_INACTIVE_OPACITY
                        })
                })
                .collect::<Vec<_>>();
            let steps = TEXTURE_STEPS as f32;
            (ticks, (steps - 1.0) / steps)
        };
        let center_size = f32::from(dial_size) * tokens::DIAL_INNER_FRACTION;
        let center_inset = px((f32::from(dial_size) - center_size) / 2.0);
        let center_stroke = if self.texture_focus.is_focused(window) || high_contrast {
            colors.foreground
        } else {
            theme.palette.tab_separator
        };
        let measure_dial = Rc::clone(&self.dial);
        let texture = value.texture;
        let handler_radius = f32::from(theme.resolve_radius(px(tokens::DIAL_HANDLER_RADIUS)));
        let handler_color = colors.dial_handler;
        let dial = div()
            .id("workspace-theme-texture")
            .role(gpui::Role::Slider)
            .aria_label(t!("theme-texture"))
            .track_focus(&self.texture_focus)
            .relative()
            .flex_none()
            .size(dial_size)
            .child(
                div()
                    .absolute()
                    .left(center_inset)
                    .top(center_inset)
                    .size(px(center_size))
                    .rounded_full()
                    .border_1()
                    .border_color(center_stroke)
                    .bg(linear_gradient(
                        45.0,
                        linear_color_stop(gpui::transparent_black(), 0.0),
                        linear_color_stop(colors.hover, 1.0),
                    )),
            )
            .child(
                img(ImageSource::Resource(Resource::Embedded(DIAL_GRAIN.into())))
                    .absolute()
                    .left(center_inset)
                    .top(center_inset)
                    .size(px(center_size))
                    .rounded_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(texture),
            )
            .children(ticks)
            .child(
                canvas(
                    move |bounds, _, _| {
                        measure_dial.set(bounds);
                        bounds
                    },
                    move |_, bounds, window, _| {
                        paint_handler(bounds, texture, handler_radius, handler_color, window);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.press_texture(event, window, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                this.range_key(0.0, texture_max, false, ThemeEdit::Texture, event, cx);
            }));
        let controls = if geometry.stacked_controls {
            div()
                .flex()
                .flex_col()
                .gap(tokens::ROW_GAP)
                .child(div().flex().child(opacity))
                .child(div().flex().justify_center().child(dial))
        } else {
            div()
                .flex()
                .when(rtl, Styled::flex_row_reverse)
                .gap(px(metrics::CONTROL_GAP_REM * metrics::REFERENCE_FONT_SIZE))
                .child(opacity)
                .child(dial)
        }
        .mx(px(metrics::PADDING))
        .mb(tokens::ROW_GAP);
        let card = div()
            .flex()
            .flex_col()
            .gap(tokens::ROW_GAP)
            .rounded(theme.resolve_radius(tokens::CONTROLS_CARD_RADIUS))
            .border(px(metrics::CONTROLS_BORDER_WIDTH))
            .pt(tokens::CONTROLS_CARD_PADDING_TOP)
            .pb(tokens::CONTROLS_CARD_PADDING_BOTTOM)
            .px(px(metrics::CONTROLS_PADDING_INLINE))
            .map(|card| {
                if high_contrast {
                    card.bg(theme.palette.overlay)
                        .border_color(theme.palette.icon)
                } else {
                    card.bg(linear_gradient(
                        135.0,
                        linear_color_stop(colors.controls_card_top, 0.0),
                        linear_color_stop(colors.controls_card_bottom, 1.0),
                    ))
                    .border_color(colors.controls_card_border)
                }
            })
            .child(page)
            .child(controls);

        // While a drag owns the pointer, follow it anywhere in the window.
        let drag_value = value;
        let tracker = self.drag.is_some().then(|| {
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let moves = view.clone();
                    let theme = drag_value.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            drop(moves.update(cx, |this, cx| {
                                this.drag_to(event, &theme, rtl, window, cx);
                            }));
                        }
                    });
                    let ups = view.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                            drop(ups.update(cx, ThemeEditor::end_drag));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });

        let content = div()
            .flex()
            .flex_col()
            .gap(tokens::ROW_GAP)
            .p(px(metrics::PADDING))
            .child(board)
            .child(card);
        let serial = match self.key {
            EditorKey::Theme(generation) => generation,
            EditorKey::Boost(serial) | EditorKey::Workspace(serial) => u64::from(serial),
        };
        let content = match &self.fade {
            Some(fade) => fade.wrap(content, serial),
            None => content.into_any_element(),
        };
        div()
            .id("workspace-theme-editor")
            .role(gpui::Role::Dialog)
            .aria_label(t!("theme-editor"))
            .track_focus(&self.root)
            .on_key_down(navigate)
            .relative()
            .size_full()
            .overflow_y_scroll()
            .child(content)
            .children(tracker)
            .into_any_element()
    }
}
