//! DirectWrite-shaped `CharacterEllipsis` text trimming.
//!
//! GPUI's built-in `.truncate()` sums unkerned per-grapheme widths and drops
//! trailing whitespace (`line_wrapper.rs:254-295`), which diverges from
//! DirectWrite/XAML `TextTrimming="CharacterEllipsis"`. This module shapes
//! candidate lines through GPUI's text system (DirectWrite on Windows) and
//! steps strictly along the shaped line's own cluster boundaries
//! (`ShapedGlyph::index`) so the cut lands at the last whole cluster that still
//! fits with `…` (U+2026) in the same font and size, never splitting combining
//! sequences, ZWJ emoji, or flag clusters.
//!
//! # Caching requirement on hot paths
//!
//! Trimming shapes 2–4 candidate lines when a string overflows `max_width`.
//! Views that render repeatedly (tab rows, headers, address text) **must not**
//! call [`truncate_character_ellipsis`] uncached in `render`; retain an
//! [`EllipsisCache`] in view state so the trimmed [`SharedString`] is
//! recomputed only when `(text, max_width, font, font_size)` changes.

use gpui::{Font, Hsla, Pixels, SharedString, TextRun, Window, px};

/// Unicode horizontal ellipsis (`U+2026`) used by DirectWrite/XAML trimming.
const ELLIPSIS: &str = "\u{2026}";

/// Single cached trimming entry keyed by the exact shaping inputs.
#[derive(Clone, Debug)]
struct CacheEntry {
    text: SharedString,
    max_width: Pixels,
    font_size: Pixels,
    font: Font,
    trimmed: SharedString,
}

impl CacheEntry {
    fn matches(&self, text: &str, max_width: Pixels, font_size: Pixels, font: &Font) -> bool {
        self.max_width == max_width
            && self.font_size == font_size
            && self.text.as_ref() == text
            && &self.font == font
    }
}

/// Small bounded cache for DirectWrite-shaped `CharacterEllipsis` results.
///
/// Recomputes only when `(text, max_width, font_size, font)` changes and reuses
/// the resulting [`SharedString`] and internal cluster-boundary scratch buffer
/// across frames.
#[derive(Clone, Debug)]
pub struct EllipsisCache {
    entries: Vec<CacheEntry>,
    capacity: usize,
    boundaries: Vec<usize>,
}

impl Default for EllipsisCache {
    fn default() -> Self {
        Self::single()
    }
}

impl EllipsisCache {
    /// Creates a single-entry cache suitable for one label (such as the address
    /// bar or a workspace header).
    #[must_use]
    pub const fn single() -> Self {
        Self {
            entries: Vec::new(),
            capacity: 1,
            boundaries: Vec::new(),
        }
    }

    /// Creates a bounded cache suitable for a list of visible rows (such as a
    /// tab list).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            entries: Vec::with_capacity(capacity),
            capacity,
            boundaries: Vec::new(),
        }
    }

    /// Clears all cached entries while keeping allocated capacity.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns the DirectWrite-trimmed [`SharedString`] for `text`, reusing a
    /// cached result when `(text, max_width, font_size, font)` matches.
    #[must_use]
    pub fn truncate(
        &mut self,
        text: &SharedString,
        max_width: Pixels,
        font_size: Pixels,
        font: &Font,
        color: Hsla,
        window: &Window,
    ) -> SharedString {
        if let Some(pos) = self
            .entries
            .iter()
            .position(|entry| entry.matches(text.as_ref(), max_width, font_size, font))
        {
            if pos > 0
                && let Some(prefix) = self.entries.get_mut(..=pos)
            {
                prefix.rotate_right(1);
            }
            if let Some(hit) = self.entries.first() {
                return hit.trimmed.clone();
            }
        }

        let trimmed = truncate_with_scratch(
            text,
            max_width,
            font_size,
            font,
            color,
            window,
            &mut self.boundaries,
        );

        let entry = CacheEntry {
            text: text.clone(),
            max_width,
            font_size,
            font: font.clone(),
            trimmed: trimmed.clone(),
        };
        if self.entries.len() == self.capacity {
            self.entries.pop();
        }
        self.entries.insert(0, entry);
        trimmed
    }
}

/// Trims `text` with a trailing `…` so its DirectWrite-shaped advance width is
/// at most `max_width`.
///
/// Steps strictly along DirectWrite's shaped cluster starts (`ShapedGlyph::index`)
/// and preserves spaces before the ellipsis if they fit (matching DirectWrite's
/// `DWRITE_TRIMMING_GRANULARITY_CHARACTER` rule rather than stripping trailing
/// whitespace).
///
/// Prefer [`EllipsisCache::truncate`] inside `render` paths.
#[must_use]
pub fn truncate_character_ellipsis(
    text: &SharedString,
    max_width: Pixels,
    font_size: Pixels,
    font: &Font,
    color: Hsla,
    window: &Window,
) -> SharedString {
    let mut boundaries = Vec::new();
    truncate_with_scratch(
        text,
        max_width,
        font_size,
        font,
        color,
        window,
        &mut boundaries,
    )
}

fn truncate_with_scratch(
    text: &SharedString,
    max_width: Pixels,
    font_size: Pixels,
    font: &Font,
    color: Hsla,
    window: &Window,
    boundaries: &mut Vec<usize>,
) -> SharedString {
    let raw = text.as_ref();
    if raw.is_empty() || max_width <= px(0.0) {
        return SharedString::default();
    }

    let text_system = window.text_system();
    let make_run = |len: usize| TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };

    let shaped = text_system.shape_line(text.clone(), font_size, &[make_run(raw.len())], None);
    if shaped.width <= max_width {
        return text.clone();
    }

    let ellipsis_str = SharedString::new_static(ELLIPSIS);
    let ellipsis_line = text_system.shape_line(
        ellipsis_str.clone(),
        font_size,
        &[make_run(ELLIPSIS.len())],
        None,
    );
    if ellipsis_line.width >= max_width {
        return ellipsis_str;
    }

    // Collect DirectWrite's cluster start byte offsets from the shaped runs so
    // refinement never splits combining sequences, ZWJ emoji, or flag clusters.
    boundaries.clear();
    boundaries.push(0);
    for run in &shaped.runs {
        for glyph in &run.glyphs {
            if glyph.index <= raw.len() && raw.is_char_boundary(glyph.index) {
                boundaries.push(glyph.index);
            }
        }
    }
    boundaries.push(raw.len());
    boundaries.sort_unstable();
    boundaries.dedup();

    let target_x = max_width - ellipsis_line.width;
    let approx = shaped.closest_index_for_x(target_x).min(raw.len());
    let mut idx = match boundaries.binary_search(&approx) {
        Ok(pos) => pos,
        Err(insert_pos) => insert_pos.saturating_sub(1),
    };
    // Exclude the full-length sentinel since the un-trimmed string already
    // exceeded `max_width`.
    let max_prefix_idx = boundaries.len().saturating_sub(2);
    idx = idx.min(max_prefix_idx);

    // Refine upward/downward against the actual shaped `prefix + "…"` line so
    // kerning and shaping across the final glyph and `…` match DirectWrite.
    let mut candidate_buf = String::with_capacity(raw.len() + ELLIPSIS.len());
    let mut fits = |byte_end: usize| -> bool {
        let Some(prefix) = raw.get(..byte_end) else {
            return false;
        };
        candidate_buf.clear();
        candidate_buf.push_str(prefix);
        candidate_buf.push_str(ELLIPSIS);
        let len = candidate_buf.len();
        let line = text_system.shape_line(
            SharedString::from(candidate_buf.clone()),
            font_size,
            &[make_run(len)],
            None,
        );
        line.width <= max_width
    };

    let boundary_at = |i: usize| boundaries.get(i).copied().unwrap_or(0);
    if fits(boundary_at(idx)) {
        // Advance to the furthest whole cluster that still fits with `…`.
        while idx < max_prefix_idx && fits(boundary_at(idx + 1)) {
            idx += 1;
        }
    } else {
        // Step back by whole clusters until `prefix + "…"` fits inside `max_width`.
        while idx > 0 {
            idx -= 1;
            if fits(boundary_at(idx)) {
                break;
            }
        }
    }

    let cut = boundary_at(idx);
    let prefix = raw.get(..cut).unwrap_or("");
    candidate_buf.clear();
    candidate_buf.push_str(prefix);
    candidate_buf.push_str(ELLIPSIS);
    SharedString::from(candidate_buf)
}
