//! Headings set with tracking, whose words can move on their own.
//!
//! The scene's text element has no letter spacing, so a heading shapes its
//! words once and places their glyphs itself: greedy lines, one word apart.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, Font, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, Rgba, ShapedLine, SharedString, Style, TextRun, Window,
    font, point, px, size,
};

use super::part::Pose;

/// The words of a heading, shaped for one font and size.
struct Shaped {
    text: SharedString,
    font: Font,
    size: Pixels,
    words: Vec<ShapedLine>,
    space: Pixels,
}

/// Keeps a heading's shaping between frames.
#[derive(Clone, Default)]
pub(super) struct TitleCache(Rc<RefCell<Option<Shaped>>>);

#[derive(Clone)]
pub(super) struct TitleStyle {
    pub family: SharedString,
    pub size: Pixels,
    /// Least line height, as a multiple of the font size.
    pub line_height: f32,
    /// Thousandths of the font size added after each glyph.
    pub tracking: f32,
    /// The gap between words, or the font's own space.
    pub gap: Option<Pixels>,
    pub color: Rgba,
    pub centered: bool,
    pub right_to_left: bool,
}

pub(super) struct Title {
    cache: TitleCache,
    text: SharedString,
    style: TitleStyle,
    poses: Vec<Pose>,
    lines: Rc<RefCell<Lines>>,
}

/// Where each word starts, from the block's top left.
#[derive(Default)]
struct Lines {
    width: Pixels,
    words: Vec<Placed>,
    height: Pixels,
}

struct Placed {
    word: usize,
    /// The word's glyphs from this one, up to the next placed piece.
    glyph: usize,
    glyphs: usize,
    advance: Pixels,
    x: Pixels,
    y: Pixels,
}

/// The number of words a heading animates separately.
pub(super) fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

impl Title {
    pub(super) fn new(cache: &TitleCache, text: SharedString, style: TitleStyle) -> Self {
        Self {
            cache: cache.clone(),
            text,
            style,
            poses: Vec::new(),
            lines: Rc::default(),
        }
    }

    /// Draws each word in its own pose.
    pub(super) fn poses(mut self, poses: Vec<Pose>) -> Self {
        self.poses = poses;
        self
    }

    fn shape(&self, window: &Window) {
        let mut face = font(self.style.family.clone());
        face.weight = FontWeight::BOLD;
        let mut cache = self.cache.0.borrow_mut();
        if cache.as_ref().is_some_and(|shaped| {
            shaped.text == self.text && shaped.font == face && shaped.size == self.style.size
        }) {
            return;
        }
        let shape = |word: &str| {
            let run = TextRun {
                len: word.len(),
                font: face.clone(),
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(
                SharedString::from(word.to_owned()),
                self.style.size,
                &[run],
                None,
            )
        };
        let words = self.text.split_whitespace().map(shape).collect();
        let space = shape(" ").width;
        *cache = Some(Shaped {
            text: self.text.clone(),
            font: face,
            size: self.style.size,
            words,
            space,
        });
    }
}

/// Lays `shaped` out within `width`.
fn place(shaped: &Shaped, style: &TitleStyle, width: Pixels) -> Lines {
    let tracking = style.size * (style.tracking / 1000.0);
    let gap = style.gap.unwrap_or(shaped.space + tracking);
    let mut lines = Lines {
        width,
        ..Lines::default()
    };
    let mut first = 0;
    let mut used = Pixels::ZERO;
    let line_height = shaped
        .words
        .iter()
        .map(|word| word.ascent + word.descent)
        .fold(style.size * style.line_height, Pixels::max);
    for (index, word) in shaped.words.iter().enumerate() {
        let glyphs = glyphs(word);
        let advance = word.width + tracking * glyphs.len() as f32;
        if advance > width && glyphs.len() > 1 {
            // A script without spaces, or a word wider than the block: wrap
            // between glyphs.
            if lines.words.len() > first {
                end_line(&mut lines, first, used, style, line_height);
                first = lines.words.len();
                used = Pixels::ZERO;
            }
            let mut start = 0;
            let mut from = Pixels::ZERO;
            let piece = |start: usize, from: Pixels, end: usize| {
                let to = glyphs.get(end).copied().unwrap_or(word.width);
                to - from + tracking * (end - start) as f32
            };
            for end in 1..=glyphs.len() {
                let last = end == glyphs.len();
                if !last && piece(start, from, end + 1) <= width {
                    continue;
                }
                used = piece(start, from, end);
                lines.words.push(Placed {
                    word: index,
                    glyph: start,
                    glyphs: end - start,
                    advance: used,
                    x: Pixels::ZERO,
                    y: Pixels::ZERO,
                });
                if !last {
                    end_line(&mut lines, first, used, style, line_height);
                    first = lines.words.len();
                    used = Pixels::ZERO;
                    start = end;
                    from = glyphs.get(end).copied().unwrap_or(word.width);
                }
            }
            continue;
        }
        let begins_line = lines.words.len() == first;
        if !begins_line && used + gap + advance > width {
            end_line(&mut lines, first, used, style, line_height);
            first = lines.words.len();
            used = Pixels::ZERO;
        }
        if lines.words.len() > first {
            used += gap;
        }
        lines.words.push(Placed {
            word: index,
            glyph: 0,
            glyphs: glyphs.len(),
            advance,
            x: used,
            y: Pixels::ZERO,
        });
        used += advance;
    }
    if lines.words.len() > first {
        end_line(&mut lines, first, used, style, line_height);
    }
    lines
}

/// The horizontal start of every glyph in paint order.
fn glyphs(word: &ShapedLine) -> Vec<Pixels> {
    word.runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.position.x))
        .collect()
}

/// Aligns the words from `first` on and moves below them.
fn end_line(
    lines: &mut Lines,
    first: usize,
    used: Pixels,
    style: &TitleStyle,
    line_height: Pixels,
) {
    let shift = if style.centered {
        (lines.width - used).max(Pixels::ZERO) / 2.0
    } else {
        Pixels::ZERO
    };
    let (width, y) = (lines.width, lines.height);
    for word in lines.words.iter_mut().skip(first) {
        let x = word.x + shift;
        word.y = y;
        word.x = if style.right_to_left {
            width - x - word.advance
        } else {
            x
        };
    }
    lines.height += line_height;
}

impl Element for Title {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        self.shape(window);
        let cache = self.cache.clone();
        let style = self.style.clone();
        let lines = Rc::clone(&self.lines);
        let layout = Style {
            size: size(gpui::relative(1.0).into(), gpui::Length::Auto),
            ..Style::default()
        };
        let id = window.request_measured_layout(layout, move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                AvailableSpace::MinContent => Pixels::ZERO,
                AvailableSpace::MaxContent => px(f32::MAX),
            });
            let cache = cache.0.borrow();
            let Some(shaped) = cache.as_ref() else {
                return size(Pixels::ZERO, Pixels::ZERO);
            };
            let placed = place(shaped, &style, width);
            let height = placed.height;
            if width < px(f32::MAX) {
                *lines.borrow_mut() = placed;
                size(width, height)
            } else {
                size(Pixels::ZERO, height)
            }
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
        // Layout may have measured other widths since the one it chose.
        if (self.lines.borrow().width - bounds.size.width).abs() > px(0.5)
            && let Some(shaped) = self.cache.0.borrow().as_ref()
        {
            *self.lines.borrow_mut() = place(shaped, &self.style, bounds.size.width);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let cache = self.cache.0.borrow();
        let Some(shaped) = cache.as_ref() else {
            return;
        };
        let tracking = self.style.size * (self.style.tracking / 1000.0);
        for placed in &self.lines.borrow().words {
            let Some(word) = shaped.words.get(placed.word) else {
                continue;
            };
            let pose = self.poses.get(placed.word).copied().unwrap_or(Pose::REST);
            if pose.opacity <= 0.0 {
                continue;
            }
            let line_height =
                (word.ascent + word.descent).max(self.style.size * self.style.line_height);
            let baseline = (line_height - word.ascent - word.descent) / 2.0 + word.ascent;
            let origin =
                bounds.origin + point(placed.x + px(pose.x), placed.y + baseline + px(pose.y));
            let color = Hsla::from(self.style.color).opacity(pose.opacity.min(1.0));
            let glyphs = word
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.font_id, glyph)));
            let start = glyphs
                .clone()
                .nth(placed.glyph)
                .map_or(Pixels::ZERO, |(_, glyph)| glyph.position.x);
            for (index, (font_id, glyph)) in
                glyphs.skip(placed.glyph).take(placed.glyphs).enumerate()
            {
                let at = origin
                    + point(
                        glyph.position.x - start + tracking * index as f32,
                        glyph.position.y,
                    );
                let painted = if glyph.is_emoji {
                    window.paint_emoji(at, font_id, glyph.id, self.style.size)
                } else {
                    window.paint_glyph(at, font_id, glyph.id, self.style.size, color)
                };
                if let Err(error) = painted {
                    log::warn!("onboarding: a heading glyph could not be drawn: {error}");
                    return;
                }
            }
        }
    }
}
