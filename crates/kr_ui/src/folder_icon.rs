//! Layered animated folder icon (ported from `folder_icon.cpp:22-287`).
//!
//! Draws the exact 27×27 vector geometry (`BackFill`, `BackShade`, `FrontFill`,
//! `FrontShade`, custom emblem or Live Folder RSS/GitHub provider mark, and
//! 3-dot active indicator) with KryptonUI's skewed scale+translate open
//! transform (`FOLDER` tokens and `FOLDER_MOTION` cubic-bezier).

use std::f32::consts::PI;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, App, Bounds, ElementId, Hsla, IntoElement, PathBuilder, Pixels,
    Point, RenderOnce, Rgba, ShapedLine, SharedString, TextAlign, TransformationMatrix, Window,
    canvas, div, linear_color_stop, linear_gradient, point, px, size,
};

use crate::color::{mix, with_opacity};
use crate::tokens::motion::curves::FOLDER_MOTION;
use crate::tokens::tabs::FOLDER;
use crate::{ActiveTheme as _, Appearance};

/// Live-folder provider artwork shown on the front face when no custom glyph
/// overrides it (`folder_icon.cpp:134-156`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LiveFolderProviderKind {
    #[default]
    None,
    Rss,
    GitHub,
}

/// Layered folder icon element (`FolderIcon` in `folder_icon.hpp`).
#[derive(IntoElement)]
pub struct FolderIcon {
    id: ElementId,
    open: bool,
    active: bool,
    glyph: Option<SharedString>,
    provider: LiveFolderProviderKind,
    size: Pixels,
    accent: Option<Rgba>,
    animate: bool,
}

impl FolderIcon {
    /// Creates a folder icon with a stable element `id` (from the folder's
    /// model id, so animation state tracks the folder across list reorders).
    #[must_use]
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            open: false,
            active: false,
            glyph: None,
            provider: LiveFolderProviderKind::None,
            size: FOLDER.size,
            accent: None,
            animate: true,
        }
    }

    /// Sets whether the folder is expanded (`open = true`) or collapsed.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Sets whether the folder contains the active tab (shows 3 dots when
    /// collapsed, crossfading with the emblem per `folder_icon.cpp:258-274`).
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Sets an optional custom emblem glyph or emoji on the front flap.
    #[must_use]
    pub fn glyph(mut self, glyph: Option<impl Into<SharedString>>) -> Self {
        self.glyph = glyph.map(Into::into);
        self
    }

    /// Sets the Live Folder provider emblem (RSS or GitHub).
    #[must_use]
    pub fn provider(mut self, provider: LiveFolderProviderKind) -> Self {
        self.provider = provider;
        self
    }

    /// Overrides the square icon dimension in DIPs (defaults to `FOLDER.size`).
    #[must_use]
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    /// Overrides the workspace/folder accent colour (defaults to `theme.accent`).
    #[must_use]
    pub fn accent(mut self, accent: Rgba) -> Self {
        self.accent = Some(accent);
        self
    }

    /// Enables or disables the open/close transition animation.
    #[must_use]
    pub fn animate(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }
}

#[derive(Clone, Copy)]
struct FolderColors {
    rear: Rgba,
    front: Rgba,
    stroke: Rgba,
    shade_opacity: f32,
}

impl FolderColors {
    fn resolve(
        accent: Rgba,
        dark: bool,
        high_contrast: bool,
        live: bool,
        pill: Rgba,
        text: Rgba,
    ) -> Self {
        if high_contrast {
            return Self {
                rear: pill,
                front: pill,
                stroke: text,
                shade_opacity: 0.0,
            };
        }
        let rear = mix(
            if dark {
                FOLDER.back_dark
            } else {
                FOLDER.back_light
            },
            accent,
            FOLDER.back_accent,
        );
        let front = mix(
            accent,
            if dark { FOLDER.black } else { FOLDER.white },
            if dark {
                FOLDER.front_dark_mix
            } else {
                FOLDER.front_light_mix
            },
        );
        let primary = if dark {
            mix(FOLDER.branding_dark, accent, FOLDER.primary_dark_weight)
        } else {
            mix(accent, FOLDER.black, FOLDER.stroke_light_mix)
        };
        // Live folders retain their accent-based outline (`folder_icon.cpp:177-183`).
        let stroke = if dark {
            mix(
                FOLDER.stroke_dark,
                if live { accent } else { primary },
                FOLDER.stroke_dark_mix,
            )
        } else {
            primary
        };
        Self {
            rear,
            front,
            stroke,
            shade_opacity: FOLDER.shade_opacity,
        }
    }
}

/// Exact 2D projection of KryptonUI's `Matrix4x4` open transform
/// (`folder_icon.cpp:83-94`).
#[derive(Clone, Copy)]
struct FlapTransform {
    origin: Point<Pixels>,
    unit: f32,
    scale: f32,
    skew: f32,
    tx: f32,
    ty: f32,
}

impl FlapTransform {
    fn new(bounds: Bounds<Pixels>, open_progress: f32, is_back: bool) -> Self {
        let unit =
            f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / FOLDER.view_box;
        let shrink = 1.0 - FOLDER.open_scale;
        let scale = 1.0 - open_progress * shrink;
        let side = if is_back { 1.0 } else { -1.0 };
        let skew_rad = FOLDER.open_skew * PI / 180.0;
        let skew = side * (open_progress * skew_rad).tan();
        let x_shift = if is_back {
            FOLDER.back_x
        } else {
            FOLDER.front_x
        };
        let tx = open_progress * x_shift + skew * open_progress * FOLDER.open_y;
        let ty = open_progress * FOLDER.open_y;
        Self {
            origin: bounds.origin,
            unit,
            scale,
            skew,
            tx,
            ty,
        }
    }

    fn sprite_matrix(self, device_scale: f32) -> TransformationMatrix {
        let shear = self.skew * self.scale;
        let origin = self.origin.scale(device_scale);
        let unit = self.unit * device_scale;
        TransformationMatrix {
            rotation_scale: [[self.scale, shear], [0.0, self.scale]],
            translation: [
                self.tx * unit + (1.0 - self.scale) * origin.x.0 - shear * origin.y.0,
                self.ty * unit + (1.0 - self.scale) * origin.y.0,
            ],
        }
    }

    fn pt(self, x: f32, y: f32) -> Point<Pixels> {
        let sx = self.scale * x + self.skew * self.scale * y + self.tx;
        let sy = self.scale * y + self.ty;
        point(
            self.origin.x + px(sx * self.unit),
            self.origin.y + px(sy * self.unit),
        )
    }
}

fn trace_back_path(builder: &mut PathBuilder, tf: FlapTransform) {
    // Exact path from `folder_icon.cpp:27`.
    builder.move_to(tf.pt(8.0, 5.625));
    builder.line_to(tf.pt(11.9473, 5.625));
    builder.cubic_bezier_to(
        tf.pt(13.4316, 6.14551),
        tf.pt(12.4866, 5.625),
        tf.pt(13.0105, 5.80861),
    );
    builder.line_to(tf.pt(14.2881, 6.83105));
    builder.cubic_bezier_to(
        tf.pt(16.5527, 7.625),
        tf.pt(14.9308, 7.34508),
        tf.pt(15.7298, 7.625),
    );
    builder.line_to(tf.pt(20.0, 7.625));
    builder.cubic_bezier_to(
        tf.pt(22.375, 10.0),
        tf.pt(21.3117, 7.625),
        tf.pt(22.375, 8.68832),
    );
    builder.line_to(tf.pt(22.375, 20.0));
    builder.cubic_bezier_to(
        tf.pt(20.0, 22.375),
        tf.pt(22.375, 21.3117),
        tf.pt(21.3117, 22.375),
    );
    builder.line_to(tf.pt(8.0, 22.375));
    builder.cubic_bezier_to(
        tf.pt(5.625, 20.0),
        tf.pt(6.68832, 22.375),
        tf.pt(5.625, 21.3117),
    );
    builder.line_to(tf.pt(5.625, 8.0));
    builder.cubic_bezier_to(
        tf.pt(8.0, 5.625),
        tf.pt(5.625, 6.68832),
        tf.pt(6.68832, 5.625),
    );
    builder.close();
}

fn trace_rounded_rect(
    builder: &mut PathBuilder,
    tf: FlapTransform,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
) {
    // Kappa approximation for quarter-circle cubic Bezier (`4/3 * (sqrt(2) - 1)`).
    const KAPPA: f32 = 0.552_284_8;
    let ctrl = radius * KAPPA;
    let right = left + width;
    let bottom = top + height;
    builder.move_to(tf.pt(left + radius, top));
    builder.line_to(tf.pt(right - radius, top));
    builder.cubic_bezier_to(
        tf.pt(right, top + radius),
        tf.pt(right - radius + ctrl, top),
        tf.pt(right, top + radius - ctrl),
    );
    builder.line_to(tf.pt(right, bottom - radius));
    builder.cubic_bezier_to(
        tf.pt(right - radius, bottom),
        tf.pt(right, bottom - radius + ctrl),
        tf.pt(right - radius + ctrl, bottom),
    );
    builder.line_to(tf.pt(left + radius, bottom));
    builder.cubic_bezier_to(
        tf.pt(left, bottom - radius),
        tf.pt(left + radius - ctrl, bottom),
        tf.pt(left, bottom - radius + ctrl),
    );
    builder.line_to(tf.pt(left, top + radius));
    builder.cubic_bezier_to(
        tf.pt(left + radius, top),
        tf.pt(left, top + radius - ctrl),
        tf.pt(left + radius - ctrl, top),
    );
    builder.close();
}

fn trace_circle(builder: &mut PathBuilder, tf: FlapTransform, cx: f32, cy: f32, r: f32) {
    trace_rounded_rect(builder, tf, cx - r, cy - r, r * 2.0, r * 2.0, r);
}

fn paint_folder_layers(
    bounds: Bounds<Pixels>,
    open_progress: f32,
    dots_opacity: f32,
    colors: FolderColors,
    window: &mut Window,
) {
    let unit = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) / FOLDER.view_box;
    let stroke_px = px(f32::from(FOLDER.stroke_width) * unit);
    let shade = linear_gradient(
        180.0,
        linear_color_stop(with_opacity(FOLDER.white, colors.shade_opacity), 0.0),
        linear_color_stop(with_opacity(FOLDER.black, colors.shade_opacity), 1.0),
    );

    // 1. Back layer (`BackFill` + `BackShade` + stroke).
    let back_tf = FlapTransform::new(bounds, open_progress, true);
    let mut back_fill = PathBuilder::fill();
    trace_back_path(&mut back_fill, back_tf);
    if let Ok(path) = back_fill.build() {
        window.paint_path(path, colors.rear);
    }
    if colors.shade_opacity > 0.0 {
        let mut back_shade = PathBuilder::fill();
        trace_back_path(&mut back_shade, back_tf);
        if let Ok(path) = back_shade.build() {
            window.paint_path(path, shade);
        }
    }
    let mut back_stroke = PathBuilder::stroke(stroke_px);
    trace_back_path(&mut back_stroke, back_tf);
    if let Ok(path) = back_stroke.build() {
        window.paint_path(path, colors.stroke);
    }

    // 2. Front layer (`FrontFill` + `FrontShade` + stroke).
    let front_tf = FlapTransform::new(bounds, open_progress, false);
    let mut front_fill = PathBuilder::fill();
    trace_rounded_rect(&mut front_fill, front_tf, 5.625, 9.625, 16.75, 12.75, 2.375);
    if let Ok(path) = front_fill.build() {
        window.paint_path(path, colors.front);
    }
    if colors.shade_opacity > 0.0 {
        let mut front_shade = PathBuilder::fill();
        trace_rounded_rect(
            &mut front_shade,
            front_tf,
            5.625,
            9.625,
            16.75,
            12.75,
            2.375,
        );
        if let Ok(path) = front_shade.build() {
            window.paint_path(path, shade);
        }
    }
    let mut front_stroke = PathBuilder::stroke(stroke_px);
    trace_rounded_rect(
        &mut front_stroke,
        front_tf,
        5.625,
        9.625,
        16.75,
        12.75,
        2.375,
    );
    if let Ok(path) = front_stroke.build() {
        window.paint_path(path, colors.stroke);
    }

    // 3. Active-folder three dots (`folder_icon.cpp:36-40`: diameter 2.5 at y=14.75).
    if dots_opacity > 0.01 {
        let dot_color = with_opacity(colors.stroke, dots_opacity * colors.stroke.a);
        for cx in [10.0_f32, 14.0, 18.0] {
            let mut dot = PathBuilder::fill();
            trace_circle(&mut dot, front_tf, cx, 16.0, 1.25);
            if let Ok(path) = dot.build() {
                window.paint_path(path, dot_color);
            }
        }
    }
}

#[derive(Clone)]
enum FolderEmblem {
    Text {
        line: Rc<ShapedLine>,
        height: Pixels,
    },
    Svg {
        path: SharedString,
        color: Hsla,
    },
}

impl FolderEmblem {
    fn paint(self, bounds: Bounds<Pixels>, open_progress: f32, window: &mut Window, cx: &mut App) {
        let flap = FlapTransform::new(bounds, open_progress, false);
        let emblem_size = FOLDER.glyph_size * flap.unit;
        let origin = bounds.origin
            + point(
                px(FOLDER.glyph_x * flap.unit),
                px(FOLDER.glyph_y * flap.unit),
            );
        let transform = flap.sprite_matrix(window.scale_factor());
        match self {
            Self::Text { line, height } => {
                let line_origin = origin + point(px(0.0), (emblem_size - height) / 2.0);
                drop(line.paint_transformed(
                    line_origin,
                    height,
                    TextAlign::Center,
                    Some(emblem_size),
                    transform,
                    window,
                    cx,
                ));
            }
            Self::Svg { path, color } => {
                let bounds = Bounds::new(origin, size(emblem_size, emblem_size));
                drop(window.paint_svg(bounds, path, None, transform, color, cx));
            }
        }
    }
}

#[derive(Clone, Copy)]
struct FolderAnimState {
    last_open: bool,
    from_open: f32,
    last_dots: bool,
    from_dots: f32,
    generation: u64,
}

impl RenderOnce for FolderIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.appearance == Appearance::Dark;
        let high_contrast = theme.system.high_contrast;
        let live = self.provider != LiveFolderProviderKind::None;
        let accent = self.accent.unwrap_or(theme.accent);
        let colors = FolderColors::resolve(
            accent,
            dark,
            high_contrast,
            live,
            theme.palette.pill,
            theme.palette.text,
        );
        let icon_family = theme.typography.icon_family.clone();
        let emoji_family = theme.typography.family.clone();
        let chrome_text = theme.chrome_ink.text;

        let target_open = if self.open { 1.0_f32 } else { 0.0_f32 };
        let dots_visible = self.active && !self.open;
        let target_dots = if dots_visible { 1.0_f32 } else { 0.0_f32 };
        let should_animate = self.animate && theme.animations_enabled(cx);
        let duration = theme.duration(FOLDER.motion_ms);

        let state_entity =
            window.use_keyed_state((self.id.clone(), "folder-icon-anim"), cx, |_, _| {
                FolderAnimState {
                    last_open: self.open,
                    from_open: target_open,
                    last_dots: dots_visible,
                    from_dots: target_dots,
                    generation: 0,
                }
            });
        let state = *state_entity.read(cx);
        let (from_open, from_dots, generation) =
            if state.last_open != self.open || state.last_dots != dots_visible {
                let next_from_open = if state.last_open { 1.0 } else { 0.0 };
                let next_from_dots = if state.last_dots { 1.0 } else { 0.0 };
                let next_gen = state.generation.wrapping_add(1);
                state_entity.update(cx, |s, _| {
                    s.last_open = self.open;
                    s.from_open = next_from_open;
                    s.last_dots = dots_visible;
                    s.from_dots = next_from_dots;
                    s.generation = next_gen;
                });
                (next_from_open, next_from_dots, next_gen)
            } else {
                (state.from_open, state.from_dots, state.generation)
            };

        let size = self.size;
        let emblem = if let Some(glyph) = self.glyph.filter(|glyph| !glyph.is_empty()) {
            // Folder glyphs occupy one line, including multi-codepoint emoji.
            let glyph = match glyph.split_once('\n') {
                Some((first, _)) => SharedString::from(first),
                None => glyph,
            };
            let font_size = FOLDER.glyph_size * (f32::from(size) / FOLDER.view_box);
            let mut style = window.text_style();
            style.font_family = if is_fluent_pua(&glyph) {
                icon_family
            } else {
                emoji_family
            };
            style.font_size = font_size.into();
            style.color = colors.stroke.into();
            let run = style.to_run(glyph.len());
            Some(FolderEmblem::Text {
                line: Rc::new(
                    window
                        .text_system()
                        .shape_line(glyph, font_size, &[run], None),
                ),
                height: style.line_height_in_pixels(window.rem_size()),
            })
        } else {
            match self.provider {
                LiveFolderProviderKind::None => None,
                LiveFolderProviderKind::Rss => Some("icons/logo-rss.svg"),
                LiveFolderProviderKind::GitHub => Some("icons/logo-github.svg"),
            }
            .map(|path| FolderEmblem::Svg {
                path: path.into(),
                color: chrome_text.into(),
            })
        };

        let render_at = move |open_p: f32, dots_p: f32| {
            let emblem_opacity = 1.0 - dots_p;
            div()
                .relative()
                .flex_none()
                .size(size)
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            paint_folder_layers(bounds, open_p, dots_p, colors, window);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(emblem_opacity > 0.01, |el| {
                    el.when_some(emblem.clone(), |el, emblem| {
                        el.child(
                            div().absolute().inset_0().opacity(emblem_opacity).child(
                                canvas(
                                    move |_, _, _| emblem,
                                    move |bounds, emblem, window, cx| {
                                        emblem.paint(bounds, open_p, window, cx);
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            ),
                        )
                    })
                })
        };

        if !should_animate || generation == 0 {
            return render_at(target_open, target_dots).into_any_element();
        }

        div()
            .id(self.id)
            .flex_none()
            .size(size)
            .with_animation(
                ("folder-open", generation),
                Animation::new(duration).with_easing(|t| FOLDER_MOTION.evaluate(t)),
                move |container, delta| {
                    let open_p = from_open + (target_open - from_open) * delta;
                    let dots_p = from_dots + (target_dots - from_dots) * delta;
                    container.child(render_at(open_p, dots_p))
                },
            )
            .into_any_element()
    }
}

fn is_fluent_pua(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some('\u{E000}'..='\u{F8FF}')) && chars.next().is_none()
}
