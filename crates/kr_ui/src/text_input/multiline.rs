//! Fields with several lines, and the layout of the code field.

use super::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, Range, Role, ShapedLine, SharedString, Stop,
    TextAlign, TextInput, TextInputElement, Window, accesskit, build_text_runs, fill, point, px,
    size,
};

/// How a field shows more than one line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Multiline {
    /// Code in a fixed-width font. Long lines go on past the edge.
    Code { height: Pixels },
    /// Text that wraps at words, in the height its owner gives it.
    Prose,
}

#[derive(Clone)]
pub(super) struct CodeLine {
    pub(super) start: usize,
    pub(super) top: Pixels,
    /// The next line goes on with the same paragraph.
    pub(super) wrapped: bool,
    pub(super) shape: ShapedLine,
}

#[derive(Clone)]
pub(super) struct CodeLayout {
    pub(super) text: SharedString,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) line_height: Pixels,
    pub(super) scroll_x: Pixels,
    pub(super) lines: std::rc::Rc<[CodeLine]>,
}

impl CodeLayout {
    pub(super) fn index_for_point(&self, point: Point<Pixels>) -> usize {
        let line = self
            .lines
            .iter()
            .find(|line| point.y < line.top + self.line_height)
            .or_else(|| self.lines.last());
        line.map_or(self.text.len(), |line| {
            line.start
                + line.shape.closest_index_for_x(
                    (point.x - self.bounds.origin.x + self.scroll_x).max(Pixels::ZERO),
                )
        })
    }

    pub(super) fn range_bounds(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        self.lines.iter().filter_map(move |line| {
            let end = line.start + line.shape.text.len();
            if range.start > end || range.end < line.start {
                return None;
            }
            // The place between two wrapped lines belongs to the lower one.
            if line.wrapped && range.start == end {
                return None;
            }
            let left = line
                .shape
                .x_for_index(range.start.saturating_sub(line.start))
                - self.scroll_x
                + self.bounds.origin.x;
            let right = line.shape.x_for_index(range.end.min(end) - line.start) - self.scroll_x
                + self.bounds.origin.x;
            let width = if range.is_empty() {
                px(1.5)
            } else if range.end > end {
                (right - left).max(px(3.0))
            } else {
                right - left
            };
            Some(Bounds::new(
                point(left, line.top),
                size(width, self.line_height),
            ))
        })
    }
}

pub(super) fn line_bounds(text: &str, index: usize) -> Range<usize> {
    let before = text.get(..index).unwrap_or(text);
    let after = text.get(index..).unwrap_or_default();
    let start = before.rfind('\n').map_or(0, |line| line + 1);
    let end = after.find('\n').map_or(text.len(), |line| index + line);
    start..end
}

pub(super) fn vertical_index(text: &str, caret: usize, down: bool) -> usize {
    let current = line_bounds(text, caret);
    let next = if down && current.end < text.len() {
        current.end + 1
    } else if !down && current.start > 0 {
        current.start - 1
    } else {
        return caret;
    };
    let target = line_bounds(text, next);
    let column = text
        .get(current.start..caret)
        .unwrap_or_default()
        .chars()
        .count();
    text.get(target.clone())
        .unwrap_or_default()
        .char_indices()
        .nth(column)
        .map_or(target.end, |(byte, _)| target.start + byte)
}

impl TextInput {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "scroll movement snaps to whole code lines"
    )]
    pub(super) fn scroll_code(
        &mut self,
        event: &gpui::ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = self.code_layout.borrow();
        let Some(layout) = layout.as_ref() else {
            return;
        };
        let delta = event.delta.pixel_delta(layout.line_height).y;
        // A wheel notch comes in pieces smaller than a line.
        let moved = self.code_scroll_rest.get() - f32::from(delta) / f32::from(layout.line_height);
        let whole = moved.round();
        self.code_scroll_rest.set(moved - whole);
        let lines = whole as isize;
        let last = self.value.bytes().filter(|byte| *byte == b'\n').count();
        let next = self
            .first_code_line
            .get()
            .saturating_add_signed(lines)
            .min(last);
        if self.first_code_line.replace(next) != next {
            cx.notify();
        }
        cx.stop_propagation();
    }
}

pub(super) struct CodeInputElement(pub(super) TextInputElement);

impl Element for CodeInputElement {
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
        reason = "positive viewport divided by finite font height"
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
        let line_height = (element.font_size * 1.25).ceil().max(px(1.0));
        let visible = (f32::from(bounds.size.height) / f32::from(line_height))
            .floor()
            .max(1.0) as usize;
        let caret = input.caret();
        let caret_line = input
            .value
            .get(..caret)
            .unwrap_or_default()
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count();
        let mut first = input.first_code_line.get();
        if input.last_code_caret.replace((caret, input.value.len())) != (caret, input.value.len()) {
            first = first
                .min(caret_line)
                .max(caret_line.saturating_sub(visible - 1));
            input.first_code_line.set(first);
        }
        let mut font = element.font.clone();
        font.family = SharedString::from("Consolas");
        let mut start = 0;
        let mut top = bounds.origin.y;
        let mut caret_x = None;
        let lines = input
            .value
            .split('\n')
            .enumerate()
            .filter_map(|(index, line)| {
                let line_start = start;
                start += line.len() + 1;
                if index < first {
                    return None;
                }
                let marked = input.marked_range.as_ref().and_then(|range| {
                    let start = range.start.saturating_sub(line_start);
                    let end = range.end.saturating_sub(line_start).min(line.len());
                    (end > start).then_some(start..end)
                });
                let runs = build_text_runs(
                    line.len(),
                    &font,
                    element.ink,
                    marked.as_ref(),
                    &[],
                    element.squiggle_color,
                );
                let shape = window.text_system().shape_line(
                    SharedString::from(line.to_owned()),
                    element.font_size,
                    &runs,
                    None,
                );
                if index == caret_line {
                    caret_x = Some(shape.x_for_index(caret - line_start));
                }
                let line = CodeLine {
                    start: line_start,
                    top,
                    wrapped: false,
                    shape,
                };
                top += line_height;
                Some(line)
            })
            .take(visible + 1)
            .collect::<Vec<_>>();
        let mut scroll_x = *input.scroll_x.borrow();
        if let Some(x) = caret_x {
            let width = (bounds.size.width - px(2.0)).max(Pixels::ZERO);
            scroll_x = scroll_x.min(x).max(x - width).max(Pixels::ZERO);
            *input.scroll_x.borrow_mut() = scroll_x;
        }
        let layout = CodeLayout {
            text: element.value.clone(),
            bounds,
            line_height,
            scroll_x,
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
        let selection = input.selection.clone();
        let cached = input.code_layout.clone();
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
                let origin = point(bounds.origin.x - layout.scroll_x, line.top);
                drop(line.shape.paint(
                    origin,
                    layout.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                ));
            }
        });
        let caret = (selection.is_empty() && focus.is_focused(window))
            .then(|| layout.range_bounds(selection).next())
            .flatten();
        caret_link.set(caret.map(|caret| Stop {
            text,
            bounds: caret - bounds.origin,
            ink: element.ink,
        }));
        self.0.caret.paint(window, cx);
        *cached.borrow_mut() = Some(layout.clone());
    }
}
