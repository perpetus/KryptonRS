//! Shell backdrop and viewport policy for owned dropdowns.

use gpui::{App, AppContext as _, Bounds, Pixels, Size, Window, px, size};
use kr_core::{
    core::geometry::Rect,
    layout::popup_layout::popup_viewport,
    model::{appearance::MenuMaterialKind, glass::GlassRole},
    presentation::theme::present_theme,
};
use kr_ui::{ActiveTheme as _, popup_card::DropdownFrame};

use crate::{
    ShellSession,
    chrome::popup_backdrop::{
        PopupBackdropHandle, PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop,
    },
};

/// The Menu material the session's appearance selects.
pub(crate) fn menu_material(session: &ShellSession) -> MenuMaterialKind {
    let store = session.store();
    present_theme(
        store.window(),
        store.settings().appearance(),
        store.workspaces(),
        session.active_workspace_theme(),
    )
    .menu_material
}

/// The largest content the presenter fits inside the popup viewport
/// (`PopupViewport` less the presenter's padding and border on each side).
pub(crate) fn content_limit(client: Rect, cx: &App) -> Size<Pixels> {
    let viewport = popup_viewport(client);
    let menu = cx.theme().sizes.menu;
    let chrome = 2.0 * f32::from(menu.padding + menu.border_width);
    size(
        px((viewport.width - chrome).max(0.0)),
        px((viewport.height - chrome).max(0.0)),
    )
}

/// Attaches `material` behind the card, or `None` for the solid material,
/// high contrast, or a host without native backdrops.
///
/// The handle refreshes `window` when the native backdrop's state changes.
pub(crate) fn attach_dropdown_backdrop(
    window: &Window,
    frame: DropdownFrame,
    material: MenuMaterialKind,
    cx: &mut App,
) -> Option<Box<dyn PopupBackdropHandle>> {
    if material == MenuMaterialKind::Solid || cx.theme().system.high_contrast {
        return None;
    }
    let spec = PopupBackdropSpec {
        material,
        glass: GlassRole::Menu,
        corner_radius_dip: f32::from(cx.theme().resolve_radius(cx.theme().sizes.menu.radius)),
        border_thickness_dip: f32::from(frame.border()),
        content_rect: physical_bounds(frame.card_bounds(), window.scale_factor()),
    };
    let handle = attach_popup_backdrop(window, spec, cx)?;
    let popup = window.window_handle();
    handle.set_on_change(Box::new(move |cx| {
        let _updated = cx.update_window(popup, |_, window, _| window.refresh());
    }));
    Some(handle)
}

/// Converts card bounds to physical pixels for the native backdrop.
#[expect(
    clippy::cast_possible_truncation,
    reason = "native backdrop rectangles use rounded physical coordinates"
)]
pub(crate) fn physical_bounds(bounds: Bounds<Pixels>, scale: f32) -> PopupBackdropRectPx {
    let physical = |pixels: Pixels| (f32::from(pixels) * scale).round() as i32;
    PopupBackdropRectPx {
        x_px: physical(bounds.origin.x),
        y_px: physical(bounds.origin.y),
        width_px: physical(bounds.size.width).max(1),
        height_px: physical(bounds.size.height).max(1),
    }
}
