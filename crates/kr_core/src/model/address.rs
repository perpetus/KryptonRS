use crate::core::{flags::Flag, ids::ImageId};

/// State flags supplied by the browser's address field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AddressFlag {
    Open = 1 << 0,
    Focused = 1 << 1,
    NewTab = 1 << 2,
    /// The field shows the site a bang names in place of its search icon.
    ShowsKeywords = 1 << 3,
    /// It shows one at the moment.
    Keyword = 1 << 4,
    /// The field is a chat, whose text stays in the interface.
    Chat = 1 << 5,
}

impl Flag for AddressFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The site that the field's words are searched on, once a bang named it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressKeyword {
    pub name: String,
    pub icon: Option<ImageId>,
}

/// The native selection uses UTF-16 code units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressSelection {
    pub start: u32,
    pub end: u32,
    pub composing: bool,
}

/// Validates address bytes and reports their native UTF-16 length.
///
/// An embedded NUL, an invalid UTF-8 sequence, or a selection inside a
/// surrogate pair or outside the text makes the update invalid.
#[must_use]
pub fn address_text_length(text: &[u8], selection: Option<AddressSelection>) -> Option<u32> {
    let text = std::str::from_utf8(text).ok()?;
    if text.as_bytes().contains(&0) || selection.is_some_and(|s| s.start > s.end) {
        return None;
    }

    let mut length = 0_u32;
    for ch in text.chars() {
        let width = 1 + u32::from(ch.len_utf16() == 2);
        length = length.checked_add(width)?;
        if width == 2 && selection.is_some_and(|s| s.start == length - 1 || s.end == length - 1) {
            return None;
        }
    }

    if selection.is_some_and(|s| s.end > length) {
        return None;
    }
    Some(length)
}
/// Return the visible authority of a hierarchical URL without its credentials.
/// Opaque URLs retain their original text.
#[must_use]
pub fn display_url_authority(url: &str) -> &str {
    let Some((_, after_scheme)) = url.split_once("://") else {
        return url;
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}
