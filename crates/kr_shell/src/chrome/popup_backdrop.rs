//! Platform-free popup system backdrop hook mounted by `kr_preview` and
//! later `kr_embed`, without pulling platform crates into `kr_shell`.

use std::sync::Arc;

use gpui::{App, Global, Window};
use kr_core::model::{appearance::MenuMaterialKind, glass::GlassRole};
use kr_ui::{combo_box::popup::PopupMaterial, tokens::motion::PopupEntranceMotion};

/// Physical-pixel content rectangle inside an expanded popup window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopupBackdropRectPx {
    pub x_px: i32,
    pub y_px: i32,
    pub width_px: i32,
    pub height_px: i32,
}

/// Platform-neutral specification for attaching or updating a popup backdrop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupBackdropSpec {
    pub material: MenuMaterialKind,
    /// The glass over the material, while the window shows live glass.
    pub glass: GlassRole,
    pub corner_radius_dip: f32,
    pub border_thickness_dip: f32,
    pub content_rect: PopupBackdropRectPx,
}

/// Active popup backdrop handle owned by a popup view for its lifetime.
pub trait PopupBackdropHandle {
    /// Updates the clipped content rectangle inside the expanded popup window.
    fn set_content_rect(&self, rect: PopupBackdropRectPx, scale_factor: f32);

    /// Updates material, corner radius, or border thickness live.
    fn set_spec(&self, spec: PopupBackdropSpec, cx: &mut App);

    /// Registers a callback invoked when the native backdrop active state changes.
    fn set_on_change(&self, callback: Box<dyn Fn(&mut App)>);

    /// Whether the popup card should remain transparent so the native backdrop
    /// (or pending brush) shows cleanly without flashing a solid fallback.
    fn expects_backdrop(&self, cx: &App) -> bool;

    /// Moves the clipped native brush on the same clock as the popup card.
    fn play_anchor_entrance(&self, _motion: PopupEntranceMotion) -> bool {
        false
    }

    /// Clears any transient transform on the clipped native brush.
    fn stop_anchor_entrance(&self) {}

    /// Lends the clipped native material to a non-interactive exit target.
    fn attach_popup_exit(
        &self,
        _hwnd: isize,
    ) -> gpui::Result<Option<Box<dyn gpui::PopupExitBackdrop>>> {
        Ok(None)
    }
}

impl PopupMaterial for Box<dyn PopupBackdropHandle> {
    fn expected(&self, cx: &App) -> bool {
        self.expects_backdrop(cx)
    }

    fn play_entrance(&self, motion: PopupEntranceMotion) -> bool {
        self.play_anchor_entrance(motion)
    }
}

/// Factory registered once at startup to attach native popup backdrops.
pub type PopupBackdropInstaller =
    Arc<dyn Fn(&Window, PopupBackdropSpec, &mut App) -> Box<dyn PopupBackdropHandle> + Send + Sync>;

#[derive(Clone)]
struct PopupBackdropGlobal(PopupBackdropInstaller);

impl Global for PopupBackdropGlobal {}

/// Registers the platform popup backdrop installer (called once at startup).
pub fn init_popup_backdrop(installer: PopupBackdropInstaller, cx: &mut App) {
    cx.set_global(PopupBackdropGlobal(installer));
}

/// Attaches a native popup backdrop to `window` when an installer is registered.
pub(crate) fn attach_popup_backdrop(
    window: &Window,
    spec: PopupBackdropSpec,
    cx: &mut App,
) -> Option<Box<dyn PopupBackdropHandle>> {
    let installer = cx
        .try_global::<PopupBackdropGlobal>()
        .map(|global| Arc::clone(&global.0))?;
    Some(installer(window, spec, cx))
}
