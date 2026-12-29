//! A message kept where it's drawn, so later frames skip the lookup.

use std::sync::OnceLock;

use gpui::SharedString;

use crate::locale::{LOCALE_COUNT, active_index};

/// One message without arguments, resolved once per locale. [`t!`](crate::t)
/// keeps one at every place it's used.
pub struct KeptText([OnceLock<SharedString>; LOCALE_COUNT]);

impl KeptText {
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "It's only ever made for a static"
    )]
    pub const fn new() -> Self {
        Self([const { OnceLock::new() }; LOCALE_COUNT])
    }

    /// The message `id` in the active locale, as [`text`](crate::text) finds it.
    #[must_use]
    pub fn get(&'static self, id: &str) -> SharedString {
        match self.0.get(active_index()) {
            Some(kept) => kept.get_or_init(|| crate::text(id)).clone(),
            None => crate::text(id),
        }
    }
}
