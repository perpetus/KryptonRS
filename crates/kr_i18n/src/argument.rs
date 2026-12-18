//! Values filled into a message's placeables.

use std::borrow::Cow;

use fluent_bundle::FluentValue;
use gpui::SharedString;

/// Opens a stretch of text that keeps its own direction.
const ISOLATE: char = '\u{2068}';
/// Closes the stretch [`ISOLATE`] opened, and every override left open in it.
const ISOLATE_END: char = '\u{2069}';

/// A value a message can show: a number, or text such as a page title.
pub trait Argument<'a> {
    fn into_fluent(self) -> FluentValue<'a>;
}

macro_rules! numbers {
    ($($number:ty),* $(,)?) => {
        $(
            impl<'a> Argument<'a> for $number {
                fn into_fluent(self) -> FluentValue<'a> {
                    FluentValue::from(self)
                }
            }
        )*
    };
}

numbers![i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64];

impl<'a> Argument<'a> for &'a str {
    fn into_fluent(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self))
    }
}

impl<'a> Argument<'a> for &'a String {
    fn into_fluent(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self.as_str()))
    }
}

impl<'a> Argument<'a> for &'a SharedString {
    fn into_fluent(self) -> FluentValue<'a> {
        text(Cow::Borrowed(self.as_ref()))
    }
}

impl<'a> Argument<'a> for String {
    fn into_fluent(self) -> FluentValue<'a> {
        text(Cow::Owned(self))
    }
}

/// Text filled into a sentence. Text carrying its own direction controls, as
/// a page title with a right-to-left override can, is isolated, so it can't
/// turn the rest of the sentence around.
fn text(text: Cow<'_, str>) -> FluentValue<'_> {
    let steers = |c: char| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    if text.contains(steers) {
        FluentValue::String(Cow::Owned(format!("{ISOLATE}{text}{ISOLATE_END}")))
    } else {
        FluentValue::String(text)
    }
}
