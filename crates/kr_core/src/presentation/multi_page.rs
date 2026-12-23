//! Split pane rows and previews, and shared colors for multi-page controls.

use crate::core::{
    color::{Color, mix},
    geometry::Rect,
    ids::{SpaceId, SplitGroupId, TabId},
};
use crate::metrics::multi_page as metrics;
use crate::metrics::quick_window::{INTRO_WIDTH, OVERLAY_INSET};
use crate::model::{
    multi_page::{
        glance::{GlancePhase, GlanceState},
        split::{MAX_SPLIT_MEMBERS, SplitLayout, make_split},
        split_layout::{MultiPageGeometry, layout_split},
    },
    tabs::TabFlag,
    ui_text::split::SplitText,
    workspace_theme::hsl,
};
use crate::presentation::tabs::{TabItem, present_tab_item, split_representative};
use crate::state::{
    multi_page_state::{MultiPageState, SplitChooserState},
    tabs::TabsState,
};

/// The kind of drop a target tab accepts while the pointer is over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitDrop {
    Reorder,
    Available,
    Blocked,
}

/// The prompt is shown only for an open Glance with a pending prompt.
#[must_use]
pub fn present_glance_prompt(pages: &MultiPageState) -> Option<GlanceState> {
    let glance = pages.glance();
    (matches!(glance.phase(), GlancePhase::Open(_)) && glance.prompt_due).then_some(glance)
}

/// The Glance prompt measures inside the inset intersection of its page and the client.
/// The width is capped and right-aligned before measuring the wrapping text.
#[must_use]
pub fn glance_prompt_measure_bounds(client: Rect, page: Rect) -> Option<Rect> {
    let x = client.x.max(page.x) + OVERLAY_INSET;
    let y = client.y.max(page.y) + OVERLAY_INSET;
    let right = client.right().min(page.right()) - OVERLAY_INSET;
    let bottom = client.bottom().min(page.bottom()) - OVERLAY_INSET;
    if right <= x || bottom <= y {
        return None;
    }
    let width = INTRO_WIDTH.min(right - x);
    Some(Rect {
        x: right - width,
        y,
        width,
        height: bottom - y,
    })
}

/// Hides the prompt when its content cannot fit at the measured width.
#[must_use]
pub fn place_glance_prompt(measure_bounds: Rect, measured_height: f32) -> Option<Rect> {
    (measured_height > 0.0 && measured_height <= measure_bounds.height).then_some(Rect {
        height: measured_height,
        ..measure_bounds
    })
}

/// Reusable candidate list for the split chooser. Only the browser's tab order
/// and the active workspace affect membership while the chooser is open.
#[derive(Debug, Default)]
pub struct SplitChooserCandidates {
    tabs: Vec<TabId>,
}

impl SplitChooserCandidates {
    /// Refresh on opening the chooser and on tab or workspace updates.
    pub fn rebuild(&mut self, tabs: &TabsState, pages: &MultiPageState, space: Option<SpaceId>) {
        self.tabs.clear();
        if pages.chooser().is_none() {
            return;
        }
        self.tabs.extend(tabs.tabs().iter().filter_map(|tab| {
            (!pages.is_transient_tab(tab.id)
                && (tab.flags.has(TabFlag::Favorite) || space.is_none() || tab.space == space))
                .then_some(tab.id)
        }));
    }

    /// Borrow the chooser and its candidates when the surface is visible.
    #[must_use]
    pub fn present<'a>(
        &'a self,
        pages: &'a MultiPageState,
        snap_layouts: bool,
    ) -> Option<SplitChooser<'a>> {
        Some(SplitChooser {
            state: pages.chooser()?,
            snap_layouts,
            candidates: &self.tabs,
        })
    }
}

/// Visible split chooser configuration and browser-ordered candidates.
#[derive(Clone, Copy, Debug)]
pub struct SplitChooser<'a> {
    pub state: &'a SplitChooserState,
    pub snap_layouts: bool,
    candidates: &'a [TabId],
}

impl SplitChooser<'_> {
    /// Tab IDs in browser order, ready for virtualized views to resolve by row.
    #[must_use]
    pub const fn candidate_ids(&self) -> &[TabId] {
        self.candidates
    }

    /// Borrow tab names and images from live state without cloning either.
    pub fn candidates<'a>(&'a self, tabs: &'a TabsState) -> impl Iterator<Item = TabItem<'a>> {
        self.candidates
            .iter()
            .filter_map(|&id| tabs.find(id))
            .map(|tab| present_tab_item(tab, None))
    }
}

/// One menu choice uses the live topology and a translated label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitLayoutChoice {
    pub layout: SplitLayout,
    pub label: SplitText,
    pub preview_members: usize,
}

impl SplitLayoutChoice {
    const fn new(layout: SplitLayout, label: SplitText, preview_members: usize) -> Self {
        Self {
            layout,
            label,
            preview_members,
        }
    }
}

/// Choices in the source menu order.
pub const SPLIT_LAYOUT_CHOICES: [SplitLayoutChoice; 10] = [
    SplitLayoutChoice::new(SplitLayout::Columns, SplitText::SplitColumns, 2),
    SplitLayoutChoice::new(SplitLayout::Rows, SplitText::SplitRows, 2),
    SplitLayoutChoice::new(SplitLayout::Grid, SplitText::SplitGrid, 4),
    SplitLayoutChoice::new(SplitLayout::WideLeft, SplitText::SplitWideLeft, 2),
    SplitLayoutChoice::new(SplitLayout::WideRight, SplitText::SplitWideRight, 2),
    SplitLayoutChoice::new(SplitLayout::WideCenter, SplitText::SplitWideCenter, 3),
    SplitLayoutChoice::new(SplitLayout::MainLeft, SplitText::SplitMainLeft, 3),
    SplitLayoutChoice::new(SplitLayout::MainRight, SplitText::SplitMainRight, 3),
    SplitLayoutChoice::new(SplitLayout::MainTop, SplitText::SplitMainTop, 3),
    SplitLayoutChoice::new(SplitLayout::MainBottom, SplitText::SplitMainBottom, 3),
];

/// Draw a choice with the same layout function used by actual pages.
#[must_use]
pub fn present_split_layout_preview(
    choice: SplitLayoutChoice,
    bounds: Rect,
    gap: f32,
    right_to_left: bool,
) -> MultiPageGeometry {
    let [Some(first), Some(second), Some(third), Some(fourth)] = [1, 2, 3, 4].map(TabId::from_raw)
    else {
        return MultiPageGeometry::default();
    };
    let ids = [first, second, third, fourth];
    let Some(tabs) = ids.get(..choice.preview_members) else {
        return MultiPageGeometry::default();
    };
    let Some(group_id) = SplitGroupId::from_raw(1) else {
        return MultiPageGeometry::default();
    };
    let Ok(group) = make_split(group_id, SpaceId::from_raw(1), tabs, first, choice.layout) else {
        return MultiPageGeometry::default();
    };
    layout_split(&group, bounds, gap, right_to_left).unwrap_or_default()
}

/// The tab strip's pane items for a split group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitRow<'a> {
    pub id: SplitGroupId,
    pub representative: TabId,
    pub revision: u64,
    pub layout: SplitLayout,
    members: [Option<TabItem<'a>>; MAX_SPLIT_MEMBERS],
    count: usize,
}

impl<'a> SplitRow<'a> {
    /// Keep the pane order even if a member is temporarily unavailable.
    #[must_use]
    pub fn members(&self) -> &[Option<TabItem<'a>>] {
        self.members.split_at(self.count).0
    }
}

/// Present a split group from any of its members.
#[must_use]
pub fn present_split_row<'a>(
    tabs: &'a TabsState,
    pages: &MultiPageState,
    tab: TabId,
) -> Option<SplitRow<'a>> {
    let group = pages.split_for_tab(tab)?;
    let mut row = SplitRow {
        id: group.id,
        representative: split_representative(group),
        revision: group.revision,
        layout: group.layout,
        count: group.tabs().len(),
        members: [None; MAX_SPLIT_MEMBERS],
    };
    for (&id, member) in group.tabs().iter().zip(&mut row.members) {
        *member = tabs
            .find(id)
            .map(|tab| present_tab_item(tab, Some(group.active)));
    }
    Some(row)
}

/// Use the opaque accent for the focused pane. Light themes lower its HSL lightness.
#[must_use]
#[expect(
    clippy::float_cmp,
    clippy::manual_midpoint,
    reason = "Hue branches identify the exact maximum channel and retain the source lightness arithmetic"
)]
pub fn split_outline_color(accent: Color, dark: bool) -> Color {
    if accent.a() == 0 {
        return Color::default();
    }
    let accent = accent.with_alpha(255);
    if dark {
        return accent;
    }

    let r = f32::from(accent.r()) / 255.0;
    let g = f32::from(accent.g()) / 255.0;
    let b = f32::from(accent.b()) / 255.0;
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let range = high - low;
    let lightness = (high + low) / 2.0;
    let (hue, saturation) = if range > 0.0 {
        let hue = if high == r {
            (g - b) / range + if g < b { 6.0 } else { 0.0 }
        } else if high == g {
            (b - r) / range + 2.0
        } else {
            (r - g) / range + 4.0
        };
        (hue / 6.0, range / (1.0 - (2.0 * lightness - 1.0).abs()))
    } else {
        (0.0, 0.0)
    };
    hsl(hue, saturation, lightness - metrics::OUTLINE_LIGHT_DARKEN)
}

/// The active theme's inputs to the Glance button color rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlanceButtonTheme {
    pub accent: Color,
    pub text: Color,
    pub overlay: Color,
    pub selection: Color,
    pub dark: bool,
    pub high_contrast: bool,
    pub show_shadows: bool,
}

/// Resolved Glance button colors, including the two shadow strengths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlanceColors {
    pub button: Color,
    pub button_hover: Color,
    pub button_icon: Color,
    pub shadow: Color,
    pub button_shadow: Color,
}

/// Select system colors in high contrast and keep shadows conditional on theme settings.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded shadow alpha to a byte"
)]
pub const fn glance_button_colors(theme: GlanceButtonTheme) -> GlanceColors {
    if theme.high_contrast {
        return GlanceColors {
            button: theme.overlay,
            button_hover: theme.selection,
            button_icon: theme.text,
            shadow: Color(0),
            button_shadow: Color(0),
        };
    }
    let accent = if theme.accent.a() == 0 {
        theme.text
    } else {
        theme.accent.with_alpha(255)
    };
    let (button, button_hover) = if theme.dark {
        (metrics::BUTTON_DARK, metrics::HOVER_DARK)
    } else {
        (metrics::BUTTON_LIGHT, metrics::HOVER_LIGHT)
    };
    let (shadow, button_shadow) = if theme.show_shadows {
        (
            metrics::CARD_SHADOW.with_alpha((metrics::SHADOW_ALPHA * 255.0).round() as u8),
            metrics::CARD_SHADOW.with_alpha((metrics::BUTTON_SHADOW_ALPHA * 255.0).round() as u8),
        )
    } else {
        (Color(0), Color(0))
    };
    GlanceColors {
        button: mix(button, accent, metrics::BUTTON_PRIMARY_MIX),
        button_hover,
        button_icon: accent,
        shadow,
        button_shadow,
    }
}
