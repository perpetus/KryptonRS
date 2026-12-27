//! The interface font of a look, when the user hasn't chosen one.

use std::sync::Arc;

use gpui::{App, Global, SharedString};

use crate::{
    Look, Typography,
    fonts::{BundledFontLoader, BundledFontState},
};

/// Stands in for a look's own font where that isn't installed.
const FALLBACK: &str = "Inter Variable";

/// The families installed on this system, listed once and only for a look that
/// asks for one.
#[derive(Default)]
pub struct InstalledFonts {
    names: Option<Arc<[String]>>,
}

impl Global for InstalledFonts {}

impl Look {
    /// The families the look is drawn with, best first. `None` means that the
    /// system's own interface font is the look's.
    const fn families(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Windows if cfg!(windows) => None,
            Self::MacOs if cfg!(target_os = "macos") => None,
            Self::Windows | Self::MacOs => Some(&[]),
            Self::Gnome => Some(&["Adwaita Sans", "Cantarell"]),
            Self::Plasma => Some(&["Noto Sans"]),
        }
    }
}

impl Typography {
    /// The typography of `look`. It keeps the system's font until the look's
    /// own is ready; [`InstalledFonts`] and [`BundledFontLoader`] change then.
    #[must_use]
    pub fn of_look(look: Look, cx: &mut App) -> Self {
        let base = Self::krypton();
        let Some(families) = look.families() else {
            return base;
        };
        if !families.is_empty() {
            let Some(installed) = InstalledFonts::names(cx) else {
                return base;
            };
            let found = families
                .iter()
                .find(|family| installed.iter().any(|name| name == *family));
            if let Some(family) = found {
                return base.with_interface_family(SharedString::new_static(family));
            }
        }
        match BundledFontLoader::ensure_loaded(FALLBACK, cx) {
            BundledFontState::Ready => {
                base.with_interface_family(SharedString::new_static(FALLBACK))
            }
            BundledFontState::Unloaded | BundledFontState::Loading | BundledFontState::Failed => {
                base
            }
        }
    }
}

impl InstalledFonts {
    /// Lists the installed families, so that [`Self::among`] knows them.
    pub fn list(cx: &mut App) {
        let _names = Self::names(cx);
    }

    /// Those of `families` that are installed. Empty until they are listed.
    #[must_use]
    pub fn among(families: &[&'static str], cx: &App) -> Vec<&'static str> {
        let Some(names) = cx
            .try_global::<Self>()
            .and_then(|fonts| fonts.names.as_deref())
        else {
            return Vec::new();
        };
        families
            .iter()
            .filter(|family| names.iter().any(|name| name == *family))
            .copied()
            .collect()
    }

    /// The installed families, or `None` while they are being listed.
    fn names(cx: &mut App) -> Option<Arc<[String]>> {
        if let Some(fonts) = cx.try_global::<Self>() {
            return fonts.names.clone();
        }
        let text_system = cx.text_system().clone();
        // Linux keeps the list in memory. Elsewhere it is read from the system.
        if cfg!(target_os = "linux") {
            let names: Arc<[String]> = text_system.all_font_names().into();
            cx.set_global(Self {
                names: Some(Arc::clone(&names)),
            });
            return Some(names);
        }
        cx.set_global(Self::default());
        let listing = cx
            .background_executor()
            .spawn(async move { text_system.all_font_names() });
        cx.spawn(async move |cx| {
            let names = listing.await.into();
            cx.update(|cx| cx.set_global(Self { names: Some(names) }));
        })
        .detach();
        None
    }
}
