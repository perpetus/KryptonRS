use std::{collections::HashMap, f32::consts::TAU};

use crate::core::{
    color::Color,
    geometry::Point,
    ids::SpaceId,
    result::{Error, ErrorCode, Result},
};
use crate::metrics::{
    theme_presets::{THEME_PRESET_PAGE_COUNT, THEME_PRESETS},
    workspace_theme::{
        COLOR_DISTANCE_BIAS, COLOR_OFFSET, COLOR_PADDING, COLOR_REFERENCE_SIZE, MAX_OPACITY,
        MIN_OPACITY, TEXTURE_STEPS,
    },
};
use crate::model::{
    appearance::WindowMaterialKind,
    workspace_theme::{
        MAX_THEME_POINTS, ThemeColorMode, ThemeEdit, ThemeHarmony, ThemeScheme, WorkspaceTheme,
        clamp_theme_point, hsl, theme_from_accent,
    },
};
use crate::state::{onboarding_state::OnboardingState, workspaces::WorkspacesState};

/// Changes visible to the window or the editor independently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChange {
    #[default]
    Unchanged,
    Editor,
    Window,
    WindowAndEditor,
}

/// The current workspace appearance draft and the preset page it displays.
#[derive(Debug)]
pub struct ThemeEditorState {
    pub generation: u64,
    pub space: Option<SpaceId>,
    pub value: WorkspaceTheme,
    pub page: usize,
    pub edited: bool,
    original: WorkspaceTheme,
}

/// Browser-saved workspace themes and the local editor session.
#[derive(Debug, Default)]
pub struct WorkspaceThemesState {
    themes: HashMap<Option<SpaceId>, WorkspaceTheme>,
    editor: Option<ThemeEditorState>,
    generation: u64,
}

impl WorkspaceThemesState {
    /// Returns the active theme editor, if visible.
    #[must_use]
    pub const fn editor(&self) -> Option<&ThemeEditorState> {
        self.editor.as_ref()
    }

    /// Applies a browser theme and updates a matching draft.
    pub fn set_theme(
        &mut self,
        space: Option<SpaceId>,
        theme: WorkspaceTheme,
    ) -> Result<ThemeChange> {
        if !valid_workspace_theme(&theme) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "invalid workspace theme",
            ));
        }
        if self.themes.get(&space) == Some(&theme) {
            return Ok(ThemeChange::Unchanged);
        }
        let change = if let Some(editor) = &mut self.editor
            && editor.space == space
            && !editor.edited
            && editor.value != theme
        {
            editor.value = theme.clone();
            editor.original = theme.clone();
            ThemeChange::WindowAndEditor
        } else {
            ThemeChange::Window
        };
        self.themes.insert(space, theme);
        Ok(change)
    }

    /// Onboarding previews take priority over the editor and the saved theme.
    #[must_use]
    pub fn theme_for<'a>(
        &'a self,
        space: Option<SpaceId>,
        onboarding: &'a OnboardingState,
    ) -> Option<&'a WorkspaceTheme> {
        if onboarding.theme_editing && onboarding.theme_space == space {
            return Some(&onboarding.theme);
        }
        self.editor
            .as_ref()
            .filter(|editor| editor.space == space)
            .map(|editor| &editor.value)
            .or_else(|| self.themes.get(&space))
    }

    /// Opens an editor on the effective draft or derives one from the current accent.
    pub fn open(
        &mut self,
        space: Option<SpaceId>,
        workspaces: &WorkspacesState,
        accent: Color,
        onboarding: &OnboardingState,
    ) {
        self.generation = self.generation.wrapping_add(1);
        let current = self.theme_for(space, onboarding);
        let value = current
            .filter(|theme| theme.customized)
            .cloned()
            .unwrap_or_else(|| {
                theme_from_accent(
                    workspaces
                        .spaces()
                        .iter()
                        .find(|workspace| workspace.id == space)
                        .map_or(accent, |workspace| workspace.color),
                    current.map_or(ThemeScheme::System, |theme| theme.scheme),
                )
            });
        self.editor = Some(ThemeEditorState {
            generation: self.generation,
            space,
            value,
            page: 0,
            edited: false,
            original: current.cloned().unwrap_or_default(),
        });
    }

    /// Takes the closing value, restoring the pre-edit appearance on cancellation.
    pub fn finish(&mut self, commit: bool) -> Option<(Option<SpaceId>, WorkspaceTheme)> {
        let editor = self.editor.take()?;
        if !editor.edited {
            return None;
        }
        let value = if commit {
            editor.value
        } else {
            editor.original
        };
        self.themes.insert(editor.space, value.clone());
        Some((editor.space, value))
    }

    /// Closes the editor and removes its window preview.
    pub fn close(&mut self) -> bool {
        self.editor.take().is_some()
    }

    /// Applies an editor action. Paging refreshes only the editor.
    pub fn edit(&mut self, edit: ThemeEdit, material: WindowMaterialKind) -> ThemeChange {
        let Some(editor) = &mut self.editor else {
            return ThemeChange::Unchanged;
        };
        let next = match edit {
            ThemeEdit::PreviousPage => Some(editor.page.saturating_sub(1)),
            ThemeEdit::NextPage => Some(
                editor
                    .page
                    .saturating_add(1)
                    .min(THEME_PRESET_PAGE_COUNT - 1),
            ),
            ThemeEdit::MovePrimary(_)
            | ThemeEdit::AddPoint(_)
            | ThemeEdit::CustomPoint(_)
            | ThemeEdit::RemovePoint(_)
            | ThemeEdit::CycleHarmony
            | ThemeEdit::Mode(_)
            | ThemeEdit::Lightness(_)
            | ThemeEdit::Scheme(_)
            | ThemeEdit::Opacity(_)
            | ThemeEdit::Texture(_)
            | ThemeEdit::Preset(_)
            | ThemeEdit::SelectPoint(_) => None,
        };
        if let Some(page) = next {
            if page == editor.page {
                return ThemeChange::Unchanged;
            }
            editor.page = page;
            return ThemeChange::Editor;
        }
        if !edit_workspace_theme(&mut editor.value, edit, material.is_native()) {
            return ThemeChange::Unchanged;
        }
        editor.edited = true;
        ThemeChange::WindowAndEditor
    }
}

impl OnboardingState {
    /// Applies the theme control only while the onboarding preview is active.
    pub fn edit_theme(&mut self, edit: ThemeEdit, material: WindowMaterialKind) -> bool {
        if !self.theme_editing || !edit_workspace_theme(&mut self.theme, edit, material.is_native())
        {
            return false;
        }
        self.theme_edited = true;
        true
    }
}

/// Validates the active points and all normalized preference ranges.
#[must_use]
pub fn valid_workspace_theme(theme: &WorkspaceTheme) -> bool {
    theme.point_count <= MAX_THEME_POINTS
        && (MIN_OPACITY..=MAX_OPACITY).contains(&theme.opacity)
        && (0.0..=1.0).contains(&theme.texture)
        && (0.0..=100.0).contains(&theme.lightness)
        && theme
            .points
            .split_at(theme.point_count)
            .0
            .iter()
            .all(|point| {
                (0.0..=1.0).contains(&point.position.x) && (0.0..=1.0).contains(&point.position.y)
            })
}

/// Maps a normalized dial coordinate to the source spectrum.
#[must_use]
pub fn theme_point_color(point: Point, mode: ThemeColorMode, lightness: f32) -> Color {
    let side = COLOR_REFERENCE_SIZE;
    let center = 0.5 + COLOR_PADDING / side;
    let radius = 0.5 + COLOR_PADDING / (2.0 * side);
    let dx = point.x + COLOR_OFFSET / side - center;
    let dy = point.y + COLOR_OFFSET / side - center;
    let distance = ((dx.hypot(dy) - COLOR_DISTANCE_BIAS / side) / radius).clamp(0.0, 1.0);
    let hue = dy.atan2(dx) / TAU;
    let saturation = match mode {
        ThemeColorMode::Grayscale => 0.0,
        ThemeColorMode::Lightness => 1.0 - distance,
        ThemeColorMode::Position => 0.9 + distance * 0.1,
    };
    let lightness = if mode == ThemeColorMode::Lightness {
        lightness / 100.0
    } else {
        (distance * 100.0).round() / 100.0
    };
    hsl(hue, saturation, lightness)
}

#[expect(
    clippy::indexing_slicing,
    reason = "Validated point count and the fixed harmony table bound the secondary point offsets"
)]
fn harmonize(theme: &mut WorkspaceTheme) {
    if theme.point_count == 0 {
        return;
    }
    let primary = clamp_theme_point(theme.points[0].position);
    let dx = primary.x - 0.5;
    let dy = primary.y - 0.5;
    let radius = dx.hypot(dy).min(0.5);
    let angle = dy.atan2(dx);
    let offsets = match theme.harmony {
        ThemeHarmony::Complementary => Some([180.0, 0.0]),
        ThemeHarmony::SingleAnalogous => Some([310.0, 0.0]),
        ThemeHarmony::SplitComplementary => Some([150.0, 210.0]),
        ThemeHarmony::Analogous => Some([50.0, 310.0]),
        ThemeHarmony::Triadic => Some([120.0, 240.0]),
        ThemeHarmony::Floating => None,
    };
    theme.points[0].position = primary;
    for (index, point) in theme
        .points
        .split_at_mut(theme.point_count)
        .0
        .iter_mut()
        .enumerate()
    {
        if index > 0
            && let Some(offsets) = offsets
        {
            let at = angle + offsets[index - 1] * TAU / 360.0;
            point.position = Point {
                x: 0.5 + radius * at.cos(),
                y: 0.5 + radius * at.sin(),
            };
        }
        point.color = theme_point_color(point.position, theme.mode, theme.lightness);
    }
}

/// Applies a dial or appearance edit. Native material editing preserves secondary points.
pub fn edit_workspace_theme(
    theme: &mut WorkspaceTheme,
    edit: ThemeEdit,
    primary_only: bool,
) -> bool {
    if theme.point_count > MAX_THEME_POINTS {
        return false;
    }
    if !primary_only {
        return apply_edit(theme, edit);
    }
    let mut draft = theme.clone();
    if matches!(
        edit,
        ThemeEdit::AddPoint(_) | ThemeEdit::CycleHarmony | ThemeEdit::SelectPoint(_)
    ) || (matches!(edit, ThemeEdit::RemovePoint(_)) && theme.point_count > 1)
    {
        return false;
    }
    draft.point_count = draft.point_count.min(1);
    if matches!(edit, ThemeEdit::CustomPoint(_)) {
        draft.point_count = 0;
    }
    draft.harmony = ThemeHarmony::Floating;
    if !apply_edit(&mut draft, edit) {
        return false;
    }
    if theme.point_count > 1 {
        draft.point_count = theme.point_count;
        draft.harmony = theme.harmony;
        let (destination, _) = draft.points.split_at_mut(theme.point_count);
        let (source, _) = theme.points.split_at(theme.point_count);
        destination
            .split_at_mut(1)
            .1
            .copy_from_slice(source.split_at(1).1);
    } else {
        draft.point_count = draft.point_count.min(1);
        draft.harmony = ThemeHarmony::Floating;
    }
    if draft == *theme {
        return false;
    }
    *theme = draft;
    true
}

#[expect(
    clippy::float_cmp,
    reason = "The quantized endpoint wraps only when it reaches exactly one"
)]
fn apply_edit(theme: &mut WorkspaceTheme, edit: ThemeEdit) -> bool {
    let before = theme.clone();
    match edit {
        ThemeEdit::MovePrimary(position) => {
            if theme.point_count == 0 {
                theme.point_count = 1;
                theme.mode = ThemeColorMode::Position;
            }
            theme.points[0].position = clamp_theme_point(position);
        }
        ThemeEdit::SelectPoint(index) if index > 0 && index < theme.point_count => {
            theme.points.swap(0, index);
        }
        ThemeEdit::AddPoint(_) if (1..MAX_THEME_POINTS).contains(&theme.point_count) => {
            theme.point_count += 1;
            theme.harmony = if theme.point_count == 2 {
                ThemeHarmony::Complementary
            } else {
                ThemeHarmony::SplitComplementary
            };
        }
        ThemeEdit::CustomPoint(color) => {
            let Some(target) = theme.points.get_mut(theme.point_count) else {
                return false;
            };
            let [mut point, ..] = theme_from_accent(color, theme.scheme).points;
            point.color = color;
            *target = point;
            theme.point_count += 1;
            theme.harmony = ThemeHarmony::Floating;
        }
        ThemeEdit::RemovePoint(_) if theme.point_count > 0 => {
            theme.point_count -= 1;
            theme.harmony = if theme.point_count < 2 {
                ThemeHarmony::Floating
            } else {
                ThemeHarmony::Complementary
            };
        }
        ThemeEdit::CycleHarmony if theme.point_count >= 2 => {
            theme.harmony = if theme.point_count == 2 {
                match theme.harmony {
                    ThemeHarmony::Complementary => ThemeHarmony::SingleAnalogous,
                    ThemeHarmony::Floating
                    | ThemeHarmony::SingleAnalogous
                    | ThemeHarmony::SplitComplementary
                    | ThemeHarmony::Analogous
                    | ThemeHarmony::Triadic => ThemeHarmony::Complementary,
                }
            } else {
                match theme.harmony {
                    ThemeHarmony::SplitComplementary => ThemeHarmony::Analogous,
                    ThemeHarmony::Analogous => ThemeHarmony::Triadic,
                    ThemeHarmony::Floating
                    | ThemeHarmony::Complementary
                    | ThemeHarmony::SingleAnalogous
                    | ThemeHarmony::Triadic => ThemeHarmony::SplitComplementary,
                }
            };
        }
        ThemeEdit::Scheme(scheme) => theme.scheme = scheme,
        ThemeEdit::Mode(mode) => theme.mode = mode,
        ThemeEdit::Lightness(value) if value.is_finite() => {
            theme.lightness = value.clamp(0.0, 100.0);
        }
        ThemeEdit::Opacity(value) if value.is_finite() => {
            theme.opacity = value.clamp(MIN_OPACITY, MAX_OPACITY);
        }
        ThemeEdit::Texture(value) if value.is_finite() => {
            let steps = TEXTURE_STEPS as f32;
            let texture = (value.clamp(0.0, 1.0) * steps).round() / steps;
            theme.texture = if texture == 1.0 { 0.0 } else { texture };
        }
        ThemeEdit::Preset(index) => {
            let Some(preset) = THEME_PRESETS.get(index) else {
                return false;
            };
            theme.point_count = preset.points;
            theme.harmony = preset.harmony;
            theme.mode = preset.mode;
            theme.lightness = preset.lightness;
            theme.points[0].position = Point {
                x: preset.point.x / COLOR_REFERENCE_SIZE,
                y: preset.point.y / COLOR_REFERENCE_SIZE,
            };
        }
        ThemeEdit::AddPoint(_)
        | ThemeEdit::RemovePoint(_)
        | ThemeEdit::CycleHarmony
        | ThemeEdit::Lightness(_)
        | ThemeEdit::Opacity(_)
        | ThemeEdit::Texture(_)
        | ThemeEdit::PreviousPage
        | ThemeEdit::NextPage
        | ThemeEdit::SelectPoint(_) => return false,
    }
    theme.customized = true;
    if !matches!(
        edit,
        ThemeEdit::Scheme(_)
            | ThemeEdit::Opacity(_)
            | ThemeEdit::Texture(_)
            | ThemeEdit::CustomPoint(_)
    ) {
        harmonize(theme);
    }
    *theme != before
}
