//! Text that wraps at words, for questions and other prose.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{IndentAdjustment, LineFragment, TextSystem};

use super::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, Font, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Range, Role, SharedString, Stop, TextAlign, TextInput,
    TextInputElement, Window, accesskit, build_text_runs, fill,
    multiline::{CodeLayout, CodeLine},
    point, px,
};
use crate::spell_check::SpellError;

/// Keeps the caret behind the last letter of a full line in the field.
const CARET_ROOM: Pixels = px(2.0);

/// The height of a line of prose at `font_size`.
#[must_use]
pub fn prose_line_height(font_size: Pixels) -> Pixels {
    (font_size * 1.25).ceil().max(px(1.0))
}

/// How many lines `text` takes at `width`, counted up to `limit`.
#[must_use]
pub fn prose_line_count(
    text: &str,
    font: &Font,
    font_size: Pixels,
    width: Pixels,
    limit: usize,
    system: &Arc<TextSystem>,
) -> usize {
    let mut count = 0;
    each_line(text, font, font_size, width, system, |_| {
        count += 1;
        count < limit
    });
    count
}

/// Calls `line` with the start of every line until it returns false.
fn each_line(
    text: &str,
    font: &Font,
    font_size: Pixels,
    width: Pixels,
    system: &Arc<TextSystem>,
    mut line: impl FnMut(usize) -> bool,
) {
    let width = (width - CARET_ROOM).max(px(1.0));
    let mut wrapper = system.line_wrapper(font.clone(), font_size);
    let mut start = 0;
    for paragraph in text.split('\n') {
        if !line(start) {
            return;
        }
        let fragments = [LineFragment::text(paragraph)];
        for boundary in wrapper.wrap_line(&fragments, width, IndentAdjustment::NoIndent) {
            if !line(start + boundary.ix) {
                return;
            }
        }
        start += paragraph.len() + 1;
    }
}

/// Where the lines of the shown text start, and what it was wrapped with.
#[derive(Clone)]
struct Wraps {
    text: SharedString,
    font: Font,
    font_size: Pixels,
    width: Pixels,
    starts: Rc<[usize]>,
}

impl Wraps {
    /// The line with the caret. At a wrap that's the line below it.
    fn line_of(&self, caret: usize) -> usize {
        self.starts
            .partition_point(|start| *start <= caret)
            .saturating_sub(1)
    }

    /// The text of a line, without the break that ends it.
    fn range(&self, line: usize) -> Range<usize> {
        let start = self.starts.get(line).copied().unwrap_or(self.text.len());
        let end = self.starts.get(line + 1).map_or(self.text.len(), |next| {
            let breaks = self.text.as_bytes().get(next - 1) == Some(&b'\n');
            next - usize::from(breaks)
        });
        start..end.max(start)
    }

    fn slice(&self, line: usize) -> &str {
        self.text.get(self.range(line)).unwrap_or_default()
    }

    fn wrapped(&self, line: usize) -> bool {
        self.starts
            .get(line + 1)
            .is_some_and(|next| *next == self.range(line).end)
    }
}

/// The wrapped lines of the last frame.
#[derive(Default)]
pub(super) struct ProseCache(RefCell<Option<Wraps>>);

impl ProseCache {
    fn wraps(
        &self,
        text: &SharedString,
        font: &Font,
        font_size: Pixels,
        width: Pixels,
        system: &Arc<TextSystem>,
    ) -> Wraps {
        let mut cached = self.0.borrow_mut();
        if let Some(wraps) = cached.as_ref().filter(|wraps| {
            wraps.width == width
                && wraps.font_size == font_size
                && wraps.font == *font
                && wraps.text == *text
        }) {
            return wraps.clone();
        }
        let mut starts = Vec::new();
        each_line(text, font, font_size, width, system, |start| {
            starts.push(start);
            true
        });
        let wraps = Wraps {
            text: text.clone(),
            font: font.clone(),
            font_size,
            width,
            starts: starts.into(),
        };
        *cached = Some(wraps.clone());
        wraps
    }
}

/// A caret movement by lines as they show on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineMove {
    Up,
    Down,
    Start,
    End,
}

impl TextInput {
    /// Turns the field into one that wraps and keeps line breaks. Its owner
    /// gives it the height for its lines; more lines scroll.
    pub fn set_prose(&mut self, cx: &mut Context<Self>) {
        self.multiline = Some(super::multiline::Multiline::Prose);
        cx.notify();
    }

    /// Whether the caret has no line above it, or below it, to go to.
    #[must_use]
    pub fn on_edge_line(&self, below: bool) -> bool {
        let cached = self.prose.0.borrow();
        let Some(wraps) = cached
            .as_ref()
            .filter(|wraps| wraps.text.as_ref() == self.value)
        else {
            return true;
        };
        let line = wraps.line_of(self.caret());
        if below {
            line + 1 >= wraps.starts.len()
        } else {
            line == 0
        }
    }

    /// Where the caret goes. Without a current layout it stays.
    pub(super) fn line_target(&self, step: LineMove, window: &Window) -> usize {
        let caret = self.caret();
        let cached = self.prose.0.borrow();
        let Some(wraps) = cached
            .as_ref()
            .filter(|wraps| wraps.text.as_ref() == self.value)
        else {
            return caret;
        };
        let line = wraps.line_of(caret);
        let range = wraps.range(line);
        let next = match step {
            LineMove::Start => return range.start,
            // Past the end of a wrapped line, the caret would show below it.
            LineMove::End if wraps.wrapped(line) => return self.prev_char_boundary(range.end),
            LineMove::End => return range.end,
            LineMove::Up if line == 0 => return caret,
            LineMove::Up => line - 1,
            LineMove::Down if line + 1 >= wraps.starts.len() => return caret,
            LineMove::Down => line + 1,
        };
        let shape = |line: usize| {
            let text = wraps.slice(line).to_owned();
            let runs = build_text_runs(
                text.len(),
                &wraps.font,
                gpui::rgba(0),
                None,
                &[],
                gpui::rgba(0),
            );
            window
                .text_system()
                .shape_line(text.into(), wraps.font_size, &runs, None)
        };
        let x = shape(line).x_for_index(caret - range.start);
        let target = wraps.range(next);
        let mut index = target.start + shape(next).closest_index_for_x(x);
        if index == target.end && wraps.wrapped(next) {
            index = self.prev_char_boundary(index);
        }
        while !self.value.is_char_boundary(index) {
            index -= 1;
        }
        index
    }
}

/// The spelling errors that touch one line, counted from its start.
fn errors_in(errors: &[SpellError], line: &Range<usize>) -> Vec<SpellError> {
    errors
        .iter()
        .filter(|error| error.range.start < line.end && error.range.end > line.start)
        .map(|error| SpellError {
            range: error.range.start.saturating_sub(line.start)
                ..error.range.end.min(line.end) - line.start,
            ..error.clone()
        })
        .collect()
}

pub(super) struct ProseInputElement(pub(super) TextInputElement);

impl Element for ProseInputElement {
    type RequestLayoutState = ();
    type PrepaintState = CodeLayout;

    fn id(&self) -> Option<ElementId> {
        self.0.id()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::MultilineTextInput)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.0.write_a11y_info(node);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.0.request_layout(id, inspector, window, cx)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "positive viewport divided by finite line height"
    )]
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> CodeLayout {
        let element = &self.0;
        let input = element.input.read(cx);
        let line_height = prose_line_height(element.font_size);
        let visible = ((f32::from(bounds.size.height) / f32::from(line_height)) + 0.01)
            .floor()
            .max(1.0) as usize;
        let empty = input.value.is_empty();
        let text = if empty {
            element.placeholder.clone()
        } else {
            element.value.clone()
        };
        let wraps = input.prose.wraps(
            &text,
            &element.font,
            element.font_size,
            bounds.size.width,
            cx.text_system(),
        );
        let caret = input.caret();
        let at = (caret, input.value.len());
        let last = wraps.starts.len().saturating_sub(visible);
        let mut first = input.first_code_line.get().min(last);
        if input.last_code_caret.replace(at) != at {
            let line = wraps.line_of(caret);
            first = first.min(line).max(line.saturating_sub(visible - 1));
        }
        input.first_code_line.set(first);

        let ink = if empty {
            element.placeholder_color
        } else {
            element.ink
        };
        let mut top = bounds.origin.y;
        // A half line below the last whole one shows that the text goes on.
        let lines = (first..wraps.starts.len())
            .take(if empty { 1 } else { visible + 1 })
            .map(|line| {
                let range = wraps.range(line);
                let slice = wraps.slice(line);
                let marked = input.marked_range.as_ref().and_then(|marked| {
                    let start = marked.start.max(range.start);
                    let end = marked.end.min(range.end);
                    (end > start).then(|| start - range.start..end - range.start)
                });
                let errors = if empty || input.marked_range.is_some() {
                    Vec::new()
                } else {
                    errors_in(&input.spell_errors, &range)
                };
                let runs = build_text_runs(
                    slice.len(),
                    &element.font,
                    ink,
                    marked.as_ref(),
                    &errors,
                    element.squiggle_color,
                );
                let shape = window.text_system().shape_line(
                    SharedString::from(slice.to_owned()),
                    element.font_size,
                    &runs,
                    None,
                );
                let row = CodeLine {
                    start: range.start,
                    top,
                    wrapped: wraps.wrapped(line),
                    shape,
                };
                top += line_height;
                row
            })
            .collect::<Vec<_>>();
        let layout = CodeLayout {
            text: element.value.clone(),
            bounds,
            line_height,
            scroll_x: px(0.0),
            lines: lines.into(),
        };
        self.0.caret.prepaint(window, cx);
        layout
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        layout: &mut CodeLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        let element = &self.0;
        let input = element.input.read(cx);
        let focus = input.focus_handle.clone();
        let empty = input.value.is_empty();
        let selection = input.selection.clone();
        let cached = Rc::clone(&input.code_layout);
        let caret_link = input.caret_link.clone();
        let text = (input.caret(), input.value.len());
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, element.input.clone()),
            cx,
        );
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if !selection.is_empty() {
                for area in layout.range_bounds(selection.clone()) {
                    window.paint_quad(fill(area, element.selection_bg));
                }
            }
            for line in layout.lines.iter() {
                drop(line.shape.paint(
                    point(bounds.origin.x, line.top),
                    layout.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                ));
            }
        });
        let shows_caret = selection.is_empty() && focus.is_focused(window);
        let caret = shows_caret
            .then(|| layout.range_bounds(selection).next())
            .flatten();
        caret_link.set(caret.map(|caret| Stop {
            text,
            bounds: caret - bounds.origin,
            ink: element.ink,
        }));
        self.0.caret.paint(window, cx);
        // The placeholder isn't text that a pointer can select.
        *cached.borrow_mut() = (!empty).then(|| layout.clone());
    }
}
