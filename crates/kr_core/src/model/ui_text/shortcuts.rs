/// Messages for shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutsText {
    ShortcutSearch,
    ShortcutRecord,
    ShortcutUnassigned,
    ShortcutUnassign,
    ShortcutReset,
    ShortcutResetAll,
    ShortcutReplace,
    ShortcutConflict,
    ShortcutRejected,
    ShortcutNoResults,
    ShortcutDefaults,
    ShortcutSymbols,
    ShortcutSymbolsHelp,
}

impl ShortcutsText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::ShortcutSearch => "shortcuts-shortcut-search",
            Self::ShortcutRecord => "shortcuts-shortcut-record",
            Self::ShortcutUnassigned => "shortcuts-shortcut-unassigned",
            Self::ShortcutUnassign => "shortcuts-shortcut-unassign",
            Self::ShortcutReset => "shortcuts-shortcut-reset",
            Self::ShortcutResetAll => "shortcuts-shortcut-reset-all",
            Self::ShortcutReplace => "shortcuts-shortcut-replace",
            Self::ShortcutConflict => "shortcuts-shortcut-conflict",
            Self::ShortcutRejected => "shortcuts-shortcut-rejected",
            Self::ShortcutNoResults => "shortcuts-shortcut-no-results",
            Self::ShortcutDefaults => "shortcuts-shortcut-defaults",
            Self::ShortcutSymbols => "shortcuts-shortcut-symbols",
            Self::ShortcutSymbolsHelp => "shortcuts-shortcut-symbols-help",
        }
    }
}
