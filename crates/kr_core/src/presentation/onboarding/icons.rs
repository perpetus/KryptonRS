//! Import and search artwork selection.

use crate::core::ids::ImageId;

#[path = "icons_data.rs"]
mod data;

/// An icon from the shared onboarding asset manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OnboardingIconId(usize);

impl OnboardingIconId {
    /// The manifest ID the view uses to resolve embedded artwork.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "The generated aliases carry only IDs in the manifest table"
    )]
    pub const fn manifest_id(self) -> &'static str {
        data::IDS[self.0]
    }
}

/// Keep the bundled fallback for when the host image is missing or undecodable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnboardingImage {
    pub host: Option<ImageId>,
    pub bundled: Option<OnboardingIconId>,
}

impl OnboardingImage {
    /// Try the host image first, then the bundled image if the view cannot load it.
    pub fn resolve<T>(
        self,
        host: impl FnOnce(ImageId) -> Option<T>,
        bundled: impl FnOnce(OnboardingIconId) -> Option<T>,
    ) -> Option<T> {
        self.host
            .and_then(host)
            .or_else(|| self.bundled.and_then(bundled))
    }
}

/// Match the longest eligible prefix so an import channel with its own icon
/// wins over the shorter shared name.
#[must_use]
pub fn onboarding_browser_icon(name: &str) -> Option<OnboardingIconId> {
    let name = name.as_bytes();
    let mut result = None;
    let mut longest = 0;
    for &(alias, icon) in data::BROWSER_ALIASES {
        let size = alias.len();
        if size > longest
            && name
                .get(..size)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(alias.as_bytes()))
            && matches!(name.get(size), None | Some(b' ' | b'\t' | b'(' | b':'))
        {
            longest = size;
            result = Some(icon);
        }
    }
    result
}

fn search_domain(keyword: &str) -> &str {
    let mut keyword = keyword.strip_prefix('@').unwrap_or(keyword);
    for scheme in ["https://", "http://", "www."] {
        if let Some((prefix, rest)) = keyword.split_at_checked(scheme.len())
            && prefix.eq_ignore_ascii_case(scheme)
        {
            keyword = rest;
        }
    }
    keyword
        .split(['/', ':', '?', '#'])
        .next()
        .unwrap_or_default()
}

/// Match the domain (including a dot-separated subdomain) before the exact name.
#[must_use]
pub fn onboarding_search_icon(keyword: &str, name: &str) -> Option<OnboardingIconId> {
    let domain = search_domain(keyword).as_bytes();
    for &(alias, icon) in data::SEARCH_DOMAINS {
        let alias = alias.as_bytes();
        if domain.eq_ignore_ascii_case(alias) {
            return Some(icon);
        }
        if let Some(prefix) = domain.len().checked_sub(alias.len() + 1)
            && let (_, [b'.', suffix @ ..]) = domain.split_at(prefix)
            && suffix.eq_ignore_ascii_case(alias)
        {
            return Some(icon);
        }
    }
    data::SEARCH_NAMES
        .iter()
        .find_map(|&(alias, icon)| name.eq_ignore_ascii_case(alias).then_some(icon))
}

/// Resolve artwork for an import source, preferring the host image.
#[must_use]
pub fn import_source_image(host: Option<ImageId>, name: &str) -> OnboardingImage {
    OnboardingImage {
        host,
        bundled: onboarding_browser_icon(name),
    }
}

/// Resolve artwork for a search engine, preferring the host image.
#[must_use]
pub fn search_engine_image(host: Option<ImageId>, keyword: &str, name: &str) -> OnboardingImage {
    OnboardingImage {
        host,
        bundled: onboarding_search_icon(keyword, name),
    }
}
