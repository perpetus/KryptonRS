//! A small window that shows how a look draws its frame, tabs and buttons.

use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, Pixels, RenderOnce, Rgba, Window, canvas, point, px, quad, size,
    transparent_black,
};

use crate::{
    ActiveTheme as _, CornerStyle,
    color::with_opacity,
    look::{CaptionShape, Look},
    tokens::{chrome::Radii, look_preview::LOOK_PREVIEW},
};

/// A picture of a look in the window's light or dark mode. It fills its
/// parent's width, up to its own.
#[derive(IntoElement)]
pub struct LookPreview {
    look: Look,
    /// The desktop, whose window buttons every look keeps.
    system: Look,
}

impl LookPreview {
    #[must_use]
    pub const fn new(look: Look, system: Look) -> Self {
        Self { look, system }
    }
}

impl RenderOnce for LookPreview {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let contrast = theme.system.high_contrast;
        let palette = if contrast {
            theme.palette
        } else {
            self.look.palette(theme.appearance)
        };
        let style = self.look.style();
        let radii = style.map_or(Radii::KRYPTON, |style| style.corners.radii());
        let painter = Painter {
            frame: palette.window_background,
            page: palette.page_background,
            ink: palette.text,
            accent: if contrast {
                theme.palette.text
            } else {
                theme
                    .system
                    .accent
                    .unwrap_or_else(|| style.map_or(theme.accent, |s| s.accent))
            },
            captions: self.system.style().map(|style| style.captions.shape),
            window: radii.card,
            row: radii.tab,
            button: style.map_or(radii.button, |style| style.corners.button),
            corners: theme.customization.corners,
        };
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| painter.paint(bounds, window),
        )
        .flex_none()
        .w_full()
        .min_w_0()
        .max_w(px(LOOK_PREVIEW.width))
        .aspect_ratio(LOOK_PREVIEW.width / LOOK_PREVIEW.height)
    }
}

struct Painter {
    frame: Rgba,
    page: Rgba,
    ink: Rgba,
    accent: Rgba,
    /// `None` for Krypton's own look.
    captions: Option<CaptionShape>,
    window: Pixels,
    row: Pixels,
    button: Pixels,
    corners: CornerStyle,
}

/// Paints rectangles given in the picture's own units.
struct Canvas<'a> {
    window: &'a mut Window,
    bounds: Bounds<Pixels>,
    scale: f32,
}

impl Canvas<'_> {
    fn block(&mut self, [x, y, width, height]: [f32; 4], radius: f32, fill: Rgba, stroke: Rgba) {
        let scale = self.scale;
        let outline = if stroke.a > 0.0 { 1.0 } else { 0.0 };
        self.window.paint_quad(quad(
            Bounds::new(
                self.bounds.origin + point(px(x * scale), px(y * scale)),
                size(px(width * scale), px(height * scale)),
            ),
            px(radius.min(width.min(height) / 2.0) * scale),
            fill,
            px(outline),
            stroke,
            BorderStyle::Solid,
        ));
    }
}

impl Painter {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let p = &LOOK_PREVIEW;
        let scale = f32::from(bounds.size.width) / p.width;
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let mut canvas = Canvas {
            window,
            bounds,
            scale,
        };
        let none = Rgba::from(transparent_black());
        let corner = |radius: Pixels| f32::from(self.corners.resolve(radius)) * p.corner_scale;
        let faint = |opacity: f32| with_opacity(self.ink, self.ink.a * opacity);

        canvas.block(
            [0.0, 0.0, p.width, p.height],
            corner(self.window),
            self.frame,
            faint(p.stroke_opacity),
        );
        self.paint_captions(&mut canvas);

        // Three tabs, the first one open.
        let row_width = p.sidebar - p.inset * 2.0;
        let mut y = p.bar + p.inset;
        for (index, length) in [0.8, 0.6, 0.7].into_iter().enumerate() {
            if index == 0 {
                canvas.block(
                    [p.inset, y, row_width, p.row],
                    corner(self.row),
                    faint(p.row_opacity),
                    none,
                );
            }
            canvas.block(
                [
                    p.inset + p.line,
                    y + (p.row - p.line) / 2.0,
                    (row_width - p.line * 2.0) * length,
                    p.line,
                ],
                p.line,
                faint(p.text_opacity),
                none,
            );
            y += p.row + p.line;
        }

        // The page, with two lines of text over a button.
        let page = [
            p.sidebar,
            p.bar,
            p.width - p.sidebar - p.inset,
            p.height - p.bar - p.inset,
        ];
        canvas.block(
            page,
            corner(self.window),
            self.page,
            faint(p.stroke_opacity),
        );
        let [left, top, width, height] = page;
        let left = left + p.inset * 2.0;
        for (line, length) in [0.6, 0.4].into_iter().enumerate() {
            canvas.block(
                [
                    left,
                    top + p.inset * 2.0 + p.row * if line == 0 { 0.0 } else { 0.8 },
                    width * length,
                    p.line,
                ],
                p.line,
                faint(p.text_opacity),
                none,
            );
        }
        canvas.block(
            [
                left,
                top + height - p.inset * 2.0 - p.button_height,
                p.button_width,
                p.button_height,
            ],
            corner(self.button),
            self.accent,
            none,
        );
    }

    fn paint_captions(&self, canvas: &mut Canvas<'_>) {
        let p = &LOOK_PREVIEW;
        let none = Rgba::from(transparent_black());
        let faint = |opacity: f32| with_opacity(self.ink, self.ink.a * opacity);
        let step = p.caption + p.caption_gap;
        let top = (p.bar - p.caption) / 2.0;
        let from_right =
            |index: f32| step.mul_add(-(3.0 - index), p.width - p.inset + p.caption_gap);
        match self.captions {
            Some(CaptionShape::Dots {
                close,
                minimize,
                maximize,
                ..
            }) => {
                let mut x = p.inset + p.caption_gap;
                for color in [close, minimize, maximize] {
                    canvas.block([x, top, p.caption, p.caption], p.caption, color, none);
                    x += step;
                }
            }
            Some(CaptionShape::Filled { .. }) => {
                for index in [0.0, 1.0, 2.0] {
                    let disc = [from_right(index), top, p.caption, p.caption];
                    canvas.block(disc, p.caption, faint(p.row_opacity * 2.0), none);
                }
            }
            // A line, a square and a cross: at this size, three short marks.
            Some(CaptionShape::Plain { .. }) | None => {
                let mark = p.caption - 1.0;
                let middle = top + p.caption / 2.0;
                let ink = faint(p.text_opacity * 1.6);
                canvas.block([from_right(0.0), middle, mark, 1.0], 0.0, ink, none);
                canvas.block([from_right(1.0), top, mark, mark], 0.0, none, ink);
                canvas.block([from_right(2.0), top, mark, mark], mark, ink, none);
            }
        }
    }
}
