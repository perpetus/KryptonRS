//! A tab's row as a drop would leave it: its tabs in their boxes, and a
//! placeholder on the side the dragged tab would take.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{AnyElement, Corners, Div, Pixels, RenderImage, Rgba, SharedString, div, px};
use kr_core::{
    core::ids::TabId,
    model::{appearance::AppearanceFlag, multi_page::split::MAX_SPLIT_MEMBERS},
};
use kr_ui::{
    ChromeInk, ContainerMarker, ContainerMarkerOrientation, IconSurface, Theme,
    tokens::{
        motion::{SPLIT_PREVIEW_MS, curves},
        tabs::SPLIT_VIEW,
    },
};

use super::{DisplayedRow, DropTarget, TabDragState};
use crate::{
    ShellSession,
    chrome::backdrop::core_color_to_rgba,
    sidebar::{split_box::SplitBox, tab_row::render_site_icon},
};

/// How far the placeholder before each tab, and after the last, has opened. A
/// full split takes no more tabs, so there is always room for the last one.
type Gaps = [f32; MAX_SPLIT_MEMBERS];

struct Opening {
    row: TabId,
    open: Option<usize>,
    from: Gaps,
    start: Instant,
    duration: Duration,
}

impl Opening {
    fn sample(&self, now: Instant) -> Gaps {
        let elapsed = now.saturating_duration_since(self.start);
        let progress = if elapsed >= self.duration {
            1.0
        } else {
            curves::SPLIT_PREVIEW.evaluate(elapsed.as_secs_f32() / self.duration.as_secs_f32())
        };
        std::array::from_fn(|index| {
            let from = self.from.get(index).copied().unwrap_or_default();
            let to = if self.open == Some(index) { 1.0 } else { 0.0 };
            from + (to - from) * progress
        })
    }

    fn is_moving(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) < self.duration
    }
}

struct Face {
    title: SharedString,
    favicon: Option<Arc<RenderImage>>,
    container: Option<Rgba>,
}

/// How the row that opens looks otherwise.
#[derive(Clone, Copy)]
pub(crate) struct PreviewLook {
    pub(crate) height: Pixels,
    /// Space before the row's first tab, inside a folder.
    pub(crate) indent: Pixels,
    pub(crate) icon_only: bool,
    pub(crate) horizontal: bool,
    /// Whether a selected row fills itself, rather than its surroundings.
    pub(crate) fills: bool,
    pub(crate) ink: ChromeInk,
}

/// The rows opening for the dragged tab, and those closing again behind it.
#[derive(Default)]
pub(crate) struct SplitPreviews {
    rows: Vec<Opening>,
    dragged: Option<Face>,
}

impl SplitPreviews {
    /// Opens the row under the drag where a drop would go, and closes the rest.
    pub(crate) fn follow(
        &mut self,
        drag: &TabDragState,
        rows: &[DisplayedRow],
        animate: bool,
        theme: &Theme,
        now: Instant,
    ) {
        let place = placeholder(drag.target, rows);
        if self.rows.is_empty() && place.is_none() {
            return;
        }
        let duration = if animate {
            theme.duration(SPLIT_PREVIEW_MS)
        } else {
            Duration::ZERO
        };
        if let Some((row, _)) = place {
            self.dragged = Some(Face {
                title: drag.label.clone(),
                favicon: drag.favicon.clone(),
                container: None,
            });
            if !self.rows.iter().any(|opening| opening.row == row) {
                self.rows.push(Opening {
                    row,
                    open: None,
                    from: Gaps::default(),
                    start: now,
                    duration: Duration::ZERO,
                });
            }
        }
        for opening in &mut self.rows {
            let open = place
                .filter(|(row, _)| *row == opening.row)
                .map(|(_, index)| index);
            if opening.open != open {
                opening.from = opening.sample(now);
                opening.open = open;
                opening.start = now;
                opening.duration = duration;
            }
        }
    }

    /// Forgets the rows that closed. Returns whether any still moves.
    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        self.rows
            .retain(|opening| opening.open.is_some() || opening.is_moving(now));
        self.rows.iter().any(|opening| opening.is_moving(now))
    }

    /// The browser made the split, so the row shows it by itself.
    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.dragged = None;
    }

    pub(crate) fn render(
        &self,
        row: DisplayedRow,
        session: &ShellSession,
        look: PreviewLook,
        theme: &Theme,
        now: Instant,
    ) -> Option<AnyElement> {
        let opening = self
            .rows
            .iter()
            .find(|opening| row.tab_id() == Some(opening.row))?;
        let dragged = self.dragged.as_ref()?;
        let gaps = opening.sample(now);
        let (tabs, split) = members(row);

        let store = session.store();
        let presented = store.multi_page().presented_tab(store.tabs().active());
        let selected = presented.is_some_and(|tab| tabs.contains(&Some(tab)));
        let hide_default = store
            .settings()
            .appearance()
            .flags
            .has(AppearanceFlag::HideDefaultContainerMarkers);
        // A row that isn't split yet gets its box as it opens.
        let boxed = if split {
            1.0
        } else {
            gaps.iter().sum::<f32>().clamp(0.0, 1.0)
        };

        let mut cells = Vec::with_capacity(2 * MAX_SPLIT_MEMBERS);
        for (index, &gap) in gaps.iter().enumerate() {
            if gap > 0.0 {
                cells.push(placeholder_cell(gap, dragged, look, theme));
            }
            let Some(tab) = tabs
                .get(index)
                .copied()
                .flatten()
                .and_then(|id| store.tabs().find(id))
            else {
                continue;
            };
            let marker = store.containers().marker(tab.id, tab.space, hide_default);
            let face = Face {
                title: SharedString::from(Arc::clone(&tab.title)),
                favicon: tab.favicon.and_then(|image| session.resolve_image(image)),
                container: (marker.a() > 0).then(|| core_color_to_rgba(marker)),
            };
            cells.push(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(SplitBox::tab(selected, theme).element(theme).opacity(boxed))
                    .child(face.element(selected, look, theme)),
            );
        }

        Some(
            div()
                .relative()
                .h(look.height)
                .w_full()
                .flex()
                .items_center()
                .when(!look.icon_only, |row| {
                    row.pl(SPLIT_VIEW.row_padding + look.indent)
                        .pr(SPLIT_VIEW.row_padding)
                })
                .rounded(theme.resolve_radius(theme.radii.tab))
                .when(selected && look.fills, |row| {
                    row.bg(theme.palette.tab_active)
                })
                .children(cells)
                .into_any_element(),
        )
    }
}

impl Face {
    fn element(&self, selected: bool, look: PreviewLook, theme: &Theme) -> Div {
        let (text, icon) = if selected {
            (theme.palette.text, theme.palette.icon)
        } else {
            (look.ink.text, look.ink.icon)
        };
        let padding = if look.icon_only {
            px(0.0)
        } else {
            SPLIT_VIEW.member_padding + SPLIT_VIEW.member_content_padding
        };
        div()
            .relative()
            .size_full()
            .px(padding)
            .flex()
            .items_center()
            .gap(theme.spacing.tab_icon_gap)
            .when(look.icon_only, Styled::justify_center)
            .when_some(self.container, |face, color| {
                let radius = theme.resolve_radius(theme.radii.tab);
                face.child(
                    ContainerMarker::new(color, Corners::all(radius)).orientation(
                        if look.horizontal {
                            ContainerMarkerOrientation::Horizontal
                        } else {
                            ContainerMarkerOrientation::Vertical
                        },
                    ),
                )
            })
            .child(render_site_icon(
                self.favicon.clone(),
                icon,
                IconSurface::Chrome,
                theme.spacing.icon_size,
            ))
            .when(!look.icon_only, |face| {
                face.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(text)
                        .font_family(theme.typography.family.clone())
                        .text_size(theme.scale_font(theme.typography.size))
                        .child(self.title.clone()),
                )
            })
    }
}

fn placeholder_cell(open: f32, dragged: &Face, look: PreviewLook, theme: &Theme) -> Div {
    div()
        .relative()
        .flex_basis(px(0.0))
        .flex_grow(open)
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .opacity(open)
        .child(SplitBox::placeholder(theme).element(theme))
        .child(
            dragged
                .element(false, look, theme)
                .opacity(SPLIT_VIEW.placeholder_content),
        )
}

/// The tabs a row shows, and whether they are a split already.
const fn members(row: DisplayedRow) -> ([Option<TabId>; MAX_SPLIT_MEMBERS], bool) {
    match row {
        DisplayedRow::Tab {
            id, split_panes, ..
        } => {
            if split_panes[0].is_some() {
                (split_panes, true)
            } else {
                ([Some(id), None, None, None], false)
            }
        }
        DisplayedRow::Folder { .. }
        | DisplayedRow::PinnedHeader
        | DisplayedRow::TodayHeader
        | DisplayedRow::NewTabRow => ([None; MAX_SPLIT_MEMBERS], false),
    }
}

/// The row a drop would split, and the dragged tab's place in it.
fn placeholder(target: DropTarget, rows: &[DisplayedRow]) -> Option<(TabId, usize)> {
    let DropTarget::Split { row, pane, side } = target else {
        return None;
    };
    let shown = rows.iter().find(|shown| shown.tab_id() == Some(row))?;
    let (tabs, _) = members(*shown);
    let neighbour = tabs.iter().position(|tab| *tab == Some(pane))?;
    Some((row, side.index(neighbour)))
}
