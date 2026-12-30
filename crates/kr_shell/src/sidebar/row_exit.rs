//! Decorative copies for visible tab and folder rows leaving the virtual list.

use std::{collections::HashMap, ops::Range, time::Instant};

use gpui::{
    AnyElement, Bounds, Edges, FontWeight, IntoElement as _, Pixels, Point, SharedString,
    SubtreeTransform, div, prelude::*, transformed,
};
use kr_core::{
    core::ids::{FolderId, TabId},
    presentation::folder_guides::FolderGuides,
};
use kr_ui::{
    FolderIcon, IconRole, IconSurface, IconView, LiveFolderProviderKind, Theme,
    tokens::tabs::FOLDER,
};

use super::{
    folder_guides::folder_guide_lines, row_motion::Placement, space_slide::StillRow,
    tab_drag::DragSlotKey, tab_row::TabRow,
};

#[derive(Clone, PartialEq)]
pub(super) struct FolderArtwork {
    pub(super) id: FolderId,
    pub(super) name: SharedString,
    pub(super) glyph: Option<SharedString>,
    pub(super) provider: LiveFolderProviderKind,
    pub(super) open: bool,
    pub(super) active: bool,
    pub(super) status: Option<IconRole>,
    pub(super) inset: Pixels,
    /// The lines of the folders around this one.
    pub(super) guides: FolderGuides,
    pub(super) icon_only: bool,
}

impl FolderArtwork {
    pub(super) fn icon(&self, animate: bool) -> FolderIcon {
        FolderIcon::new(("folder-icon", self.id.get()))
            .open(self.open)
            .active(self.active)
            .provider(self.provider)
            .size(FOLDER.size)
            .animate(animate)
            .glyph(self.glyph.clone())
    }

    pub(super) fn title(theme: &Theme) -> gpui::Div {
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(theme.typography.family.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.chrome_ink.text)
    }

    pub(super) fn layout(&self, row_height: Pixels, theme: &Theme) -> gpui::Div {
        div()
            .relative()
            .h(row_height)
            .w_full()
            .flex()
            .items_center()
            .when(self.icon_only, Styled::justify_center)
            .when(!self.icon_only, |el| {
                el.gap(theme.spacing.tab_icon_gap)
                    .pl(self.inset)
                    .pr(theme.spacing.tab_padding)
            })
            .rounded(theme.resolve_radius(theme.radii.tab))
    }

    pub(super) fn status_icon(role: IconRole, theme: &Theme) -> IconView {
        IconView::new(role)
            .size(theme.spacing.icon_size)
            .surface(IconSurface::Chrome)
            .color(theme.chrome_ink.muted)
    }

    pub(super) fn render(&self, slot_height: Pixels, theme: &Theme) -> AnyElement {
        let height = slot_height - theme.spacing.tab_gap;
        div()
            .relative()
            .h(slot_height)
            .pb(theme.spacing.tab_gap)
            .child(
                self.layout(height, theme)
                    .child(div().flex_none().size(FOLDER.size).child(self.icon(false)))
                    .when(!self.icon_only, |row| {
                        row.child(Self::title(theme).child(self.name.clone()))
                    })
                    .when_some(self.status, |row, role| {
                        row.child(div().flex_none().child(Self::status_icon(role, theme)))
                    }),
            )
            .children(folder_guide_lines(self.guides, height, true, theme))
            .into_any_element()
    }
}

struct Captured<T> {
    index: usize,
    artwork: T,
}

#[derive(Clone, Copy)]
pub(super) struct ExitPose {
    pub(super) origin: Point<Pixels>,
    pub(super) opacity: f32,
    pub(super) clip_bottom: Pixels,
}

pub(super) struct ExitRow {
    pub(super) first: Placement,
    pub(super) height: Pixels,
    pub(super) start: Instant,
    pub(super) timing: super::row_motion::Timing,
    pub(super) preceding: Pixels,
    pub(super) total: Pixels,
}

impl ExitRow {
    pub(super) fn sample(&self, now: Instant, theme: &Theme) -> ExitPose {
        let remaining = 1.0 - self.timing.fraction(self.start, now, theme);
        let visible = (self.total * remaining - self.preceding).clamp(Pixels::ZERO, self.height);
        ExitPose {
            origin: self.first.origin,
            opacity: self.first.opacity * remaining,
            clip_bottom: (self.height - visible).max(self.first.clip_bottom),
        }
    }

    pub(super) fn active(&self, now: Instant, theme: &Theme) -> bool {
        now.saturating_duration_since(self.start) < self.timing.duration(theme)
    }
}

#[derive(Default)]
pub(super) struct RowExits {
    tabs: HashMap<TabId, Captured<TabRow>>,
    folders: HashMap<FolderId, Captured<FolderArtwork>>,
    pub(super) rows: Vec<ExitRow>,
}

impl RowExits {
    pub(super) fn capture_tab(&mut self, id: TabId, index: usize, row: &TabRow) {
        if let Some(existing) = self.tabs.get_mut(&id) {
            existing.index = index;
            if existing.artwork.same_exit_artwork(row) {
                return;
            }
            existing.artwork = row.frozen_copy();
            return;
        }
        self.tabs.insert(
            id,
            Captured {
                index,
                artwork: row.frozen_copy(),
            },
        );
    }

    pub(super) fn capture_folder(&mut self, index: usize, artwork: &FolderArtwork) {
        if let Some(existing) = self.folders.get_mut(&artwork.id) {
            existing.index = index;
            if existing.artwork == *artwork {
                return;
            }
            existing.artwork = artwork.clone();
            return;
        }
        self.folders.insert(
            artwork.id,
            Captured {
                index,
                artwork: artwork.clone(),
            },
        );
    }

    /// Hands over what a tab or folder row showed last.
    pub(super) fn take_still(&mut self, key: DragSlotKey) -> Option<StillRow> {
        match key {
            DragSlotKey::Tab(id) => {
                let row = self.tabs.remove(&id)?.artwork;
                Some(StillRow::Tab(Box::new(row)))
            }
            DragSlotKey::Folder(id) => Some(StillRow::Folder(self.folders.remove(&id)?.artwork)),
            DragSlotKey::PinnedHeader | DragSlotKey::TodayHeader | DragSlotKey::NewTabRow => None,
        }
    }

    pub(super) fn trim(&mut self, visible: Range<usize>) {
        self.tabs.retain(|id, row| {
            visible.contains(&row.index)
                || self
                    .rows
                    .iter()
                    .any(|exit| exit.first.key() == DragSlotKey::Tab(*id))
        });
        self.folders.retain(|id, row| {
            visible.contains(&row.index)
                || self
                    .rows
                    .iter()
                    .any(|exit| exit.first.key() == DragSlotKey::Folder(*id))
        });
    }

    pub(super) fn clear(&mut self) {
        self.rows.clear();
        self.tabs.clear();
        self.folders.clear();
    }

    pub(super) fn render(
        &self,
        viewport: Bounds<Pixels>,
        now: Instant,
        theme: &Theme,
    ) -> impl Iterator<Item = AnyElement> {
        self.rows.iter().filter_map(move |row| {
            let pose = row.sample(now, theme);
            if pose.opacity <= 0.0 || pose.clip_bottom >= row.height {
                return None;
            }
            let key = row.first.key();
            let content = match key {
                DragSlotKey::Tab(id) => {
                    self.tabs.get(&id)?.artwork.frozen_copy().into_any_element()
                }
                DragSlotKey::Folder(id) => self.folders.get(&id)?.artwork.render(row.height, theme),
                DragSlotKey::PinnedHeader | DragSlotKey::TodayHeader | DragSlotKey::NewTabRow => {
                    return None;
                }
            };
            let position = pose.origin - viewport.origin;
            Some(
                div()
                    .absolute()
                    .left(position.x)
                    .top(position.y)
                    .w(viewport.size.width)
                    .h(row.height)
                    .child(transformed(
                        div().size_full().child(content),
                        SubtreeTransform {
                            opacity: pose.opacity,
                            clip_insets: Some(Edges {
                                bottom: pose.clip_bottom,
                                ..Edges::default()
                            }),
                            ..SubtreeTransform::default()
                        },
                    ))
                    .into_any_element(),
            )
        })
    }
}
