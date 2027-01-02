//! Shared window chrome surfaces: workspace backdrop, dithered gradient
//! rasterizer, floating compact chrome wrapper, reveal animations, and hover
//! handles.

pub(crate) mod accent;
pub(crate) mod anchored_exit;
pub(crate) mod artwork;
pub(crate) mod backdrop;
pub(crate) mod caption_controls;
pub(crate) mod content_dialog;
pub(crate) mod content_fade;
mod dialog_motion;
pub(crate) mod drag_picture;
pub(crate) mod dropdown;
pub(crate) mod editor_palette;
pub(crate) mod floating;
mod gradient_native;
pub(crate) mod gradient_renderer;
pub(crate) mod gradient_transition;
pub(crate) mod hidden_popups;
pub(crate) mod hidden_tools;
pub(crate) mod host_anchors;
pub(crate) mod hover_handle;
pub(crate) mod image_cache;
pub(crate) mod keyboard;
pub(crate) mod krypton_mark;
pub(crate) mod popup_backdrop;
pub(crate) mod raster_texture;
pub(crate) mod reveal;
pub(crate) mod reveal_material;
pub(crate) mod reveal_slide;
pub(crate) mod roving_focus;
pub(crate) mod text_box;
pub(crate) mod text_measure;
pub(crate) mod text_menu;
pub(crate) mod tooltip;
pub(crate) mod tween;
pub(crate) mod window_corners;
pub(crate) mod window_frame;
pub(crate) mod workspace_backdrop_swipe;
