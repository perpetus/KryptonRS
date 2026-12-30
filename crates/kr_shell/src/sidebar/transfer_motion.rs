//! One measured shared element between the tab list and the Essentials grid.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Bounds, LineLayout, Pixels, Point, RenderImage, Rgba, SharedString, div, point, size};
use kr_core::core::ids::TabId;
use kr_ui::{
    FadeText, IconSurface, Theme,
    tokens::motion::{SIDEBAR_PIN_MS, curves},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SlotKind {
    Row,
    Essential,
}

impl SlotKind {
    const fn mix(self) -> f32 {
        match self {
            Self::Row => 0.0,
            Self::Essential => 1.0,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) mix: f32,
}

pub(super) type TransferProbe = Rc<Cell<Option<Bounds<Pixels>>>>;

enum Destination {
    Measuring {
        bounds: TransferProbe,
        queued: bool,
    },
    Moving {
        bounds: Bounds<Pixels>,
        started: Instant,
    },
}

pub(super) struct Transfer {
    pub(super) id: TabId,
    pub(super) to: SlotKind,
    first: Pose,
    view_size: Option<gpui::Size<Pixels>>,
    scale: Option<u32>,
    next: Destination,
}

impl Transfer {
    pub(super) fn new(
        id: TabId,
        from: SlotKind,
        bounds: Bounds<Pixels>,
        previous: Option<&Self>,
        theme: &Theme,
    ) -> Self {
        let first = previous.filter(|old| old.id == id).map_or_else(
            || Pose {
                bounds,
                mix: from.mix(),
            },
            |old| old.sample(Instant::now(), theme),
        );
        Self {
            id,
            to: match from {
                SlotKind::Row => SlotKind::Essential,
                SlotKind::Essential => SlotKind::Row,
            },
            first,
            view_size: None,
            scale: None,
            next: Destination::Measuring {
                bounds: Rc::default(),
                queued: false,
            },
        }
    }

    pub(super) fn probe(&self) -> Option<TransferProbe> {
        if let Destination::Measuring { bounds, .. } = &self.next {
            Some(Rc::clone(bounds))
        } else {
            None
        }
    }

    pub(super) fn queue(&mut self, window: &gpui::Window) -> Option<TransferProbe> {
        let Destination::Measuring { bounds, queued } = &mut self.next else {
            return None;
        };
        if std::mem::replace(queued, true) {
            return None;
        }
        self.view_size = Some(window.viewport_size());
        self.scale = Some(window.scale_factor().to_bits());
        Some(Rc::clone(bounds))
    }

    pub(super) fn owns(&self, probe: &TransferProbe) -> bool {
        matches!(&self.next, Destination::Measuring { bounds, .. } if Rc::ptr_eq(bounds, probe))
    }

    pub(super) fn measured(&mut self, probe: &TransferProbe) -> bool {
        let Some(bounds) = probe
            .get()
            .filter(|bounds| bounds.size.height > Pixels::ZERO)
        else {
            return false;
        };
        self.next = Destination::Moving {
            bounds,
            started: Instant::now(),
        };
        true
    }

    pub(super) fn sample(&self, now: Instant, theme: &Theme) -> Pose {
        let Destination::Moving { bounds, started } = self.next else {
            return self.first;
        };
        let elapsed = now.saturating_duration_since(started);
        let duration = theme.duration(SIDEBAR_PIN_MS);
        let mix = if elapsed >= duration {
            1.0
        } else {
            curves::SIDEBAR_PIN.evaluate(elapsed.as_secs_f32() / duration.as_secs_f32())
        };
        let first = self.first.bounds;
        let blend = |from: Pixels, to: Pixels| from + (to - from) * mix;
        Pose {
            bounds: Bounds::new(
                first.origin + (bounds.origin - first.origin) * mix,
                size(
                    blend(first.size.width, bounds.size.width),
                    blend(first.size.height, bounds.size.height),
                ),
            ),
            mix: self.first.mix + (self.to.mix() - self.first.mix) * mix,
        }
    }

    pub(super) fn expired(&self, now: Instant, window: &gpui::Window, duration: Duration) -> bool {
        self.view_size
            .is_some_and(|size| size != window.viewport_size())
            || self
                .scale
                .is_some_and(|scale| scale != window.scale_factor().to_bits())
            || matches!(self.next, Destination::Moving { started, .. } if now.saturating_duration_since(started) >= duration)
    }
}

pub(super) fn record(probe: TransferProbe) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let clipped = bounds.intersect(&window.content_mask().bounds);
            probe.set(
                (clipped.size.height > Pixels::ZERO && clipped.size.width > Pixels::ZERO)
                    .then(|| window.visual_bounds(bounds)),
            );
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

pub(super) fn center_icon(
    bounds: Bounds<Pixels>,
    padding: Pixels,
    icon: Pixels,
    mix: f32,
) -> Point<Pixels> {
    let x = padding + ((bounds.size.width - icon) * 0.5 - padding) * mix;
    point(x, (bounds.size.height - icon) * 0.5)
}

pub(super) struct Artwork {
    pub(super) title: SharedString,
    pub(super) line: (Arc<LineLayout>, f32, f32),
    pub(super) favicon: Option<Arc<RenderImage>>,
    pub(super) active: bool,
}

pub(super) fn render(
    id: TabId,
    pose: Pose,
    origin: Point<Pixels>,
    artwork: Artwork,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let shape = pose.bounds;
    let offset = shape.origin - origin;
    let blend = pose.mix;
    let radius =
        theme.resolve_radius(theme.radii.tab + (theme.radii.favorite - theme.radii.tab) * blend);
    let tile = if artwork.active {
        theme.palette.tab_active
    } else {
        theme.palette.favorite
    };
    let bg = if artwork.active {
        tile
    } else {
        Rgba {
            a: tile.a * blend,
            ..tile
        }
    };
    let icon = theme.spacing.icon_size;
    let icon_pos = center_icon(shape, theme.spacing.tab_padding, icon, blend);
    let label = (1.0 - 2.0 * blend).clamp(0.0, 1.0);
    let (line, three, four) = artwork.line;
    div()
        .id(("sidebar-pin-transfer", id.get()))
        .role(gpui::Role::Tab)
        .aria_label(artwork.title)
        .aria_selected(artwork.active)
        .absolute()
        .left(offset.x)
        .top(offset.y)
        .w(shape.size.width)
        .h(shape.size.height)
        .rounded(radius)
        .bg(bg)
        .when(artwork.active && blend > 0.0, |el| {
            el.border(theme.spacing.favorite_active_border_width)
                .border_color(kr_ui::color::with_opacity(
                    theme.palette.favorite_active_border,
                    blend,
                ))
        })
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(icon_pos.x)
                .top(icon_pos.y)
                .size(icon)
                .child(super::tab_row::render_site_icon(
                    artwork.favicon,
                    theme.chrome_ink.icon,
                    IconSurface::Chrome,
                    icon,
                )),
        )
        .when(label > 0.0, |el| {
            el.child(
                div()
                    .absolute()
                    .left(icon_pos.x + icon + theme.spacing.tab_icon_gap)
                    .right(theme.spacing.tab_padding + theme.spacing.close_button_size)
                    .top(Pixels::ZERO)
                    .h(shape.size.height)
                    .overflow_hidden()
                    .child(
                        FadeText::new(
                            line,
                            theme.chrome_ink.text,
                            theme.scale_font(theme.typography.size),
                            shape.size.height,
                            three,
                            four,
                        )
                        .opacity(label),
                    ),
            )
        })
}
