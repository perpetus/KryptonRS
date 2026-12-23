//! The quick window's address field: centred text between two equal gutters
//! (`chrome_header.cpp:842-857`).

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Size, Style, Window, point, px, relative, size,
};

type BuildText = Box<dyn FnOnce(Pixels) -> AnyElement>;
type Placed = Box<dyn FnOnce(FieldPlacement, &mut Window)>;

/// Where the field's parts landed in the window.
#[derive(Clone, Copy, Debug)]
pub(super) struct FieldPlacement {
    pub(super) field: Bounds<Pixels>,
    /// The field without its gutters.
    pub(super) text: Bounds<Pixels>,
    pub(super) leading: Bounds<Pixels>,
    pub(super) actions: Bounds<Pixels>,
}

/// Lays out the site or profile button and the page tools at the field's two
/// ends, then centres the text in what an equal gutter on both sides leaves.
pub(super) struct FieldContent {
    leading: Option<AnyElement>,
    actions: Option<AnyElement>,
    build_text: Option<BuildText>,
    text: Option<AnyElement>,
    /// The smallest gutter, as a share of the field's width.
    inset: f32,
    placed: Option<Placed>,
}

impl FieldContent {
    pub(super) fn new(
        inset: f32,
        text: impl FnOnce(Pixels) -> AnyElement + 'static,
        placed: impl FnOnce(FieldPlacement, &mut Window) + 'static,
    ) -> Self {
        Self {
            leading: None,
            actions: None,
            build_text: Some(Box::new(text)),
            text: None,
            inset,
            placed: Some(Box::new(placed)),
        }
    }

    pub(super) fn leading(mut self, leading: Option<AnyElement>) -> Self {
        self.leading = leading;
        self
    }

    pub(super) fn actions(mut self, actions: Option<AnyElement>) -> Self {
        self.actions = actions;
        self
    }
}

fn measure(
    element: &mut Option<AnyElement>,
    height: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Size<Pixels> {
    let available = size(AvailableSpace::MaxContent, AvailableSpace::Definite(height));
    element.as_mut().map_or_else(Size::default, |element| {
        element.layout_as_root(available, window, cx)
    })
}

impl Element for FieldContent {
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
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let height = bounds.size.height;
        let leading = measure(&mut self.leading, height, window, cx);
        let actions = measure(&mut self.actions, height, window, cx);
        let gutter = (bounds.size.width * self.inset)
            .max(leading.width)
            .max(actions.width)
            .min(bounds.size.width / 2.0);
        let scale = window.scale_factor();
        let centred = |part: Size<Pixels>| {
            px(((height - part.height) / 2.0 * scale).round().as_f32() / scale)
        };

        let text = Bounds::new(
            point(bounds.left() + gutter, bounds.top()),
            size(
                (bounds.size.width - gutter * 2.0).max(px(0.0)),
                bounds.size.height,
            ),
        );
        self.text = self.build_text.take().map(|build| build(text.size.width));
        if let Some(element) = &mut self.text {
            element.prepaint_as_root(
                text.origin,
                text.size.map(AvailableSpace::Definite),
                window,
                cx,
            );
        }

        let leading = Bounds::new(
            point(bounds.left(), bounds.top() + centred(leading)),
            leading,
        );
        if let Some(element) = &mut self.leading {
            element.prepaint_at(leading.origin, window, cx);
        }
        let actions = Bounds::new(
            point(
                bounds.right() - actions.width,
                bounds.top() + centred(actions),
            ),
            actions,
        );
        if let Some(element) = &mut self.actions {
            element.prepaint_at(actions.origin, window, cx);
        }

        if let Some(placed) = self.placed.take() {
            let placement = FieldPlacement {
                field: bounds,
                text,
                leading,
                actions,
            };
            placed(placement, window);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for element in [&mut self.text, &mut self.leading, &mut self.actions]
            .into_iter()
            .flatten()
        {
            element.paint(window, cx);
        }
    }
}
