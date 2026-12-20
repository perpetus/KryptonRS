//! Element scope for an opt-in retained compositor surface.

use std::{ffi::OsStr, sync::OnceLock};

use gpui::{
    AnyElement, App, Bounds, CompositionSurfaceId, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Window,
};

/// Whether the user enabled the system compositor probe for this process.
#[must_use]
pub fn system_composition_probe_enabled() -> bool {
    static PROBE: OnceLock<bool> = OnceLock::new();
    *PROBE.get_or_init(|| {
        std::env::var_os("GPUI_SYSTEM_COMPOSITION_PROBE").as_deref() == Some(OsStr::new("1"))
    })
}

/// Paints a child on a dedicated GPUI composition surface.
pub struct CompositionLayer {
    child: AnyElement,
    surface: CompositionSurfaceId,
}

impl CompositionLayer {
    /// Routes both prepaint and paint to a surface created for this window.
    #[must_use]
    pub fn new(child: impl IntoElement, surface: CompositionSurfaceId) -> Self {
        Self {
            child: child.into_any_element(),
            surface,
        }
    }
}

impl Element for CompositionLayer {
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
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if window
            .with_composition_surface(self.surface, |window| self.child.prepaint(window, cx))
            .is_err()
        {
            self.child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if window
            .with_composition_surface(self.surface, |window| self.child.paint(window, cx))
            .is_err()
        {
            self.child.paint(window, cx);
        }
    }
}
