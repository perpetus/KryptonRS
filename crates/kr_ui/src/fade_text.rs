//! GPU alpha-ramped `FADE_TAIL` text element matching the host tab strip's
//! `RenderText::ApplyFadeEffects` (`ui/gfx/render_text.cc:72-80, 107-125,
//! 1943-1981`) with zero `…` ellipsis and zero per-frame allocation.
//!
//! The glyph shader evaluates opacity at each pixel, including colour glyphs
//! such as emoji. The same ramp works over solid and translucent tab surfaces.
//!
//! Shaped lines are cached in [`FadeTextCache`] keyed by `(text, font_size,
//! font)` so animating tab widths never re-shape text.

use std::{collections::HashMap, sync::Arc};

use gpui::{
    App, Bounds, ContentMask, DevicePixels, Element, ElementId, Font, FontId, GlobalElementId,
    GlyphId, Hsla, InspectorElementId, LayoutId, LineLayout, Pixels, Rgba, SharedString, Style,
    TextRun, Window, point, px,
};

/// Minimum fade target alpha at zero width (`kAlphaAtZeroWidth = 51 / 255.0`,
/// `ui/gfx/render_text.cc:122`).
const ALPHA_AT_ZERO_WIDTH: f32 = 51.0 / 255.0;

#[derive(Clone)]
struct CachedLine {
    line: Arc<LineLayout>,
    /// The cache's clock when the line was last drawn.
    used: u64,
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
    lines: HashMap<SharedString, CachedLine>,
    font_size: Pixels,
    font: Option<Font>,
    capacity: usize,
    /// Counts lookups, so the line left unused longest makes room.
    clock: u64,
    char_widths: Option<CharWidthEntry>,
}

impl FadeTextCache {
    /// Creates a bounded cache sized for a visible tab strip.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            lines: HashMap::with_capacity(capacity),
            font_size: Pixels::ZERO,
            font: None,
            capacity,
            clock: 0,
            char_widths: None,
        }
    }

    /// Clears all cached entries while keeping allocated capacity.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.font = None;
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
    ) -> (Arc<LineLayout>, f32, f32) {
        let (three_chars, four_chars) = self.expected_char_widths(font_size, font, window);
        if self.font_size != font_size || self.font.as_ref() != Some(font) {
            self.lines.clear();
            self.font_size = font_size;
            self.font = Some(font.clone());
        }

        self.clock = self.clock.wrapping_add(1);
        if let Some(hit) = self.lines.get_mut(text.as_ref()) {
            hit.used = self.clock;
            return (Arc::clone(&hit.line), three_chars, four_chars);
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
            .layout_line(text.clone(), font_size, &[run], None);
        let capacity = self.capacity.max(1);
        if self.lines.len() >= capacity
            && let Some(oldest) = self
                .lines
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone())
        {
            self.lines.remove(&oldest);
        }
        self.lines.insert(
            text.clone(),
            CachedLine {
                line: Arc::clone(&line),
                used: self.clock,
            },
        );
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
#[derive(Clone)]
pub struct FadeText {
    line: Arc<LineLayout>,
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
        line: Arc<LineLayout>,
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

    fn visit_visible_glyphs(
        &self,
        bounds: Bounds<Pixels>,
        mut visit: impl FnMut(gpui::Point<Pixels>, FontId, GlyphId, bool),
    ) {
        let baseline = bounds.origin.y
            + ((bounds.size.height - self.line.ascent - self.line.descent) / 2.0)
            + self.line.ascent;
        let x0 = if self.rtl && self.line.width > bounds.size.width {
            bounds.right() - self.line.width
        } else {
            bounds.left()
        };
        for run in &self.line.runs {
            for (index, glyph) in run.glyphs.iter().enumerate() {
                let x = x0 + glyph.position.x;
                let right = run
                    .glyphs
                    .get(index + 1)
                    .map_or(x0 + self.line.width, |next| x0 + next.position.x);
                if right < bounds.left() - px(1.0) || x > bounds.right() + px(1.0) {
                    continue;
                }
                visit(
                    point(x, baseline + glyph.position.y),
                    run.font_id,
                    glyph.id,
                    glyph.is_emoji,
                );
            }
        }
    }

    /// Whether the bitmap from another instance has the same glyph geometry.
    #[must_use]
    pub fn same_mask_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.line, &other.line)
            && self.color == other.color
            && self.font_size == other.font_size
            && self.line_height == other.line_height
            && self.rtl == other.rtl
            && self.expected_three_chars.to_bits() == other.expected_three_chars.to_bits()
            && self.expected_four_chars.to_bits() == other.expected_four_chars.to_bits()
    }

    /// Rasterizes the clipped line into a reusable grayscale mask for an
    /// effect that composites over this text when the compositor is unavailable.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "finite logical glyph bounds are snapped and sampled in device pixels"
    )]
    pub fn rasterize_mask(
        &self,
        bounds: Bounds<Pixels>,
        buffer: &mut Vec<u8>,
        window: &Window,
    ) -> Bounds<DevicePixels> {
        let scale = window.scale_factor();
        let snap = |value: Pixels| {
            let position = f32::from(value) * scale;
            let whole = position.abs().floor();
            let fraction = position.abs() - whole;
            (whole + if fraction > 0.5 { 1.0 } else { 0.0 }).copysign(position) as i32
        };
        let (left, top) = (snap(bounds.left()), snap(bounds.top()));
        let (right, bottom) = (
            snap(bounds.right()).max(left),
            snap(bounds.bottom()).max(top),
        );
        let width = (right - left) as usize;
        let height = (bottom - top) as usize;
        buffer.resize(width * height, 0);
        buffer.fill(0);
        let device = Bounds::from_corners(
            point(DevicePixels(left), DevicePixels(top)),
            point(DevicePixels(right), DevicePixels(bottom)),
        );
        if width == 0 || height == 0 {
            return device;
        }

        let max_width = f32::from(bounds.size.width);
        let fade_width = fade_gradient_width(max_width, self.expected_three_chars);
        let floor = min_fade_alpha(max_width, self.expected_four_chars);
        let tail_fades = f32::from(self.line.width) > max_width + 0.5;
        self.visit_visible_glyphs(bounds, |origin, font, glyph, emoji| {
            let Ok((glyph_bounds, glyph_mask)) =
                window.rasterize_glyph_mask(origin, font, glyph, self.font_size, emoji)
            else {
                return;
            };
            let stride = glyph_bounds.size.width.0 as usize;
            if stride == 0 {
                return;
            }
            let glyph_x = glyph_bounds.origin.x.0;
            let glyph_y = glyph_bounds.origin.y.0;
            let clipped_left = left.max(glyph_x);
            let clipped_right = right.min(glyph_x + glyph_bounds.size.width.0);
            if clipped_left >= clipped_right {
                return;
            }
            let src_start = (clipped_left - glyph_x) as usize;
            let dst_start = (clipped_left - left) as usize;
            let columns = (clipped_right - clipped_left) as usize;
            let first_row = top.max(glyph_y);
            let last_row = bottom.min(glyph_y + glyph_bounds.size.height.0);
            if first_row >= last_row {
                return;
            }
            let rows = (last_row - first_row) as usize;
            let src = glyph_mask
                .chunks_exact(stride)
                .skip((first_row - glyph_y) as usize)
                .take(rows);
            let dst = buffer
                .chunks_exact_mut(width)
                .skip((first_row - top) as usize)
                .take(rows);
            for (src, dst) in src.zip(dst) {
                let src = src.iter().skip(src_start).take(columns);
                let dst = dst.iter_mut().skip(dst_start).take(columns);
                for (column, (&glyph_alpha, dst)) in src.zip(dst).enumerate() {
                    let fade = if tail_fades && fade_width > 0.0 {
                        let x = (clipped_left as f32 + column as f32 + 0.5) / scale;
                        let distance = if self.rtl {
                            x - f32::from(bounds.left())
                        } else {
                            f32::from(bounds.right()) - x
                        };
                        floor + (1.0 - floor) * (distance / fade_width).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let alpha = (f32::from(glyph_alpha) / 255.0)
                        * fade
                        * if emoji { 1.0 } else { self.color.a };
                    *dst = (f32::from(*dst) * (1.0 - alpha) + 255.0 * alpha).round() as u8;
                }
            }
        });
        device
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
        let bounds_right = f32::from(bounds.right());
        let paint_line = |window: &mut Window| {
            self.visit_visible_glyphs(bounds, |origin, font, glyph, emoji| {
                if emoji {
                    drop(window.paint_emoji(origin, font, glyph, self.font_size));
                } else {
                    drop(window.paint_glyph(origin, font, glyph, self.font_size, self.color));
                }
            });
        };
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if line_w <= width + 0.5 {
                paint_line(window);
                return;
            }
            let fade_width = fade_gradient_width(width, self.expected_three_chars);
            let minimum_alpha = min_fade_alpha(width, self.expected_four_chars);
            if self.rtl {
                window.with_glyph_fade(
                    bounds.origin.x..bounds.origin.x + px(fade_width),
                    minimum_alpha,
                    1.0,
                    paint_line,
                );
            } else {
                window.with_glyph_fade(
                    px(bounds_right - fade_width)..px(bounds_right),
                    1.0,
                    minimum_alpha,
                    paint_line,
                );
            }
        });
    }
}
