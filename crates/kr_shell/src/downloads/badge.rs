use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, IntoElement, ObjectFit, Path, PathBuilder, Pixels, RenderImage, RenderOnce,
    Window, canvas, div, img, point, px,
};
use kr_core::presentation::library::palette::LibraryPalette;
use kr_ui::{ActiveTheme as _, IconRole, IconView, tokens::library::DOWNLOAD_STACK};

use crate::chrome::backdrop::core_color_to_rgba;

#[derive(IntoElement)]
pub(super) struct DownloadBadge {
    pub progress: Option<f32>,
    pub completion: Option<f32>,
    pub picture: Option<Arc<RenderImage>>,
    pub palette: LibraryPalette,
    pub compact: bool,
    pub scale: f32,
}

impl RenderOnce for DownloadBadge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = DOWNLOAD_STACK;
        let theme = cx.theme();
        let mut picture = self.picture;
        let picture_missing = picture.is_none();
        let mut size = t.badge_size * t.badge_scale;
        if let Some(image) = &picture {
            let dimensions = image.size(0);
            #[expect(
                clippy::cast_precision_loss,
                reason = "device texture extents fit within the exact f32 pixel range"
            )]
            let image_extent =
                dimensions.width.min(dimensions.height).0 as f32 / window.scale_factor();
            size = size.min(px(image_extent));
        }
        let ring = (t.pending_size + 2.0 * t.pending_border) * self.scale;
        let fill = (t.pending_size - 2.0 * t.pending_border) * self.scale;
        let progress = self.completion.map_or(self.progress, |_| Some(1.0));
        let fade = self.completion.unwrap_or(0.0);
        let pending_width = progress.map_or(size, |_| ring);
        let width = if self.compact {
            pending_width
        } else {
            t.badge_margin_start + t.badge_size + t.badge_margin_end
        };
        let offset = if self.compact {
            px(0.0)
        } else {
            let shift = if progress.is_some() {
                t.pending_border - t.ring_thickness - px(2.0)
            } else {
                px(0.0)
            };
            t.badge_margin_start + (t.badge_size - pending_width) / 2.0 + shift
        };
        let ink = core_color_to_rgba(self.palette.badge_track);
        let stroke = t.ring_thickness * self.scale;
        let progress_ring = progress.map(|progress| {
            let accent = core_color_to_rgba(self.palette.accent);
            div()
                .relative()
                .size(ring)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .size(fill)
                        .rounded_full()
                        .bg(core_color_to_rgba(self.palette.badge)),
                )
                .child(
                    canvas(
                        move |bounds, _, _| {
                            (arc(bounds, stroke, 1.0), arc(bounds, stroke, progress))
                        },
                        move |_, (track, progress), window, _| {
                            if let Some(track) = track {
                                window.paint_path(track, ink);
                            }
                            if let Some(progress) = progress {
                                window.paint_path(progress, accent);
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .opacity(1.0 - fade),
                )
                .child(
                    div().opacity(1.0 - fade).child(
                        IconView::new(IconRole::ArrowDown)
                            .color(ink)
                            .size((fill - 2.0 * t.badge_radius).max(px(0.0))),
                    ),
                )
                .when(fade > 0.0, |el| {
                    el.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(fade)
                            .child(
                                IconView::new(IconRole::Check)
                                    .color(ink)
                                    .size((fill - 2.0 * t.badge_radius).max(px(0.0))),
                            ),
                    )
                })
        });
        div()
            .relative()
            .flex_none()
            .w(width)
            .h(pending_width)
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .ml(offset)
                    .when_some(progress_ring, ParentElement::child)
                    .when(progress.is_none(), |el| {
                        el.child(
                            div()
                                .size(size)
                                .overflow_hidden()
                                .rounded(theme.resolve_radius(t.badge_radius * t.badge_scale))
                                .when_some(picture.take(), |el, image| {
                                    el.child(img(image).size_full().object_fit(ObjectFit::Contain))
                                })
                                .when(picture_missing, |el| {
                                    el.bg(theme.palette.pill)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            IconView::new(IconRole::File)
                                                .size(theme.typography.size_large),
                                        )
                                }),
                        )
                    }),
            )
    }
}

fn arc(bounds: Bounds<Pixels>, stroke: Pixels, portion: f32) -> Option<Path> {
    if portion <= 0.0 {
        return None;
    }
    let radius = (bounds.size.width - stroke) / 2.0;
    let center = bounds.center();
    let radii = point(radius, radius);
    let endpoint = |fraction: f32| {
        let angle = std::f32::consts::TAU * fraction;
        point(
            center.x + radius * angle.sin(),
            center.y - radius * angle.cos(),
        )
    };
    let mut path = PathBuilder::stroke(stroke);
    path.move_to(endpoint(0.0));
    let first = portion.min(0.5);
    path.arc_to(radii, px(0.0), false, true, endpoint(first));
    if portion > first {
        path.arc_to(radii, px(0.0), false, true, endpoint(portion));
    }
    path.build().ok()
}
