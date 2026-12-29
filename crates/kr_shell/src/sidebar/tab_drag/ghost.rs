//! The dragged tab under the pointer: its row, its Essentials tile, or only
//! its site icon while it is over a split.
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Pixels, Point as GpuiPoint, SubtreeTransform, Window, div, point, px,
};
use kr_core::core::geometry::Point;
use kr_ui::{
    Icon, IconRole, IconSurface, IconView, Theme,
    composition_layer::CompositionLayer,
    tokens::{
        motion::{
            TAB_GHOST_ICON_MS, TAB_GHOST_ICON_SCALE, TAB_GHOST_ROW_MS, TAB_GHOST_ROW_SCALE, curves,
        },
        tabs::TAB_DRAG,
    },
};

use super::{DragSource, DropTarget, TabDragState};
use crate::sidebar::tab_row::render_site_icon;

/// What the pointer carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GhostShape {
    #[default]
    Row,
    /// An Essentials tile.
    Tile,
    /// The site icon alone.
    Icon,
}

/// A change of shape on its way. The icon bounces in.
#[derive(Clone, Copy)]
pub(super) struct Reshape {
    start: Instant,
    to: GhostShape,
}

impl Reshape {
    fn scale(self, now: Instant, theme: &Theme) -> Option<f32> {
        let (ms, from, curve) = match self.to {
            GhostShape::Icon => (
                TAB_GHOST_ICON_MS,
                TAB_GHOST_ICON_SCALE,
                curves::TAB_GHOST_ICON,
            ),
            GhostShape::Row | GhostShape::Tile => (
                TAB_GHOST_ROW_MS,
                TAB_GHOST_ROW_SCALE,
                curves::SIDEBAR_DRAG_SETTLE,
            ),
        };
        let duration = theme.duration(ms);
        let elapsed = now.saturating_duration_since(self.start);
        (elapsed < duration).then(|| {
            let progress = curve.evaluate(elapsed.as_secs_f32() / duration.as_secs_f32());
            from + (1.0 - from) * progress
        })
    }
}

/// One input-transparent ghost layer for this chrome surface.
#[derive(Default)]
pub(super) struct DragGhostLayer {
    pub(super) surface: Option<gpui::CompositionSurfaceId>,
    pub(super) offset: Option<GpuiPoint<Pixels>>,
    pub(super) failed: bool,
}

impl DragGhostLayer {
    fn move_to<T: 'static>(
        &mut self,
        offset: GpuiPoint<Pixels>,
        window: &Window,
        cx: &Context<T>,
    ) -> bool {
        if self.failed {
            return false;
        }
        let Some(composition) = window.window_composition() else {
            return false;
        };
        if self.offset == Some(offset) {
            return self.surface.is_some();
        }
        let result = (|| {
            let surface = if let Some(surface) = self.surface {
                surface
            } else {
                let surface = composition.create_gpui_surface(None)?.id();
                self.surface = Some(surface);
                let handle = window.window_handle();
                cx.on_release(move |_, cx| {
                    cx.defer(move |cx| {
                        drop(handle.update(cx, |_, window, _| {
                            if let Some(composition) = window.window_composition() {
                                drop(composition.remove_surface(surface));
                            }
                        }));
                    });
                })
                .detach();
                surface
            };
            composition.set_compositor_offset(surface, offset)
        })();
        if let Err(error) = result {
            self.failed = true;
            self.offset = None;
            if let Some(surface) = self.surface.take() {
                drop(composition.remove_surface(surface));
            }
            report_ghost_fallback(&error);
            return false;
        }
        self.offset = Some(offset);
        true
    }
}

pub(super) fn report_ghost_fallback(error: &dyn std::fmt::Display) {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    LOGGED.call_once(|| log::warn!("tabs: using same-scene drag tracking: {error}"));
}

impl TabDragState {
    /// Where the pointer holds what it carries.
    #[must_use]
    pub(crate) fn grab(&self) -> Point {
        match self.shape {
            GhostShape::Row => self.row_grab,
            GhostShape::Tile => self.tile_grab,
            GhostShape::Icon => {
                let offset = -f32::from(TAB_DRAG.tile_cursor_offset);
                Point {
                    x: offset,
                    y: offset,
                }
            }
        }
    }

    /// Takes the shape that suits the target under the pointer.
    pub(crate) fn reshape(&mut self, animate: bool, now: Instant) {
        let shape = match self.target {
            DropTarget::Split { .. } => GhostShape::Icon,
            DropTarget::Essentials { .. } => GhostShape::Tile,
            DropTarget::None
            | DropTarget::List { .. }
            | DropTarget::Folder { .. }
            | DropTarget::SplitBlocked { .. } => self.resting_shape(),
        };
        if self.shape != shape {
            self.shape = shape;
            self.reshaping = animate.then_some(Reshape {
                start: now,
                to: shape,
            });
        }
    }

    pub(super) const fn resting_shape(&self) -> GhostShape {
        match self.source {
            Some(DragSource::Essential(_)) => GhostShape::Tile,
            Some(DragSource::Tab(_) | DragSource::Folder(_)) | None => GhostShape::Row,
        }
    }

    /// Whether the ghost needs another frame to take its shape.
    pub(crate) fn is_reshaping(&self, now: Instant, theme: &Theme) -> bool {
        self.shows_ghost()
            && self
                .reshaping
                .is_some_and(|change| change.scale(now, theme).is_some())
    }

    /// Move the ghost without painting it again when its dimensions and target
    /// stay the same. A missing system layer uses the original scene geometry.
    pub(crate) fn move_ghost<T: 'static>(&mut self, window: &Window, cx: &Context<T>) -> bool {
        if !self.is_dragging() {
            return false;
        }
        let origin = self
            .recorder
            .borrow()
            .surface_bounds
            .map(|bounds| bounds.origin);
        let Some(origin) = origin else {
            return false;
        };
        let bleed = TAB_DRAG.ghost_bleed;
        let offset = self.ghost_origin() - origin - point(bleed, bleed);
        self.ghost.move_to(offset, window, cx)
    }

    /// The ghost's top left corner in the window.
    pub(crate) fn ghost_origin(&self) -> GpuiPoint<Pixels> {
        let grab = self.grab();
        self.pointer - point(px(grab.x), px(grab.y))
    }

    pub(super) fn render_ghost(
        &self,
        surface_origin: GpuiPoint<Pixels>,
        tile_size: (f32, f32),
        theme: &Theme,
    ) -> AnyElement {
        let layer = self.ghost.surface.filter(|_| self.ghost.offset.is_some());
        let at = if layer.is_some() {
            point(TAB_DRAG.ghost_bleed, TAB_DRAG.ghost_bleed)
        } else {
            self.ghost_origin() - surface_origin
        };
        let icon = if matches!(self.source, Some(DragSource::Folder(_))) {
            IconView::new(Icon::Role(IconRole::Folder))
                .size(theme.spacing.icon_size)
                .color(theme.palette.icon)
                .surface(IconSurface::Chrome)
                .into_any_element()
        } else {
            render_site_icon(
                self.favicon.clone(),
                theme.palette.icon,
                IconSurface::Chrome,
                theme.spacing.icon_size,
            )
        };
        let ghost = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .flex()
            .items_center()
            .opacity(TAB_DRAG.ghost_opacity);
        let (ghost, pivot) = match self.shape {
            GhostShape::Icon => (
                ghost
                    .size(TAB_DRAG.split_tile)
                    .rounded(theme.resolve_radius(theme.radii.tab))
                    .bg(theme.palette.tab_active)
                    .justify_center()
                    .child(icon),
                point(0.5, 0.5),
            ),
            GhostShape::Tile => {
                let (width, height) = tile_size;
                let width = if width > 0.0 { width } else { height.max(44.0) };
                (
                    ghost
                        .w(px(width))
                        .h(px(height.max(32.0)))
                        .rounded(theme.resolve_radius(theme.radii.favorite))
                        .bg(theme.palette.favorite)
                        .justify_center()
                        .child(icon),
                    point(0.5, 0.5),
                )
            }
            GhostShape::Row => {
                let width = self.row_width.max(40.0);
                let height = self.row_height.max(28.0);
                (
                    ghost
                        .w(px(width))
                        .h(px(height))
                        .px(theme.spacing.tab_padding)
                        .rounded(theme.resolve_radius(theme.radii.tab))
                        .bg(theme.palette.tab_active)
                        .gap(theme.spacing.tab_icon_gap)
                        .overflow_hidden()
                        .text_color(theme.palette.text)
                        .font_family(theme.typography.family.clone())
                        .text_size(theme.scale_font(theme.typography.size))
                        .child(icon)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(self.label.clone()),
                        ),
                    point(
                        (self.row_grab.x / width).clamp(0.0, 1.0),
                        (self.row_grab.y / height).clamp(0.0, 1.0),
                    ),
                )
            }
        };
        let scale = self
            .reshaping
            .and_then(|change| change.scale(Instant::now(), theme));
        let ghost = match scale {
            Some(scale) => gpui::transformed(
                ghost,
                SubtreeTransform {
                    scale,
                    origin: pivot,
                    ..SubtreeTransform::default()
                },
            )
            .into_any_element(),
            None => ghost.into_any_element(),
        };
        match layer {
            Some(layer) => CompositionLayer::new(ghost, layer).into_any_element(),
            None => ghost,
        }
    }
}
