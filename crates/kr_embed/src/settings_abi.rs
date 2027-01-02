//! Browser appearance publication and the settings window's ABI slots.

#![expect(
    unsafe_code,
    reason = "reads size-checked appearance preferences and string descriptors"
)]

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
    num::NonZeroU64,
};

use kr_abi_types::{
    KrAppearancePrefs, KrLocalModel, KrLocalModelWithVoiceVariant, KrLocalModelsSnapshot,
    KrLocalModelsSnapshotV2, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK,
    KrSettingsOperationResult, KrSettingsSnapshot, KrShellUI, KrShortcutCommand, KrStr,
};
use kr_core::state::store::Changes;
use kr_core::{
    core::flags::{Flag as _, Flags},
    model::{
        appearance::{
            AppearancePrefs, BrowserIcon, ColorScheme, IconPack, MenuMaterialKind,
            WindowMaterialKind,
        },
        appearance_controls::{
            AnimationSpeed, AppearanceControls, CornerStyle, MAXIMUM_CHROME_OPACITY,
            MAXIMUM_INTERFACE_FONT, MINIMUM_CHROME_OPACITY, MINIMUM_INTERFACE_FONT, ReduceMotion,
            RowHeight, clamp_appearance_value,
        },
        browser_settings::{BrowserSettingsSnapshot, NewTabStart, SettingsControl, Startup},
        glass::GlassMode,
        local_models::{
            LocalModelFlag, LocalModelKind, LocalModelRow, LocalModelsState, VoiceModelSize,
            VoiceModelVariant,
        },
        settings::ShortcutCommand,
    },
};

use crate::{
    abi_input::{Record, field, owned, records, status, strings, text, variant},
    shell::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_appearance_prefs = Some(set_appearance);
    table.show_settings = Some(show_settings);
    table.set_ui_text = Some(set_ui_text);
    table.set_settings_snapshot = Some(set_settings_snapshot);
    table.settings_operation_result = Some(settings_operation_result);
    table.set_shortcuts = Some(set_shortcuts);
    table.set_local_models = Some(set_local_models);
    table.set_local_models_v2 = Some(set_local_models_v2);
}

unsafe extern "C" fn set_appearance(
    handle: *mut c_void,
    input: *const KrAppearancePrefs,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The browser supplies the readable size prefix for preferences.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some((prefs, has_icon_pack)) = read_appearance(&record) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let font = if let Some(value) = field!(record, KrAppearancePrefs, interface_font) {
            // SAFETY: The host keeps the font string live throughout this callback.
            let Some(value) =
                (unsafe { text(value) }).filter(|value| !value.as_bytes().contains(&0))
            else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            Some(value)
        } else {
            None
        };
        let allow_icon_pack = has_icon_pack && shell.host.can_edit_appearance();
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.set_appearance(prefs, allow_icon_pack, font) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            let owned_font = font.map(str::to_owned);
            shell.mutate_session_changes(move |store| {
                store
                    .set_appearance(prefs, allow_icon_pack, owned_font.as_deref())
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
    })
}

fn read_appearance(record: &Record<'_, KrAppearancePrefs>) -> Option<(AppearancePrefs, bool)> {
    use BrowserIcon as Icon;

    // All defined appearance flags except the excluded panel's bits 9 and 10.
    const APPEARANCE_FLAGS: u32 = ((1 << 19) - 1) & !((1 << 9) | (1 << 10));
    let icon_pack = field!(record, KrAppearancePrefs, icon_pack);
    let prefs = AppearancePrefs {
        scheme: variant(
            field!(record, KrAppearancePrefs, color_scheme)?,
            &[ColorScheme::System, ColorScheme::Light, ColorScheme::Dark],
        )?,
        menu_material: variant(
            field!(record, KrAppearancePrefs, menu_material)?,
            &[
                MenuMaterialKind::Default,
                MenuMaterialKind::Solid,
                MenuMaterialKind::Mica,
                MenuMaterialKind::Acrylic,
                MenuMaterialKind::AcrylicThin,
            ],
        )?,
        flags: Flags::from_bits(field!(record, KrAppearancePrefs, flags)? & APPEARANCE_FLAGS),
        icon_pack: variant(
            u32::try_from(icon_pack.unwrap_or_default()).ok()?,
            &[
                IconPack::Fluent,
                IconPack::Lucide,
                IconPack::Phosphor,
                IconPack::Tabler,
                IconPack::Radix,
            ],
        )?,
        glass_mode: variant(
            u32::try_from(field!(record, KrAppearancePrefs, glass_mode).unwrap_or_default())
                .ok()?,
            &[GlassMode::Off, GlassMode::Performance, GlassMode::Quality],
        )?,
        window_material: field!(record, KrAppearancePrefs, window_material)
            .and_then(|raw| {
                variant(
                    raw,
                    &[
                        WindowMaterialKind::Solid,
                        WindowMaterialKind::Mica,
                        WindowMaterialKind::MicaAlt,
                        WindowMaterialKind::Acrylic,
                    ],
                )
            })
            .unwrap_or_default(),
        browser_icon: field!(record, KrAppearancePrefs, browser_icon)
            .and_then(|raw| {
                variant(
                    raw,
                    &[
                        Icon::Default,
                        Icon::ClassicBlue,
                        Icon::BlackGold,
                        Icon::IridescentPearl,
                        Icon::NeonPurple,
                        Icon::EmeraldTeal,
                        Icon::RubyRed,
                        Icon::SunsetOrange,
                        Icon::RosePink,
                        Icon::IcyChrome,
                        Icon::CosmicGalaxy,
                    ],
                )
            })
            .unwrap_or_default(),
        customization: read_controls(record),
    };
    Some((prefs, icon_pack.is_some()))
}

fn read_controls(record: &Record<'_, KrAppearancePrefs>) -> AppearanceControls {
    let opacity = field!(record, KrAppearancePrefs, chrome_opacity);
    AppearanceControls {
        corners: field!(record, KrAppearancePrefs, corner_style)
            .and_then(|raw| {
                variant(
                    raw,
                    &[
                        CornerStyle::Rounded,
                        CornerStyle::Square,
                        CornerStyle::Subtle,
                        CornerStyle::Round,
                    ],
                )
            })
            .unwrap_or_default(),
        rows: field!(record, KrAppearancePrefs, row_height)
            .and_then(|raw| {
                variant(
                    raw,
                    &[RowHeight::Regular, RowHeight::Compact, RowHeight::Spacious],
                )
            })
            .unwrap_or_default(),
        reduce_motion: field!(record, KrAppearancePrefs, reduce_motion)
            .and_then(|raw| {
                variant(
                    raw,
                    &[
                        ReduceMotion::System,
                        ReduceMotion::Always,
                        ReduceMotion::Never,
                    ],
                )
            })
            .unwrap_or_default(),
        animation_speed: field!(record, KrAppearancePrefs, animation_speed)
            .and_then(|raw| {
                variant(
                    raw,
                    &[
                        AnimationSpeed::Standard,
                        AnimationSpeed::Slow,
                        AnimationSpeed::Quick,
                    ],
                )
            })
            .unwrap_or_default(),
        font_size: clamp_appearance_value(
            field!(record, KrAppearancePrefs, interface_font_size).unwrap_or_default(),
            MINIMUM_INTERFACE_FONT,
            MAXIMUM_INTERFACE_FONT,
        ),
        opacity: clamp_appearance_value(
            opacity.unwrap_or_default(),
            MINIMUM_CHROME_OPACITY,
            MAXIMUM_CHROME_OPACITY,
        ),
        available: opacity.is_some(),
    }
}

enum SectionRequest {
    Retain,
    Section(kr_core::model::settings::SettingsSection),
}

fn section_from_abi(raw: u32) -> Option<SectionRequest> {
    use kr_core::model::settings::SettingsSection;
    match raw {
        0 => Some(SectionRequest::Section(SettingsSection::General)),
        1 => Some(SectionRequest::Section(SettingsSection::Appearance)),
        2 => Some(SectionRequest::Section(SettingsSection::Privacy)),
        3 => Some(SectionRequest::Section(SettingsSection::Search)),
        4 => Some(SectionRequest::Section(SettingsSection::Downloads)),
        5 => Some(SectionRequest::Section(SettingsSection::Languages)),
        6 => Some(SectionRequest::Section(SettingsSection::Accessibility)),
        7 => Some(SectionRequest::Section(SettingsSection::About)),
        8 => Some(SectionRequest::Section(SettingsSection::Workspaces)),
        9 => Some(SectionRequest::Retain),
        10 => Some(SectionRequest::Section(SettingsSection::KeyboardShortcuts)),
        11 => Some(SectionRequest::Section(SettingsSection::Links)),
        12 => Some(SectionRequest::Section(SettingsSection::BrowserIcon)),
        13 => Some(SectionRequest::Section(SettingsSection::Containers)),
        14 => Some(SectionRequest::Section(SettingsSection::Sync)),
        15 => Some(SectionRequest::Section(SettingsSection::Assistant)),
        _ => None,
    }
}

extern "C" fn show_settings(handle: *mut c_void, section: u32) -> KrResult {
    let Some(request) = section_from_abi(section) else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    let requested = match request {
        SectionRequest::Retain => None,
        SectionRequest::Section(sec) => Some(sec),
    };
    with_result(handle, |shell| {
        shell.defer_session(move |session, cx| {
            if let Err(err) = session.open_settings(requested, cx) {
                log::warn!("settings: show_settings rejected: {err:?}");
            }
        });
        KrResult_KR_OK
    })
}

/// Reads a `u32`-size-prefixed field from `base` when `offset + size_of::<F>() <= reported_len`.
unsafe fn read_u32_field<F: Copy>(
    base: *const u8,
    reported_len: usize,
    offset: usize,
) -> Option<F> {
    if offset.checked_add(size_of::<F>())? > reported_len {
        return None;
    }
    // SAFETY: Bounds were verified against the caller-reported `struct_size` prefix.
    Some(unsafe { base.wrapping_add(offset).cast::<F>().read_unaligned() })
}

unsafe extern "C" fn set_settings_snapshot(
    handle: *mut c_void,
    input: *const KrSettingsSnapshot,
) -> KrResult {
    with_result(handle, |shell| {
        if input.is_null() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        let base = input.cast::<u8>();
        // SAFETY: The host supplies at least the `u32` size prefix for this call.
        let reported_len = unsafe { base.cast::<u32>().read_unaligned() } as usize;
        if reported_len < size_of::<u32>() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        let header = (
            // SAFETY: `read_u32_field` checks `offset + size_of::<u64>() <= reported_len`.
            unsafe {
                read_u32_field::<u64>(base, reported_len, offset_of!(KrSettingsSnapshot, revision))
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<u64>() <= reported_len`.
            unsafe {
                read_u32_field::<u64>(base, reported_len, offset_of!(KrSettingsSnapshot, controls))
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<u64>() <= reported_len`.
            unsafe {
                read_u32_field::<u64>(base, reported_len, offset_of!(KrSettingsSnapshot, managed))
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<u64>() <= reported_len`.
            unsafe {
                read_u32_field::<u64>(base, reported_len, offset_of!(KrSettingsSnapshot, actions))
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<u32>() <= reported_len`.
            unsafe {
                read_u32_field::<u32>(base, reported_len, offset_of!(KrSettingsSnapshot, startup))
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<bool>() <= reported_len`.
            unsafe {
                read_u32_field::<bool>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, ask_download_location),
                )
            },
        );
        let (
            Some(revision),
            Some(controls),
            Some(managed),
            Some(actions),
            Some(raw_startup),
            Some(ask_download_location),
        ) = header
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(startup) = variant(
            raw_startup,
            &[Startup::NewTab, Startup::Continue, Startup::SpecificPages],
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let read_str = |offset: usize| -> Option<String> {
            // SAFETY: Bounds checked against `reported_len`; descriptor bytes live during this call.
            let raw = unsafe { read_u32_field::<KrStr>(base, reported_len, offset) }?;
            // SAFETY: Host owns string memory throughout this callback.
            unsafe { owned(raw) }
        };
        // These sit in what an older host sends as padding, so only a host
        // that offers the control has written them.
        let later_switch = |control: SettingsControl, offset: usize| -> bool {
            controls & u64::from(control.bits()) != 0
                // SAFETY: Bounds checked against `reported_len`.
                && unsafe { read_u32_field::<u8>(base, reported_len, offset) }
                    .is_some_and(|value| value != 0)
        };
        let snapshot = BrowserSettingsSnapshot {
            revision,
            // `Flags<T>` stores 32-bit masks; all defined control/action flags fit in `u32`.
            controls: Flags::from_bits(u32::try_from(controls & u64::from(u32::MAX)).unwrap_or(0)),
            managed: Flags::from_bits(u32::try_from(managed & u64::from(u32::MAX)).unwrap_or(0)),
            actions: Flags::from_bits(u32::try_from(actions & u64::from(u32::MAX)).unwrap_or(0)),
            startup,
            ask_download_location,
            profile_name: read_str(offset_of!(KrSettingsSnapshot, profile_name))
                .unwrap_or_default(),
            download_location: read_str(offset_of!(KrSettingsSnapshot, download_location))
                .unwrap_or_default(),
            product: read_str(offset_of!(KrSettingsSnapshot, product)).unwrap_or_default(),
            version: read_str(offset_of!(KrSettingsSnapshot, version)).unwrap_or_default(),
            build: read_str(offset_of!(KrSettingsSnapshot, build)).unwrap_or_default(),
            base_product: read_str(offset_of!(KrSettingsSnapshot, base_product))
                .unwrap_or_default(),
            base_version: read_str(offset_of!(KrSettingsSnapshot, base_version))
                .unwrap_or_default(),
            engine_product: read_str(offset_of!(KrSettingsSnapshot, engine_product))
                .unwrap_or_default(),
            engine_version: read_str(offset_of!(KrSettingsSnapshot, engine_version))
                .unwrap_or_default(),
            platform: read_str(offset_of!(KrSettingsSnapshot, platform)).unwrap_or_default(),
            // SAFETY: Optional tail fields guarded by `reported_len`.
            show_release_notes: unsafe {
                read_u32_field::<bool>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, show_release_notes),
                )
            }
            .unwrap_or(true),
            // SAFETY: Optional tail field guarded by `reported_len`.
            archive_inactive_tabs: unsafe {
                read_u32_field::<u32>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, archive_inactive_tabs),
                )
            }
            .unwrap_or(0)
            .min(4),
            // SAFETY: Optional tail field guarded by `reported_len`.
            inbox_previews: unsafe {
                read_u32_field::<bool>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, inbox_previews),
                )
            }
            .unwrap_or(false),
            // SAFETY: Optional tail field guarded by `reported_len`.
            legacy_interface: unsafe {
                read_u32_field::<bool>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, legacy_interface),
                )
            }
            .unwrap_or(false),
            krypton_services: later_switch(
                SettingsControl::KryptonServices,
                offset_of!(KrSettingsSnapshot, krypton_services),
            ),
            bangs: later_switch(
                SettingsControl::Bangs,
                offset_of!(KrSettingsSnapshot, bangs),
            ),
            // SAFETY: Optional tail field guarded by `reported_len`.
            new_tab_start: unsafe {
                read_u32_field::<u32>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsSnapshot, new_tab_start),
                )
            }
            .and_then(NewTabStart::from_raw)
            .unwrap_or_default(),
        };
        {
            if let Some(result) = shell.try_mutate_session(|store, _| {
                match store.set_browser_settings(snapshot.clone()) {
                    Ok(changes) => (changes, Ok(())),
                    Err(error) => (Changes::EMPTY, Err(error)),
                }
            }) {
                return status(result);
            }
            shell.mutate_session_changes(move |store| {
                store
                    .set_browser_settings(snapshot)
                    .unwrap_or(Changes::EMPTY)
            });
            KrResult_KR_OK
        }
    })
}

unsafe extern "C" fn settings_operation_result(
    handle: *mut c_void,
    input: *const KrSettingsOperationResult,
) -> KrResult {
    with_result(handle, |shell| {
        if input.is_null() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        let base = input.cast::<u8>();
        // SAFETY: The host supplies at least the `u32` size prefix for this call.
        let reported_len = unsafe { base.cast::<u32>().read_unaligned() } as usize;
        let op = (
            // SAFETY: `read_u32_field` checks `offset + size_of::<u64>() <= reported_len`.
            unsafe {
                read_u32_field::<u64>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsOperationResult, request_id),
                )
            },
            // SAFETY: `read_u32_field` checks `offset + size_of::<KrResult>() <= reported_len`.
            unsafe {
                read_u32_field::<KrResult>(
                    base,
                    reported_len,
                    offset_of!(KrSettingsOperationResult, result),
                )
            },
        );
        let (Some(raw_request), Some(raw_result)) = op else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let Some(request) = NonZeroU64::new(raw_request) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let success = raw_result == KrResult_KR_OK;
        {
            if let Some(()) = shell.try_mutate_session(|store, _| {
                let mut completion = store.complete_settings_operation(request, success);
                if completion.dismiss_settings {
                    let (close_changes, _) = store.close_settings();
                    completion.changes |= close_changes;
                }
                (completion.changes, ())
            }) {
                return KrResult_KR_OK;
            }
            shell.mutate_session_changes(move |store| {
                let mut completion = store.complete_settings_operation(request, success);
                if completion.dismiss_settings {
                    let (close_changes, _) = store.close_settings();
                    completion.changes |= close_changes;
                }
                completion.changes
            });
            KrResult_KR_OK
        }
    })
}

unsafe extern "C" fn set_shortcuts(
    handle: *mut c_void,
    items: *const KrShortcutCommand,
    count: usize,
    stride: usize,
) -> KrResult {
    with_result(handle, |shell| {
        let minimum = size_of::<KrShortcutCommand>();
        // SAFETY: The host keeps the command array readable for this call.
        let Some(iter) = (unsafe { records(items, count, stride, minimum) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let mut commands = Vec::with_capacity(count);
        for item in iter {
            let Some(record) = item else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            let (
                Some(id),
                Some(group),
                Some(label),
                Some(defaults_ptr),
                Some(default_count),
                Some(binding),
            ) = (
                field!(record, KrShortcutCommand, id),
                field!(record, KrShortcutCommand, group),
                field!(record, KrShortcutCommand, label),
                field!(record, KrShortcutCommand, default_bindings),
                field!(record, KrShortcutCommand, default_binding_count),
                field!(record, KrShortcutCommand, current_binding),
            )
            else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            // SAFETY: String descriptors remain live for the duration of the call.
            let (Some(group), Some(label), Some(binding)) =
                (unsafe { owned(group) }, unsafe { owned(label) }, unsafe {
                    owned(binding)
                })
            else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            // SAFETY: Default binding array remains live for this call.
            let Some(defaults) = (unsafe { strings(defaults_ptr, default_count) }) else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            commands.push(ShortcutCommand {
                id,
                group,
                label,
                defaults,
                binding,
            });
        }
        {
            if let Some(()) =
                shell.try_mutate_session(|store, _| (store.set_shortcuts(commands.clone()), ()))
            {
                return KrResult_KR_OK;
            }
            shell.mutate_session_changes(move |store| store.set_shortcuts(commands));
            KrResult_KR_OK
        }
    })
}

extern "C" fn set_ui_text(handle: *mut c_void, key: KrStr, value: KrStr) -> KrResult {
    with_result(handle, |_| {
        // SAFETY: Both descriptors refer to live host memory for this call.
        let key = unsafe { text(key) };
        // SAFETY: The host owns the proposed replacement during this callback.
        let value = unsafe { text(value) };
        if key.is_none_or(str::is_empty) || value.is_none() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        // The current host checks the slot at load and leaves text resolution to Fluent.
        KrResult_KR_OK
    })
}

fn decode_local_model(raw: &KrLocalModel) -> Option<LocalModelRow> {
    let kind = match raw.kind {
        0 => LocalModelKind::Translation,
        1 => LocalModelKind::Voice,
        _ => return None,
    };
    // SAFETY: The host keeps the model string descriptors live for this call.
    let name = unsafe { owned(raw.name) }?;
    // SAFETY: The host keeps the error string descriptor live for this call.
    let error = unsafe { owned(raw.error) }?;
    let mut flags = Flags::default();
    for flag in [
        LocalModelFlag::Installed,
        LocalModelFlag::Active,
        LocalModelFlag::CanDownload,
        LocalModelFlag::CanRemove,
        LocalModelFlag::CanSelect,
        LocalModelFlag::ShowFirstUse,
        LocalModelFlag::Suggested,
    ] {
        if raw.flags & (flag as u32) != 0 {
            flags.set(flag, true);
        }
    }
    Some(LocalModelRow {
        id: raw.id,
        kind,
        flags,
        progress: raw.progress,
        download_bytes: raw.download_bytes,
        name,
        language: String::new(),
        error,
        voice: None,
    })
}

fn apply_local_models(shell: &crate::shell::Shell, state: LocalModelsState) -> KrResult {
    {
        if let Some(()) =
            shell.try_mutate_session(|store, _| (store.set_local_models(state.clone()), ()))
        {
            return KrResult_KR_OK;
        }
        shell.mutate_session_changes(move |store| store.set_local_models(state));
        KrResult_KR_OK
    }
}

unsafe extern "C" fn set_local_models(
    handle: *mut c_void,
    input: *const KrLocalModelsSnapshot,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies the readable snapshot prefix for this call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(rows_ptr), Some(count), Some(row_size), Some(checking)) = (
            field!(record, KrLocalModelsSnapshot, rows),
            field!(record, KrLocalModelsSnapshot, count),
            field!(record, KrLocalModelsSnapshot, row_size),
            field!(record, KrLocalModelsSnapshot, checking),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if count > 128 || (count > 0 && rows_ptr.is_null()) || row_size != size_of::<KrLocalModel>()
        {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        let mut rows = Vec::with_capacity(count);
        for index in 0..count {
            // SAFETY: Caller guarantees `count` rows of `KrLocalModel` (`row_size == size_of::<KrLocalModel>()`).
            let ptr = unsafe { rows_ptr.add(index) };
            // SAFETY: `ptr` points within the validated `count`-element snapshot array.
            let raw = unsafe { ptr.read_unaligned() };
            let Some(row) = decode_local_model(&raw) else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            rows.push(row);
        }
        apply_local_models(shell, LocalModelsState { rows, checking })
    })
}

unsafe extern "C" fn set_local_models_v2(
    handle: *mut c_void,
    input: *const KrLocalModelsSnapshotV2,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies the readable snapshot prefix for this call.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(rows_ptr), Some(count), Some(row_size), Some(checking)) = (
            field!(record, KrLocalModelsSnapshotV2, rows),
            field!(record, KrLocalModelsSnapshotV2, count),
            field!(record, KrLocalModelsSnapshotV2, row_size),
            field!(record, KrLocalModelsSnapshotV2, checking),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if count > 128
            || (count > 0 && rows_ptr.is_null())
            || row_size != size_of::<KrLocalModelWithVoiceVariant>()
        {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        let mut rows = Vec::with_capacity(count);
        for index in 0..count {
            // SAFETY: Caller guarantees `count` rows of `KrLocalModelWithVoiceVariant`
            // (`row_size == size_of::<KrLocalModelWithVoiceVariant>()`).
            let ptr = unsafe { rows_ptr.add(index) };
            // SAFETY: `ptr` points within the validated `count`-element snapshot array.
            let raw = unsafe { ptr.read_unaligned() };
            let Some(mut row) = decode_local_model(&raw.model) else {
                return KrResult_KR_ERR_INVALID_ARGUMENT;
            };
            // SAFETY: The text descriptor remains live for this call.
            let language = unsafe { owned(raw.language_name) };
            row.language = language
                .filter(|language| language.len() <= 256)
                .unwrap_or_default();
            if row.kind == LocalModelKind::Voice {
                let size = match raw.voice_size {
                    1 => VoiceModelSize::Tiny,
                    2 => VoiceModelSize::Small,
                    3 => VoiceModelSize::Medium,
                    _ => return KrResult_KR_ERR_INVALID_ARGUMENT,
                };
                // SAFETY: Voice metadata descriptors remain live for this call.
                let (Some(language_tag), Some(language_name), Some(family)) = (
                    unsafe { owned(raw.language_tag) },
                    unsafe { owned(raw.language_name) },
                    unsafe { owned(raw.model_family) },
                ) else {
                    return KrResult_KR_ERR_INVALID_ARGUMENT;
                };
                if language_tag.is_empty()
                    || language_tag.len() > 32
                    || language_name.is_empty()
                    || language_name.len() > 256
                    || family.is_empty()
                    || family.len() > 128
                {
                    return KrResult_KR_ERR_INVALID_ARGUMENT;
                }
                row.voice = Some(VoiceModelVariant {
                    language_tag,
                    language_name,
                    family,
                    size,
                });
            }
            rows.push(row);
        }
        apply_local_models(shell, LocalModelsState { rows, checking })
    })
}
