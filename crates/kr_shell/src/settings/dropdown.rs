//! Routes the owned Settings ComboBox popup through the shared Menu material.

use gpui::{App, AppContext as _, WeakEntity, Window};
use kr_core::{
    model::{appearance::MenuMaterialKind, glass::GlassRole},
    presentation::theme::present_theme,
};
use kr_ui::{
    ActiveTheme as _, combo_box::popup::set_dropdown_material, layout_rounding::round_layout,
};
use std::rc::Rc;

use crate::{
    ShellSession,
    chrome::popup_backdrop::{PopupBackdropRectPx, PopupBackdropSpec, attach_popup_backdrop},
};

pub(crate) fn install(owner: &Window, session: WeakEntity<ShellSession>, cx: &mut App) {
    set_dropdown_material(
        owner,
        Rc::new(move |window, bounds, cx| {
            let session = session.upgrade()?;
            let shell = session.read(cx);
            let store = shell.store();
            let material = present_theme(
                store.window(),
                store.settings().appearance(),
                store.workspaces(),
                shell.active_workspace_theme(),
            )
            .menu_material;
            if material == MenuMaterialKind::Solid || cx.theme().system.high_contrast {
                return None;
            }
            let scale = window.scale_factor();
            #[expect(
                clippy::cast_possible_truncation,
                reason = "popup physical coordinates are rounded Win32 integers"
            )]
            let physical = |pixels: gpui::Pixels| (f32::from(pixels) * scale).round() as i32;
            let spec = PopupBackdropSpec {
                material,
                glass: GlassRole::Menu,
                corner_radius_dip: f32::from(
                    cx.theme().resolve_radius(cx.theme().radii.overlay_resource),
                ),
                border_thickness_dip: f32::from(round_layout(
                    cx.theme().sizes.menu.border_width,
                    window,
                )),
                content_rect: PopupBackdropRectPx {
                    x_px: physical(bounds.origin.x),
                    y_px: physical(bounds.origin.y),
                    width_px: physical(bounds.size.width),
                    height_px: physical(bounds.size.height),
                },
            };
            let handle = attach_popup_backdrop(window, spec, cx)?;
            let popup = window.window_handle();
            handle.set_on_change(Box::new(move |cx| {
                let _updated = cx.update_window(popup, |_, window, _| window.refresh());
            }));
            Some(Box::new(handle))
        }),
        cx,
    );
}
