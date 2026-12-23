//! Places a card of unknown height at a line inside its popup window.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Style, Window, point, px, relative,
};

type Top = Box<dyn FnOnce(Pixels) -> Pixels>;
type Placed = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App)>;

/// Lays `child` out at its own height, moves it to `top(height)` in the window
/// and reports where it landed, all within one frame.
pub(super) struct CardPlace {
    child: AnyElement,
    top: Option<Top>,
    placed: Option<Placed>,
}

pub(super) fn card_place(
    child: impl IntoElement,
    top: impl FnOnce(Pixels) -> Pixels + 'static,
    placed: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> CardPlace {
    CardPlace {
        child: child.into_any_element(),
        top: Some(Box::new(top)),
        placed: Some(Box::new(placed)),
    }
}

impl Element for CardPlace {
    type RequestLayoutState = LayoutId;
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
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let mut style = Style {
            align_items: Some(gpui::AlignItems::FlexStart),
            ..Style::default()
        };
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let laid_out = window.layout_bounds(*child);
        let top = self
            .top
            .take()
            .map_or(laid_out.origin.y, |top| top(laid_out.size.height));
        let scale = window.scale_factor();
        let shift = px(((top - laid_out.origin.y) * scale).round().as_f32() / scale);
        window.with_element_offset(point(px(0.0), shift), |window| {
            self.child.prepaint(window, cx);
        });
        if let Some(placed) = self.placed.take() {
            let bounds = Bounds::new(
                point(laid_out.origin.x, laid_out.origin.y + shift),
                laid_out.size,
            );
            placed(bounds, window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut LayoutId,
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
