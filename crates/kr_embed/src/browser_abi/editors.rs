//! Optional host callbacks for workspace appearance and page styling.

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBoost, KrBrowser, KrResult, KrResult_KR_OK, KrThemePoint, KrWorkspaceTheme,
    KrWorkspaceThemeFlags_KR_THEME_CUSTOMIZED,
};
use kr_core::{
    core::ids::{SpaceId, TabId},
    model::{
        boost::{BoostDraft, BoostEdit, boost_css},
        workspace_theme::WorkspaceTheme,
    },
};

use super::{BrowserCallbacks, borrow_str};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};
mod workspace;

type SetTheme = unsafe extern "C" fn(*mut c_void, *const KrWorkspaceTheme, bool);
type EditBoost = unsafe extern "C" fn(*mut c_void, u32, *const KrBoost) -> KrResult;

pub(crate) struct EditorCallbacks {
    theme: Option<SetTheme>,
    boost: Option<EditBoost>,
    workspace: workspace::WorkspaceCalls,
}

impl EditorCallbacks {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            theme: field!(record, KrBrowser, set_workspace_theme).flatten(),
            boost: field!(record, KrBrowser, edit_boost).flatten(),
            workspace: workspace::WorkspaceCalls::read(record),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_edit_workspace_theme(&self) -> bool {
        self.editors.theme.is_some()
    }

    pub(crate) const fn can_edit_boost(&self) -> bool {
        self.editors.boost.is_some()
    }

    pub(crate) fn edit_workspace_theme(
        &self,
        space: Option<SpaceId>,
        theme: &WorkspaceTheme,
        commit: bool,
        cx: &mut App,
    ) {
        let Some(callback) = self.editors.theme else {
            return;
        };
        let Ok(point_count) = u32::try_from(theme.point_count) else {
            return;
        };
        let value = KrWorkspaceTheme {
            struct_size: size_of::<KrWorkspaceTheme>(),
            space: space.map_or(0, SpaceId::get),
            flags: if theme.customized {
                u32::from_ne_bytes(KrWorkspaceThemeFlags_KR_THEME_CUSTOMIZED.to_ne_bytes())
            } else {
                0
            },
            scheme: theme.scheme as u32,
            harmony: theme.harmony as u32,
            mode: theme.mode as u32,
            point_count,
            opacity: theme.opacity,
            texture: theme.texture,
            lightness: theme.lightness,
            points: theme.points.map(|point| KrThemePoint {
                x: point.position.x,
                y: point.position.y,
                color: point.color.0,
            }),
        };
        host_call(cx, || {
            // SAFETY: the slot was read by size and the host copies the record during this call.
            unsafe { callback(self.context, &raw const value, commit) };
        });
    }

    pub(crate) fn edit_boost(&self, kind: BoostEdit, draft: &BoostDraft, cx: &mut App) -> bool {
        let Some(callback) = self.editors.boost else {
            return false;
        };
        let compiled = boost_css(draft);
        let Ok(font) = u32::try_from(draft.font.index()) else {
            return false;
        };
        let value = KrBoost {
            struct_size: size_of::<KrBoost>(),
            id: draft.id,
            revision: draft.revision,
            tab: draft.tab.map_or(0, TabId::get),
            serial: draft.serial,
            name: borrow_str(&draft.name),
            pattern: borrow_str(&draft.pattern),
            css: borrow_str(&draft.css),
            compiled_css: borrow_str(&compiled),
            zapped: borrow_str(&draft.zapped),
            focused: borrow_str(&draft.focused),
            background: draft.background.0,
            foreground: draft.foreground.0,
            accent: draft.accent.0,
            font,
            size: draft.size,
            letter_case: draft.letter_case as u32,
            appearance: draft.appearance as u32,
            match_: draft.match_kind as u32,
            enabled: draft.enabled,
            contrast: draft.contrast,
            brightness: draft.brightness,
            saturation: draft.saturation,
            palette_hue: draft.palette_hue,
            palette_distance: draft.palette_distance,
            secondary_rotation: draft.secondary_rotation,
            invert_colors: draft.invert_colors,
            color_enabled: draft.color_enabled,
            auto_theme: draft.auto_theme,
            palette_set: draft.palette_set,
        };
        host_call(cx, || {
            // SAFETY: all strings and the size-checked record remain live until the slot returns.
            unsafe { callback(self.context, kind as u32, &raw const value) }
        }) == KrResult_KR_OK
    }
}
