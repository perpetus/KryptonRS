//! What a floating bar draws around itself where the interface has taken the
//! page's place.
//!
//! The system cuts each of the interface's windows away under the ones above
//! it, the see-through parts of those included. Around a floating bar the
//! browser's own page would show, which the new tab page and the chat cover.

use gpui::prelude::*;
use gpui::{AnyElement, App, Bounds, Div, Path, PathBuilder, Pixels, Rgba, canvas, div, point, px};
use kr_core::core::geometry::{Point, Rect};
use kr_ui::ActiveTheme as _;

use super::start_page::{page_dim, page_ground};
use crate::{
    ChatPart, ShellSession,
    chrome::{
        backdrop::core_color_to_rgba,
        reveal_material::{BarFill, BarPlace},
    },
};

/// The chat's parts that the interface draws itself.
const CHAT_PARTS: [ChatPart; 3] = [ChatPart::Top, ChatPart::Bottom, ChatPart::Edge];

/// Whether the bar in `island` floats over something that the interface draws.
/// Both are in window client DIPs, like everything here that isn't a bar.
pub(crate) fn floats_over_cover(session: &ShellSession, island: Rect) -> bool {
    overlaps(session.start_page_region(), island)
        || CHAT_PARTS
            .iter()
            .any(|part| overlaps(session.chat_region(*part), island))
}

/// The page around `bar` in its window at `island`.
pub(crate) fn page_under(
    session: &ShellSession,
    island: Rect,
    bar: BarPlace,
    fill: BarFill,
    cx: &App,
) -> AnyElement {
    let whole = Rect {
        width: island.width,
        height: island.height,
        ..Rect::default()
    };
    // The system draws a bar's material below this window's own drawing, so
    // that one has to stay free.
    let pieces = match fill {
        BarFill::Clear => around(bar.bounds, whole).to_vec(),
        BarFill::Floor(_) => vec![whole],
    };
    let under = div().absolute().inset_0().children(
        pieces
            .into_iter()
            .filter(|piece| !piece.is_empty())
            .map(|piece| {
                placed(piece).overflow_hidden().children(covers(
                    session,
                    piece.offset(island.x, island.y),
                    cx,
                ))
            }),
    );
    if fill != BarFill::Clear || bar.radius <= px(0.0) {
        return under.into_any_element();
    }
    let corners = corner_inks(session, island, bar.bounds, cx);
    let radius = bar.radius;
    under
        .child(
            placed(bar.bounds).child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        for (corner, ink) in corner_paths(bounds, radius).into_iter().zip(corners) {
                            if let Some((corner, ink)) = corner.zip(ink) {
                                window.paint_path(corner, ink);
                            }
                        }
                    },
                )
                .size_full(),
            ),
        )
        .into_any_element()
}

fn overlaps(one: Rect, other: Rect) -> bool {
    !one.is_empty()
        && !other.is_empty()
        && one.x < other.right()
        && other.x < one.right()
        && one.y < other.bottom()
        && other.y < one.bottom()
}

fn placed(at: Rect) -> Div {
    div()
        .absolute()
        .left(px(at.x))
        .top(px(at.y))
        .w(px(at.width))
        .h(px(at.height))
}

/// `whole` without `bar`: above it, below it, and beside it.
fn around(bar: Rect, whole: Rect) -> [Rect; 4] {
    let left = bar.x.clamp(0.0, whole.width);
    let right = bar.right().clamp(left, whole.width);
    let top = bar.y.clamp(0.0, whole.height);
    let bottom = bar.bottom().clamp(top, whole.height);
    let part = |x: f32, y: f32, end_x: f32, end_y: f32| Rect {
        x,
        y,
        width: end_x - x,
        height: end_y - y,
    };
    [
        part(0.0, 0.0, whole.width, top),
        part(0.0, bottom, whole.width, whole.height),
        part(0.0, top, left, bottom),
        part(right, top, whole.width, bottom),
    ]
}

/// What the interface draws at `piece`.
fn covers(session: &ShellSession, piece: Rect, cx: &App) -> Vec<Div> {
    let mut covers = Vec::new();
    let page = session.start_page_region();
    if overlaps(page, piece) {
        covers.push(placed(page.offset(-piece.x, -piece.y)).child(page_ground(session, cx)));
    }
    let plain = cx.theme().palette.page_background;
    covers.extend(CHAT_PARTS.iter().filter_map(|part| {
        let region = session.chat_region(*part);
        overlaps(region, piece).then(|| placed(region.offset(-piece.x, -piece.y)).bg(plain))
    }));
    covers
}

/// The colours beside the bar's rounded corners, from the upper left one
/// around. The corners are too small for the gradient to change in them.
fn corner_inks(session: &ShellSession, island: Rect, bar: Rect, cx: &App) -> [Option<Rgba>; 4] {
    let dim = 1.0 - page_dim(cx.theme());
    let plain = cx.theme().palette.page_background;
    let page = session.start_page_region();
    let inside = 1.0;
    [
        (bar.x + inside, bar.y + inside),
        (bar.right() - inside, bar.y + inside),
        (bar.right() - inside, bar.bottom() - inside),
        (bar.x + inside, bar.bottom() - inside),
    ]
    .map(|(x, y)| {
        let at = Point {
            x: x + island.x,
            y: y + island.y,
        };
        if page.contains(at) {
            let ink = core_color_to_rgba(session.backdrop_color_at(at, cx));
            return Some(Rgba {
                r: ink.r * dim,
                g: ink.g * dim,
                b: ink.b * dim,
                a: 1.0,
            });
        }
        CHAT_PARTS
            .iter()
            .any(|part| session.chat_region(*part).contains(at))
            .then_some(plain)
    })
}

/// What a rounded rectangle leaves of its corners, in the same order.
fn corner_paths(bounds: Bounds<Pixels>, radius: Pixels) -> [Option<Path>; 4] {
    let (left, top) = (bounds.origin.x, bounds.origin.y);
    let (right, bottom) = (left + bounds.size.width, top + bounds.size.height);
    let r = radius
        .min(bounds.size.width / 2.0)
        .min(bounds.size.height / 2.0);
    // Each corner with the ways into the rectangle along its two edges.
    [
        (left, top, r, r, false),
        (right, top, -r, r, true),
        (right, bottom, -r, -r, false),
        (left, bottom, r, -r, true),
    ]
    .map(|(x, y, across, down, clockwise)| {
        let mut path = PathBuilder::fill();
        path.move_to(point(x, y));
        path.line_to(point(x + across, y));
        path.arc_to(point(r, r), px(0.0), false, clockwise, point(x, y + down));
        path.close();
        path.build().ok()
    })
}
