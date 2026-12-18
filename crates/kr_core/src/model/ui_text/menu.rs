/// Messages for menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuText {
    AppMenu,
    AppMenuZoom,
    MenuShowMoreOptions,
    MenuRefresh,
    MenuCut,
    MenuCopy,
    MenuPaste,
}

impl MenuText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::AppMenu => "menu-app-menu",
            Self::AppMenuZoom => "menu-app-menu-zoom",
            Self::MenuShowMoreOptions => "menu-show-more-options",
            Self::MenuRefresh => "menu-refresh",
            Self::MenuCut => "menu-cut",
            Self::MenuCopy => "menu-copy",
            Self::MenuPaste => "menu-paste",
        }
    }
}
