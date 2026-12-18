//! Nested presentation data attached to browser menu rows.

#![expect(
    unsafe_code,
    reason = "copies nested C menu metadata during the host call"
)]

use std::mem::{offset_of, size_of};

use kr_abi_types::{KrKeyboardAccelerator, KrMenuColor, KrMenuFont, KrMenuItemMetadata, KrStr};
use kr_core::{
    core::{color::Color, flags::Flags, ids::ImageId},
    model::{
        menu_metadata::{MenuColor, MenuFont, MenuItemMetadata, MenuKeyboardAccelerator},
        mnemonic::parse_mnemonic,
    },
};

use crate::abi_input::{Record, field, records, strings, text};

/// The caller supplies the nested records and all buffers for this call.
pub(super) unsafe fn read(data: *const KrMenuItemMetadata) -> Option<MenuItemMetadata> {
    // SAFETY: The caller owns the nested metadata prefix.
    let record = unsafe { Record::new(data) }?;
    let cap_height = field!(record, KrMenuItemMetadata, font_cap_height)?;
    let font_ptr = field!(record, KrMenuItemMetadata, fonts)?;
    let color_ptr = field!(record, KrMenuItemMetadata, colors)?;
    // SAFETY: The browser owns the font rows and all their nested strings.
    let fonts = unsafe {
        fonts(
            font_ptr,
            field!(record, KrMenuItemMetadata, font_count)?,
            field!(record, KrMenuItemMetadata, font_size)?,
        )
    }?;
    // SAFETY: The browser owns the color array and supplies its stride and count.
    let colors = unsafe {
        colors(
            color_ptr,
            field!(record, KrMenuItemMetadata, color_count)?,
            field!(record, KrMenuItemMetadata, color_size)?,
        )
    }?;
    let key_ptr = field!(record, KrMenuItemMetadata, keyboard_accelerator)?;
    let keyboard_accelerator = if key_ptr.is_null() {
        None
    } else {
        // SAFETY: The browser owns the optional accelerator until return.
        Some(unsafe { accelerator(key_ptr) }?)
    };
    let button_type = field!(record, KrMenuItemMetadata, source_button_type)?;
    // SAFETY: The browser supplies the corresponding text buffer for this call.
    let secondary_label = unsafe { copy(field!(record, KrMenuItemMetadata, secondary_label)?) }?;
    // SAFETY: The browser supplies the corresponding text buffer for this call.
    let minor_text = unsafe { copy(field!(record, KrMenuItemMetadata, minor_text)?) }?;
    // SAFETY: The browser supplies the corresponding text buffer for this call.
    let accessible_name = unsafe { copy(field!(record, KrMenuItemMetadata, accessible_name)?) }?;
    // SAFETY: The browser supplies the corresponding text buffer for this call.
    let element_identifier =
        unsafe { copy(field!(record, KrMenuItemMetadata, element_identifier)?) }?;
    // SAFETY: The browser supplies the corresponding text buffer for this call.
    let button_caption = unsafe { text(field!(record, KrMenuItemMetadata, button_row_label)?) }?;
    Some(MenuItemMetadata {
        source_type: field!(record, KrMenuItemMetadata, source_type)?,
        source_command_id: field!(record, KrMenuItemMetadata, source_command_id)?,
        source_index: field!(record, KrMenuItemMetadata, source_index)?,
        source_button_type: (button_type >= 0).then_some(button_type),
        source_button_index: field!(record, KrMenuItemMetadata, source_button_index)?,
        flags: Flags::from_bits(field!(record, KrMenuItemMetadata, flags)?),
        radio_group: field!(record, KrMenuItemMetadata, radio_group)?,
        separator_type: field!(record, KrMenuItemMetadata, separator_type)?,
        badge_type: field!(record, KrMenuItemMetadata, badge_type)?,
        secondary_label,
        minor_text,
        accessible_name,
        element_identifier,
        button_row_label: parse_mnemonic(button_caption).text.into_owned(),
        minor_icon: ImageId::from_raw(field!(record, KrMenuItemMetadata, minor_icon)?),
        keyboard_accelerator,
        fonts,
        colors,
        font_style: field!(record, KrMenuItemMetadata, font_style)?,
        font_size_pixels: field!(record, KrMenuItemMetadata, font_size_pixels)?,
        font_weight: field!(record, KrMenuItemMetadata, font_weight)?,
        font_height: field!(record, KrMenuItemMetadata, font_height)?,
        font_baseline: field!(record, KrMenuItemMetadata, font_baseline)?,
        font_cap_height: cap_height,
    })
}

unsafe fn copy(value: KrStr) -> Option<String> {
    // SAFETY: The caller owns the descriptor's buffer until this copy completes.
    unsafe { text(value) }.map(str::to_owned)
}

unsafe fn accelerator(data: *const KrKeyboardAccelerator) -> Option<MenuKeyboardAccelerator> {
    // SAFETY: The caller provides the accelerator's size prefix.
    let record = unsafe { Record::new(data) }?;
    Some(MenuKeyboardAccelerator {
        interrupted_by_mouse_event: field!(
            record,
            KrKeyboardAccelerator,
            interrupted_by_mouse_event
        )?,
        key_code: field!(record, KrKeyboardAccelerator, key_code)?,
        modifiers: field!(record, KrKeyboardAccelerator, modifiers)?,
        key_state: field!(record, KrKeyboardAccelerator, key_state)?,
        time_ticks_us: field!(record, KrKeyboardAccelerator, time_ticks_us)?,
        source_device_id: field!(record, KrKeyboardAccelerator, source_device_id)?,
    })
}

unsafe fn fonts(data: *const KrMenuFont, count: usize, stride: usize) -> Option<Vec<MenuFont>> {
    let minimum = offset_of!(KrMenuFont, text_gamma) + size_of::<f32>();
    // SAFETY: The caller owns this array and the supplied row extent.
    let rows = unsafe { records(data, count, stride, minimum) }?;
    rows.map(|row| {
        let row = row?;
        // SAFETY: The browser owns the font name descriptor array and each string.
        let actual_families = unsafe {
            strings(
                field!(row, KrMenuFont, actual_families)?,
                field!(row, KrMenuFont, actual_family_count)?,
            )
        }?;
        // SAFETY: The browser owns the primary font name buffer until return.
        let family = unsafe { copy(field!(row, KrMenuFont, family)?) }?;
        Some(MenuFont {
            family,
            actual_families,
            size_pixels: field!(row, KrMenuFont, size_pixels)?,
            style: field!(row, KrMenuFont, style)?,
            weight: field!(row, KrMenuFont, weight)?,
            height: field!(row, KrMenuFont, height)?,
            baseline: field!(row, KrMenuFont, baseline)?,
            cap_height: field!(row, KrMenuFont, cap_height)?,
            render_flags: Flags::from_bits(field!(row, KrMenuFont, render_flags)?),
            hinting: field!(row, KrMenuFont, hinting)?,
            subpixel_rendering: field!(row, KrMenuFont, subpixel_rendering)?,
            text_contrast: field!(row, KrMenuFont, text_contrast)?,
            text_gamma: field!(row, KrMenuFont, text_gamma)?,
        })
    })
    .collect()
}

unsafe fn colors(data: *const KrMenuColor, count: usize, stride: usize) -> Option<Vec<MenuColor>> {
    let minimum = offset_of!(KrMenuColor, color) + size_of::<u32>();
    // SAFETY: The caller owns this array and the supplied row extent.
    let rows = unsafe { records(data, count, stride, minimum) }?;
    rows.map(|row| {
        let row = row?;
        let resolved = field!(row, KrMenuColor, resolved)?;
        Some(MenuColor {
            role: field!(row, KrMenuColor, role)?,
            semantic_id: field!(row, KrMenuColor, semantic_id)?,
            color: resolved.then_some(Color(field!(row, KrMenuColor, color)?)),
        })
    })
    .collect()
}
