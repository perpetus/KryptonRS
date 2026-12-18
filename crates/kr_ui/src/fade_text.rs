//! GPU alpha-ramped `FADE_TAIL` text element matching the host tab strip's
//! `RenderText::ApplyFadeEffects` (`ui/gfx/render_text.cc:72-80, 107-125,
//! 1943-1981`) with zero `…` ellipsis and zero per-frame allocation.
//!
//! Unlike an opaque background-colour overlay, per-glyph alpha modulation with
//! a clip mask works identically over transparent, hovered, active, acrylic,
//! mica, and gradient tab backgrounds.
//!
//! Shaped lines are cached in [`FadeTextCache`] keyed by `(text, font_size,
//! font)` so animating tab widths never re-shape text.

use gpui::{
    App, Bounds, ContentMask, Element, ElementId, Font, GlobalElementId, Hsla, InspectorElementId,
    LayoutId, Pixels, Point, Rgba, ShapedLine, SharedString, Style, TextRun, Window, point, px,
    size,
};

/// Minimum fade target alpha at zero width (`kAlphaAtZeroWidth = 51 / 255.0`,
/// `ui/gfx/render_text.cc:122`).
const ALPHA_AT_ZERO_WIDTH: f32 = 51.0 / 255.0;

#[derive(Clone)]
struct CachedLine {
    text: SharedString,
    font_size: Pixels,
    font: Font,
    line: ShapedLine,
}

impl CachedLine {
    fn matches(&self, text: &str, font_size: Pixels, font: &Font) -> bool {
        self.font_size == font_size && self.text.as_ref() == text && &self.font == font
    }
}

#[derive(Clone)]
struct CharWidthEntry {
    font_size: Pixels,
    font: Font,
    three_chars: f32,
    four_chars: f32,
}

/// Bounded cache of shaped lines for [`FadeText`] so width changes and frame
/// ticks reuse existing glyph layouts without allocating or re-shaping.
#[derive(Default)]
pub struct FadeTextCache {
    lines: Vec<CachedLine>,
    capacity: usize,
    char_widths: Option<CharWidthEntry>,
}

impl FadeTextCache {
    /// Creates a bounded cache sized for a visible tab strip.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            lines: Vec::with_capacity(capacity),
            capacity,
            char_widths: None,
        }
    }

    /// Clears all cached entries while keeping allocated capacity.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.char_widths = None;
    }

    /// Returns the shaped line and expected 3-/4-character widths for `text`.
    ///
    /// Lines are always shaped with opaque white so the cached glyph layout is
    /// independent of hover/active/opacity colour changes; colour and alpha are
    /// applied strictly at paint time.
    #[must_use]
    pub fn shape(
        &mut self,
        text: &SharedString,
        font_size: Pixels,
        font: &Font,
        window: &Window,
    ) -> (ShapedLine, f32, f32) {
        let (three_chars, four_chars) = self.expected_char_widths(font_size, font, window);

        if let Some(pos) = self
            .lines
            .iter()
            .position(|entry| entry.matches(text.as_ref(), font_size, font))
        {
            if pos > 0
                && let Some(prefix) = self.lines.get_mut(..=pos)
            {
                prefix.rotate_right(1);
            }
            if let Some(hit) = self.lines.first() {
                return (hit.line.clone(), three_chars, four_chars);
            }
        }

        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(text.clone(), font_size, &[run], None);
        let entry = CachedLine {
            text: text.clone(),
            font_size,
            font: font.clone(),
            line: line.clone(),
        };
        if self.lines.len() == self.capacity {
            self.lines.pop();
        }
        self.lines.insert(0, entry);
        (line, three_chars, four_chars)
    }

    fn expected_char_widths(
        &mut self,
        font_size: Pixels,
        font: &Font,
        window: &Window,
    ) -> (f32, f32) {
        if let Some(entry) = self.char_widths.as_ref()
            && entry.font_size == font_size
            && &entry.font == font
        {
            return (entry.three_chars, entry.four_chars);
        }
        let measure = |sample: &'static str| {
            let run = TextRun {
                len: sample.len(),
                font: font.clone(),
                color: gpui::white(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            f32::from(
                window
                    .text_system()
                    .layout_line(sample, font_size, &[run], None)
                    .width,
            )
        };
        let three = measure("nnn");
        let four = measure("nnnn");
        self.char_widths = Some(CharWidthEntry {
            font_size,
            font: font.clone(),
            three_chars: three,
            four_chars: four,
        });
        (three, four)
    }
}

/// Computes the tail fade width matching `CalculateFadeGradientWidth`
/// (`ui/gfx/render_text.cc:72-80`).
#[must_use]
fn fade_gradient_width(display_width: f32, expected_three_chars: f32) -> f32 {
    if display_width <= 0.0 || expected_three_chars <= 0.0 {
        return 0.0;
    }
    expected_three_chars.min((display_width / 3.0).round())
}

/// Computes the minimum fade-edge alpha matching `CreateFadeShader`
/// (`ui/gfx/render_text.cc:116-125`).
#[must_use]
fn min_fade_alpha(display_width: f32, expected_four_chars: f32) -> f32 {
    if expected_four_chars <= 0.0 || display_width >= expected_four_chars {
        return 0.0;
    }
    (1.0 - (display_width / expected_four_chars).max(0.0)) * ALPHA_AT_ZERO_WIDTH
}

/// Single-line text element that clips cleanly and fades its tail alpha on the
/// GPU without inserting `…`.
pub struct FadeText {
    line: ShapedLine,
    color: Hsla,
    font_size: Pixels,
    line_height: Pixels,
    expected_three_chars: f32,
    expected_four_chars: f32,
    rtl: bool,
}

impl FadeText {
    /// Creates a tail-fading text element from a cached shaped line.
    #[must_use]
    pub fn new(
        line: ShapedLine,
        color: Rgba,
        font_size: Pixels,
        line_height: Pixels,
        expected_three_chars: f32,
        expected_four_chars: f32,
    ) -> Self {
        Self {
            line,
            color: color.into(),
            font_size,
            line_height,
            expected_three_chars,
            expected_four_chars,
            rtl: false,
        }
    }

    /// Mirrors the fade ramp to the leading edge for RTL strips.
    #[must_use]
    pub const fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    /// Multiplies the text alpha by `opacity` (e.g. for sleeping tabs).
    #[must_use]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.color.a *= opacity.clamp(0.0, 1.0);
        self
    }
}

impl Element for FadeText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = self.line_height.into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        if width <= 0.0 || height <= 0.0 || self.color.a <= 0.0 || self.line.runs.is_empty() {
            return;
        }

        let line_w = f32::from(self.line.width);
        let baseline_y = bounds.origin.y
            + ((bounds.size.height - self.line.ascent - self.line.descent) / 2.0)
            + self.line.ascent;
        let line_origin_x = if self.rtl && line_w > width {
            bounds.origin.x + bounds.size.width - self.line.width
        } else {
            bounds.origin.x
        };

        let overflow = line_w > width + 0.5;
        let grad_w = if overflow {
            fade_gradient_width(width, self.expected_three_chars)
        } else {
            0.0
        };
        let target_min_alpha = if overflow {
            min_fade_alpha(width, self.expected_four_chars)
        } else {
            1.0
        };

        let bounds_left = f32::from(bounds.origin.x);
        let bounds_right = bounds_left + width;
        let fade_start = if self.rtl {
            bounds_left + grad_w
        } else {
            bounds_right - grad_w
        };
        let base_color = self.color;

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for run in &self.line.runs {
                let glyphs = &run.glyphs[..];
                for (i, glyph) in glyphs.iter().enumerate() {
                    let gx = f32::from(line_origin_x + glyph.position.x);
                    let gy = baseline_y + glyph.position.y;
                    let glyph_right = if let Some(next) = glyphs.get(i + 1) {
                        f32::from(line_origin_x + next.position.x)
                    } else {
                        f32::from(line_origin_x) + line_w
                    };
                    if glyph_right < bounds_left - 1.0 || gx > bounds_right + 1.0 {
                        continue;
                    }
                    let center = f32::midpoint(gx, glyph_right);
                    let fade_factor = if grad_w <= 0.0 {
                        1.0
                    } else if self.rtl {
                        if center >= fade_start {
                            1.0
                        } else {
                            let t = ((center - bounds_left) / grad_w).clamp(0.0, 1.0);
                            target_min_alpha + (1.0 - target_min_alpha) * t
                        }
                    } else if center <= fade_start {
                        1.0
                    } else {
                        let t = ((bounds_right - center) / grad_w).clamp(0.0, 1.0);
                        target_min_alpha + (1.0 - target_min_alpha) * t
                    };

                    let in_fade = grad_w > 0.0
                        && if self.rtl {
                            gx < fade_start && glyph_right > bounds_left
                        } else {
                            glyph_right > fade_start && gx < bounds_right
                        };

                    if glyph.is_emoji {
                        drop(window.paint_emoji(
                            point(px(gx), gy),
                            run.font_id,
                            glyph.id,
                            self.font_size,
                        ));
                        continue;
                    }

                    // For very wide glyphs spanning a large share of the fade
                    // zone, split into thin clipped slices so the tail ramp
                    // stays smooth without allocating or building textures.
                    let glyph_w = (glyph_right - gx).max(0.0);
                    if in_fade && glyph_w > grad_w * 0.35 && glyph_w > 4.0 {
                        const SLICES: usize = 4;
                        let slice_w = glyph_w / SLICES as f32;
                        for s in 0..SLICES {
                            let sx0 = (gx + s as f32 * slice_w).max(bounds_left);
                            let sx1 = (gx + (s + 1) as f32 * slice_w).min(bounds_right);
                            if sx1 <= sx0 {
                                continue;
                            }
                            let sc = f32::midpoint(sx0, sx1);
                            let sf = if self.rtl {
                                let t = ((sc - bounds_left) / grad_w).clamp(0.0, 1.0);
                                target_min_alpha + (1.0 - target_min_alpha) * t
                            } else {
                                let t = ((bounds_right - sc) / grad_w).clamp(0.0, 1.0);
                                target_min_alpha + (1.0 - target_min_alpha) * t
                            };
                            let mut color = base_color;
                            color.a *= sf;
                            let slice_bounds = Bounds::new(
                                point(px(sx0), bounds.origin.y),
                                size(px(sx1 - sx0), bounds.size.height),
                            );
                            window.with_content_mask(
                                Some(ContentMask {
                                    bounds: slice_bounds,
                                }),
                                |window| {
                                    drop(window.paint_glyph(
                                        Point::new(px(gx), gy),
                                        run.font_id,
                                        glyph.id,
                                        self.font_size,
                                        color,
                                    ));
                                },
                            );
                        }
                    } else {
                        let mut color = base_color;
                        color.a *= fade_factor;
                        drop(window.paint_glyph(
                            Point::new(px(gx), gy),
                            run.font_id,
                            glyph.id,
                            self.font_size,
                            color,
                        ));
                    }
                }
            }
        });
    }
}
