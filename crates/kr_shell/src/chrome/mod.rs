//! Shared window chrome surfaces: workspace backdrop, dithered gradient
//! rasterizer, floating compact chrome wrapper, reveal animations, and hover
//! handles.

pub(crate) mod anchored_entrance;
pub(crate) mod backdrop;
pub(crate) mod caption_controls;
pub(crate) mod content_fade;
pub(crate) mod dropdown;
pub(crate) mod floating;
mod gradient_native;
pub(crate) mod gradient_renderer;
pub(crate) mod gradient_transition;
pub(crate) mod hover_handle;
pub(crate) mod image_cache;
pub(crate) mod popup_backdrop;
pub(crate) mod reveal;
pub(crate) mod text_menu;
pub(crate) mod tooltip;
pub(crate) mod workspace_backdrop_swipe;
