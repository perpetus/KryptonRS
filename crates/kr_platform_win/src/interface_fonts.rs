//! The Windows system font list used by the interface-font picker.

use std::{cmp::Ordering, sync::OnceLock};

use gpui::{App, Task};
use windows::{
    Win32::{
        Globalization::{
            CSTR_GREATER_THAN, CSTR_LESS_THAN, CompareStringEx, GetUserDefaultLocaleName,
            NORM_IGNORECASE,
        },
        Graphics::DirectWrite::{
            DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_WEIGHT_NORMAL, DWriteCreateFactory, IDWriteFactory,
            IDWriteLocalizedStrings,
        },
        System::SystemServices::LOCALE_NAME_MAX_LENGTH,
    },
    core::{BOOL, Error, PCWSTR, Result, w},
};

/// A stable family value and its user-localized picker label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceFont {
    /// The English DirectWrite family, falling back to its first recorded name.
    pub family: String,
    /// The family name in the Windows user locale, with the same fallback.
    pub label: String,
}

static FONTS: OnceLock<Vec<InterfaceFont>> = OnceLock::new();

/// Opens DirectWrite's shared collection without enumerating picker rows.
pub(crate) fn prime_directwrite() {
    // SAFETY: The requested DirectWrite interface is the shared factory.
    let Ok(factory) =
        (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) })
    else {
        return;
    };
    let mut collection = None;
    // SAFETY: The factory is live and the writable slot receives the collection.
    let _collection = unsafe { factory.GetSystemFontCollection(&raw mut collection, false) };
}

/// Enumerates and caches the system font families on a background thread.
pub fn installed_interface_fonts(cx: &App) -> Task<&'static [InterfaceFont]> {
    cx.background_executor().spawn(async {
        FONTS
            .get_or_init(|| enumerate().unwrap_or_default())
            .as_slice()
    })
}

fn enumerate() -> Result<Vec<InterfaceFont>> {
    // SAFETY: The factory is requested with the concrete IDWriteFactory interface.
    let factory = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }?;
    let mut collection = None;
    // SAFETY: The factory is live and the out slot is writable.
    unsafe { factory.GetSystemFontCollection(&raw mut collection, true) }?;
    let collection = collection.ok_or_else(Error::empty)?;
    let mut locale = [0; LOCALE_NAME_MAX_LENGTH as usize];
    // SAFETY: Windows writes into the bounded, zero-initialized locale buffer.
    let _locale_length = unsafe { GetUserDefaultLocaleName(&mut locale) };
    let locale = PCWSTR(locale.as_ptr());
    // SAFETY: The system collection is live and owned by this function.
    let count = unsafe { collection.GetFontFamilyCount() };
    let mut names = Vec::with_capacity(count as usize);
    for index in 0..count {
        // SAFETY: The index is within the collection's family count.
        let Ok(family) = (unsafe { collection.GetFontFamily(index) }) else {
            continue;
        };
        // SAFETY: The settings select the family's normal face.
        let Ok(normal) = (unsafe {
            family.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
        }) else {
            continue;
        };
        // SAFETY: The selected font face is live.
        if unsafe { normal.IsSymbolFont() }.as_bool() {
            continue;
        }
        // SAFETY: The selected family is live.
        let Ok(localized) = (unsafe { family.GetFamilyNames() }) else {
            continue;
        };
        names.push((name(&localized, w!("en-us"))?, name(&localized, locale)?));
    }
    names.sort_unstable_by(|(a_family, a_label), (b_family, b_label)| {
        // SAFETY: The locale is terminated and both string slices are live for the comparison.
        let order =
            unsafe { CompareStringEx(locale, NORM_IGNORECASE, a_label, b_label, None, None, None) };
        match order {
            CSTR_LESS_THAN => Ordering::Less,
            CSTR_GREATER_THAN => Ordering::Greater,
            _ => a_family.cmp(b_family),
        }
    });
    Ok(names
        .into_iter()
        .map(|(family, label)| InterfaceFont {
            family: String::from_utf16_lossy(&family),
            label: String::from_utf16_lossy(&label),
        })
        .collect())
}

fn name(names: &IDWriteLocalizedStrings, locale: PCWSTR) -> Result<Vec<u16>> {
    let mut index = 0;
    let mut found = BOOL(0);
    // SAFETY: The locale is terminated and both outputs are writable.
    let result = unsafe { names.FindLocaleName(locale, &raw mut index, &raw mut found) };
    if result.is_err() || !found.as_bool() {
        index = 0;
    }
    // SAFETY: DirectWrite validates the index against the live localized name table.
    let length = unsafe { names.GetStringLength(index) }? as usize;
    let mut buffer = vec![0; length + 1];
    // SAFETY: The buffer includes room for the string and its terminator.
    unsafe { names.GetString(index, &mut buffer) }?;
    buffer.truncate(length);
    Ok(buffer)
}
