//! Installs shell Menu material and input ownership for shared editing flyouts.

use std::rc::Rc;

use gpui::{App, AppContext as _, WeakEntity, Window};
use kr_core::model::{appearance::MenuMaterialKind, glass::GlassRole};
use kr_ui::{
    ActiveTheme as _,
    layout_rounding::round_layout,
    text_menu::{EditMenuConfig, configure},
};

use crate::{
    ShellSession,
    chrome::{
        dropdown::{menu_material, physical_bounds},
        popup_backdrop::{PopupBackdropSpec, attach_popup_backdrop},
    },
};

pub(crate) fn install(owner: &Window, session: WeakEntity<ShellSession>, cx: &mut App) {
    let Some(shell) = session.upgrade() else {
        return;
    };
    let host = Rc::clone(shell.read(cx).host());
    configure(
        owner,
        EditMenuConfig {
            material: Some(Rc::new(move |window, bounds, cx| {
                let shell = session.upgrade()?;
                let material = menu_material(shell.read(cx));
                if material == MenuMaterialKind::Solid || cx.theme().system.high_contrast {
                    return None;
                }
                let spec = PopupBackdropSpec {
                    material,
                    glass: GlassRole::Menu,
                    corner_radius_dip: f32::from(
                        cx.theme().resolve_radius(cx.theme().sizes.menu.radius),
                    ),
                    border_thickness_dip: f32::from(round_layout(
                        cx.theme().sizes.menu.border_width,
                        window,
                    )),
                    content_rect: physical_bounds(bounds, window.scale_factor()),
                };
                let handle = attach_popup_backdrop(window, spec, cx)?;
                let popup = window.window_handle();
                handle.set_on_change(Box::new(move |cx| {
                    let _updated = cx.update_window(popup, |_, window, _| window.refresh());
                }));
                Some(Box::new(handle))
            })),
            visibility: Some(Rc::new(move |window, visible| {
                host.popup_visibility_changed(window, visible);
            })),
        },
        cx,
    );
}
