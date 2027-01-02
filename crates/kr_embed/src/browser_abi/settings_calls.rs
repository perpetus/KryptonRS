//! Outbound `KrBrowser` Settings callbacks (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for Settings edits and visibility"
)]

use std::{ffi::c_void, mem::size_of, num::NonZeroU64};

use gpui::App;
use kr_abi_types::{
    KrAppearancePrefs, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrSearchEngineId,
    KrSettingsEdit,
};
use kr_core::model::{
    appearance::AppearancePrefs,
    browser_settings::{BrowserSetting, SettingsAction},
    settings::SettingsSection,
};

use crate::reentrancy::host_call;

use super::borrow_str;

pub(super) type SetAppearancePrefsFn = unsafe extern "C" fn(*mut c_void, *const KrAppearancePrefs);
pub(super) type SettingsVisibilityFn = unsafe extern "C" fn(*mut c_void, u32, bool);
pub(super) type EditSettingFn =
    unsafe extern "C" fn(*mut c_void, *const KrSettingsEdit) -> KrResult;
pub(super) type InvokeSettingsActionFn = unsafe extern "C" fn(*mut c_void, u64, u32) -> KrResult;
pub(super) type RequestDefaultBrowserFn = unsafe extern "C" fn(*mut c_void) -> KrResult;
pub(super) type SetDefaultSearchEngineFn =
    unsafe extern "C" fn(*mut c_void, KrSearchEngineId) -> KrResult;

/// Optional Settings outbound callbacks captured from `KrBrowser`.
#[derive(Clone, Copy, Default)]
pub(super) struct SettingsCallbacks {
    pub(super) set_appearance_prefs: Option<SetAppearancePrefsFn>,
    pub(super) settings_visibility_changed: Option<SettingsVisibilityFn>,
    pub(super) edit_setting: Option<EditSettingFn>,
    pub(super) invoke_settings_action: Option<InvokeSettingsActionFn>,
    pub(super) request_default_browser: Option<RequestDefaultBrowserFn>,
    pub(super) set_default_search_engine: Option<SetDefaultSearchEngineFn>,
}

impl SettingsCallbacks {
    pub(super) fn set_appearance(
        self,
        context: *mut c_void,
        prefs: AppearancePrefs,
        interface_font: Option<&str>,
        cx: &mut App,
    ) {
        let Some(callback) = self.set_appearance_prefs else {
            return;
        };
        let raw = KrAppearancePrefs {
            struct_size: size_of::<KrAppearancePrefs>(),
            color_scheme: prefs.scheme as u32,
            menu_material: prefs.menu_material as u32,
            flags: prefs.flags.bits(),
            icon_pack: prefs.icon_pack as u64,
            glass_mode: prefs.glass_mode as u64,
            window_material: prefs.window_material as u32,
            browser_icon_reserved: 0,
            browser_icon: prefs.browser_icon as u32,
            interface_font: borrow_str(interface_font.unwrap_or_default()),
            corner_style: prefs.customization.corners as u32,
            row_height: prefs.customization.rows as u32,
            reduce_motion: prefs.customization.reduce_motion as u32,
            animation_speed: prefs.customization.animation_speed as u32,
            interface_font_size: prefs.customization.font_size,
            chrome_opacity: prefs.customization.opacity,
        };
        host_call(cx, || {
            // SAFETY: Host context and stack `raw` remain live for the synchronous call.
            unsafe { callback(context, &raw const raw) };
        });
    }

    pub(super) fn visibility_changed(
        self,
        context: *mut c_void,
        section: SettingsSection,
        visible: bool,
        cx: &mut App,
    ) {
        let Some(callback) = self.settings_visibility_changed else {
            return;
        };
        let Some(raw_section) = section_to_abi(section) else {
            return;
        };
        host_call(cx, || {
            // SAFETY: Host context is live on this UI thread.
            unsafe { callback(context, raw_section, visible) };
        });
    }

    pub(super) fn edit_setting(
        self,
        context: *mut c_void,
        request: NonZeroU64,
        setting: BrowserSetting,
        value: u32,
        cx: &mut App,
    ) -> KrResult {
        let Some(callback) = self.edit_setting else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        let Ok(struct_size) = u32::try_from(size_of::<KrSettingsEdit>()) else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        let raw = KrSettingsEdit {
            struct_size,
            request_id: request.get(),
            setting: setting as u32,
            value,
        };
        host_call(cx, || {
            // SAFETY: Host context and stack `raw` remain live for this call.
            unsafe { callback(context, &raw const raw) }
        })
    }

    pub(super) fn invoke_action(
        self,
        context: *mut c_void,
        request: NonZeroU64,
        action: SettingsAction,
        cx: &mut App,
    ) -> KrResult {
        let Some(callback) = self.invoke_settings_action else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        host_call(cx, || {
            // SAFETY: Host context is live on this UI thread.
            unsafe { callback(context, request.get(), action as u32) }
        })
    }

    pub(super) fn request_default_browser(self, context: *mut c_void, cx: &mut App) -> KrResult {
        let Some(callback) = self.request_default_browser else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        host_call(cx, || {
            // SAFETY: Host context is live on this UI thread.
            unsafe { callback(context) }
        })
    }

    pub(super) fn set_default_search_engine(
        self,
        context: *mut c_void,
        engine: u64,
        cx: &mut App,
    ) -> KrResult {
        let Some(callback) = self.set_default_search_engine else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        let _ = KrResult_KR_OK;
        host_call(cx, || {
            // SAFETY: Host context is live on this UI thread.
            unsafe { callback(context, engine) }
        })
    }
}

const fn section_to_abi(section: SettingsSection) -> Option<u32> {
    Some(match section {
        SettingsSection::General => 0,
        SettingsSection::Appearance => 1,
        SettingsSection::Privacy => 2,
        SettingsSection::Search => 3,
        SettingsSection::Downloads => 4,
        SettingsSection::Languages => 5,
        SettingsSection::Accessibility => 6,
        SettingsSection::About => 7,
        SettingsSection::Workspaces => 8,
        SettingsSection::KeyboardShortcuts => 10,
        SettingsSection::Links => 11,
        SettingsSection::BrowserIcon => 12,
        SettingsSection::Containers => 13,
        SettingsSection::Sync => 14,
        SettingsSection::Assistant => 15,
        SettingsSection::Plugins => return None,
    })
}
