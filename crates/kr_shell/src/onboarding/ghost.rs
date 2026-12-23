//! The outline of a candidate layout over the real window
//! (`OnboardingView::RenderGhost`).

use std::time::Instant;

use gpui::prelude::*;
use gpui::{AnyElement, BorderStyle, Bounds, Edges, Pixels, Rgba, canvas, point, px, quad, size};
use kr_core::{core::geometry::Rect, layout::shell_layout::ShellLayout};
use kr_ui::tokens::{motion::curves, settings::ONBOARDING};

use super::{
    motion::{Clock, Spring, Tween},
    style::OnboardingStyle,
};

const REGIONS: usize = 4;

/// The four edges a region springs between: x, y, width and height.
type RegionSprings = [Spring; 4];

pub(super) struct Ghost {
    regions: [RegionSprings; REGIONS],
    opacity: Tween,
    shown: bool,
}

/// Sidebar, toolbar, tab strip and page. A hidden region collapses onto its
/// edge of the window.
fn regions(layout: &ShellLayout, client: Rect) -> [Rect; REGIONS] {
    let across = |region: Rect, visible: bool| {
        if visible && !region.is_empty() {
            region
        } else {
            Rect {
                height: 0.0,
                ..client
            }
        }
    };
    let sidebar = if layout.sidebar_visible && !layout.sidebar.is_empty() {
        layout.sidebar
    } else {
        Rect {
            x: if layout.sidebar_on_right {
                client.right()
            } else {
                client.x
            },
            width: 0.0,
            ..client
        }
    };
    [
        sidebar,
        across(layout.toolbar, layout.toolbar_visible),
        across(layout.tab_strip, layout.tab_strip_visible),
        if layout.card.is_empty() {
            client
        } else {
            layout.card
        },
    ]
}

const fn edges(rect: Rect) -> [f32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

impl Ghost {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            regions: [[Spring::rest(0.0, now); 4]; REGIONS],
            opacity: Tween::rest(0.0, now),
            shown: false,
        }
    }

    /// Follows the candidate, growing out of the real window when it first
    /// appears.
    pub(super) fn follow(
        &mut self,
        ghost: Option<&ShellLayout>,
        layout: &ShellLayout,
        client: Rect,
        fade_ms: f32,
        clock: Clock,
    ) {
        let want = ghost.is_some();
        if want && !self.shown {
            for (springs, rect) in self.regions.iter_mut().zip(regions(layout, client)) {
                *springs = edges(rect).map(|edge| Spring::rest(edge, clock.now));
            }
        }
        if let Some(ghost) = ghost {
            for (springs, rect) in self.regions.iter_mut().zip(regions(ghost, client)) {
                for (spring, edge) in springs.iter_mut().zip(edges(rect)) {
                    spring.retarget(edge, curves::ONBOARDING_MORPH_SPRING, clock);
                }
            }
        }
        if want != self.shown {
            self.shown = want;
            self.opacity.retarget(
                f32::from(u8::from(want)),
                fade_ms,
                0.0,
                curves::ONBOARDING_EASE_OUT,
                clock,
            );
        }
    }

    /// Whether the outline is still changing shape or fading.
    pub(super) fn moving(&self, now: Instant) -> bool {
        self.opacity.moving(now)
            || (self.opacity.value(now) > 0.0
                && self
                    .regions
                    .iter()
                    .flatten()
                    .any(|spring| spring.moving(now, 0.1)))
    }

    pub(super) fn element(
        &self,
        client: Rect,
        radius: Pixels,
        style: &OnboardingStyle,
        now: Instant,
    ) -> Option<AnyElement> {
        let opacity = self.opacity.value(now);
        if opacity <= 0.0 {
            return None;
        }
        let rects = self.regions.map(|springs| {
            let [x, y, width, height] = springs.map(|spring| spring.value(now));
            Rect {
                x: x - client.x,
                y: y - client.y,
                width: width.max(0.0),
                height: height.max(0.0),
            }
        });
        let stroke = ONBOARDING.ghost_stroke;
        let accent = Rgba {
            a: style.accent.a * opacity,
            ..style.accent
        };
        let fill = Rgba {
            a: accent.a * ONBOARDING.ghost_fill_opacity,
            ..accent
        };
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for rect in rects {
                        // The stroke is centred on the region's edge.
                        let edge = Bounds::new(
                            bounds.origin + point(px(rect.x), px(rect.y))
                                - point(stroke, stroke) / 2.0,
                            size(px(rect.width) + stroke, px(rect.height) + stroke),
                        );
                        window.paint_quad(quad(
                            edge,
                            radius + stroke / 2.0,
                            fill,
                            Edges::all(stroke),
                            accent,
                            BorderStyle::Solid,
                        ));
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
