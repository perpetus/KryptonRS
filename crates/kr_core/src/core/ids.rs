use std::fmt;
use std::num::NonZeroU64;

macro_rules! define_ids {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(NonZeroU64);

            impl $name {
                /// Creates an ID from a raw value. Zero means absence at the browser boundary.
                #[must_use]
                pub const fn from_raw(raw: u64) -> Option<Self> {
                    match NonZeroU64::new(raw) {
                        Some(id) => Some(Self(id)),
                        None => None,
                    }
                }

                #[must_use]
                pub const fn get(self) -> u64 {
                    self.0.get()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    fmt::Display::fmt(&self.0, f)
                }
            }
        )+
    };
}

define_ids! {
    /// Identifies a tab for as long as the browser keeps it.
    TabId,
    FolderId,
    SplitGroupId,
    SpaceId,
    ProfileId,
    ActionId,
    ImageId,
    SearchEngineId,
    TaskId,
    PrivacyFeatureId,
    ImportSourceId,
    DownloadId,
    MediaId,
    LibraryItemId,
    /// One provider of the assistant.
    AgentProviderId,
    /// A saved chat, or a question the assistant waits on.
    AgentRecordId,
    /// Never reused within a window.
    DialogId,
}
