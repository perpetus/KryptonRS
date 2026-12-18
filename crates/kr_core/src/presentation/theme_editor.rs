// SPDX-License-Identifier: MPL-2.0
//! Workspace theme editor display and normalized dial geometry.

use crate::core::{
    geometry::{Point, Rect},
    ids::SpaceId,
};
use crate::metrics::{
    theme_editor as tokens,
    theme_presets::{
        MAX_THEME_PRESETS_PER_PAGE, THEME_PRESET_PAGE_COUNT, THEME_PRESETS, ThemePreset,
    },
};
use crate::model::{
    appearance::WindowMaterialKind,
    workspace_theme::{MAX_THEME_POINTS, WorkspaceTheme},
};
use crate::state::{theme_editor_state::ThemeEditorState, workspaces::WorkspacesState};

/// The visible theme editor and the current page of browser-indexed presets.
#[derive(Debug)]
pub struct ThemeEditor<'a> {
    pub space: Option<SpaceId>,
    pub name: &'a str,
    pub value: &'a WorkspaceTheme,
    pub page: usize,
    pub first_preset: usize,
    pub presets: &'static [ThemePreset],
    pub primary_only: bool,
    pub can_add: bool,
    pub can_remove: bool,
    pub can_harmonize: bool,
    pub previous_page: bool,
    pub next_page: bool,
}

/// Keep preset indices stable and only expose edits allowed for the selected material.
#[must_use]
pub fn present_theme_editor<'a>(
    editor: Option<&'a ThemeEditorState>,
    workspaces: &'a WorkspacesState,
    material: WindowMaterialKind,
) -> Option<ThemeEditor<'a>> {
    let editor = editor?;
    let page = editor.page;
    let first = THEME_PRESETS.partition_point(|preset| preset.page < page);
    let end = THEME_PRESETS.partition_point(|preset| preset.page <= page);
    let primary_only = material.is_native();
    let point_count = editor.value.point_count;
    let name = editor
        .space
        .and_then(|space| workspaces.find(space))
        .map_or("", |space| space.name.as_str());
    Some(ThemeEditor {
        space: editor.space,
        name,
        value: &editor.value,
        page,
        first_preset: first,
        presets: THEME_PRESETS.split_at(end).0.split_at(first).1,
        primary_only,
        can_add: !primary_only && point_count > 0 && point_count < MAX_THEME_POINTS,
        can_remove: point_count > 0 && (!primary_only || point_count == 1),
        can_harmonize: !primary_only && point_count > 1,
        previous_page: page > 0,
        next_page: page < THEME_PRESET_PAGE_COUNT - 1,
    })
}

/// Pick the nearest point. Equal distances choose the last point, including
/// when two handles overlap. Positions stay normalized as the dial resizes.
#[must_use]
pub fn hit_theme_point(theme: &WorkspaceTheme, position: Point, side: f32) -> Option<usize> {
    if side <= 0.0 || !position.x.is_finite() || !position.y.is_finite() {
        return None;
    }
    let points = theme.points.get(..theme.point_count)?;
    let mut hit = None;
    let mut nearest = side;
    for (index, point) in points.iter().enumerate() {
        let radius = if index == 0 {
            tokens::PRIMARY_SIZE / 2.0 + tokens::PRIMARY_BORDER
        } else {
            tokens::SECONDARY_SIZE / 2.0 + tokens::SECONDARY_BORDER
        };
        let distance = (point.position.x - position.x).hypot(point.position.y - position.y) * side;
        if distance <= radius && distance <= nearest {
            nearest = distance;
            hit = Some(index);
        }
    }
    hit
}

/// Place the editor on the page side of the sidebar within the available client area.
#[must_use]
pub const fn place_theme_editor(
    client: Rect,
    sidebar: Rect,
    desired_height: f32,
    on_right: bool,
) -> Rect {
    let (edge, available) = if on_right {
        let edge = sidebar.x - tokens::PADDING;
        (edge, edge - client.x)
    } else {
        let edge = sidebar.right() + tokens::PADDING;
        (edge, client.right() - edge)
    };
    let width = available.min(tokens::WIDTH).max(0.0);
    Rect {
        x: if on_right { edge - width } else { edge },
        y: client.y + tokens::PADDING,
        width,
        height: desired_height.clamp(0.0, (client.height - 2.0 * tokens::PADDING).max(0.0)),
    }
}

/// Dial and controls layout at the actual editor width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeEditorGeometry {
    pub canvas_side: f32,
    pub preset_columns: usize,
    pub stacked_controls: bool,
}

/// Size the dial from the inner width and stack controls if the dials no longer fit.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The layout uses the whole number of swatches that fit"
)]
pub fn measure_theme_editor(width: f32) -> ThemeEditorGeometry {
    let canvas_side = (width - 2.0 * (tokens::PADDING + tokens::BORDER_WIDTH)).max(0.0);
    let controls_width = (canvas_side
        - 2.0 * (tokens::CONTROLS_PADDING_INLINE + tokens::CONTROLS_BORDER_WIDTH))
        .max(0.0);
    let palette = (controls_width - 2.0 * (tokens::PAGE_BUTTON_SIZE + tokens::PADDING)).max(0.0);
    let columns = (palette / tokens::SWATCH_SIZE.max(1.0)) as usize;
    let stacked_width = 2.0 * tokens::PADDING
        + (2.0 * tokens::DIAL_SIZE_REM + tokens::CONTROL_GAP_REM) * tokens::REFERENCE_FONT_SIZE;
    ThemeEditorGeometry {
        canvas_side,
        preset_columns: columns.clamp(1, MAX_THEME_PRESETS_PER_PAGE),
        stacked_controls: controls_width < stacked_width,
    }
}
