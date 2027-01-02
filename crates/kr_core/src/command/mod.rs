//! Semantic interface commands and their plugin policy.

pub mod folders;
pub mod layout;
pub mod library;
pub mod menus;
pub mod navigation;
pub mod settings;
pub mod spaces;
pub mod tabs;
pub mod window;

/// What an enabled plugin can do with a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookPolicy {
    Interceptable,
    ObserveOnly,
    Sealed,
}

/// Stable name and policy for a semantic command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub policy: HookPolicy,
}

/// Where an action started. Only direct input can carry a Shift override.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandOrigin {
    #[default]
    User,
    Shift,
    Menu,
    Shortcut,
    Plugin,
}

/// Commands carry semantic parameters and no toolkit state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiCommand<'a> {
    Tabs(tabs::TabAction),
    Navigation(navigation::NavigationAction<'a>),
    Spaces(spaces::SpaceAction),
    Folders(crate::model::folder::FolderCommand<'a>),
    Layout(layout::LayoutAction),
    Window(crate::model::window::WindowCommand),
    Menu(menus::MenuAction),
    Library(library::LibraryAction),
    Settings(settings::SettingsAction),
}

impl UiCommand<'_> {
    /// Every variant must supply a policy, including additions to nested enums.
    pub const fn spec(self) -> CommandSpec {
        match self {
            Self::Tabs(action) => action.spec(),
            Self::Navigation(action) => action.spec(),
            Self::Spaces(action) => action.spec(),
            Self::Folders(action) => folders::spec(action.kind),
            Self::Layout(action) => action.spec(),
            Self::Window(action) => window::spec(action),
            Self::Menu(action) => action.spec(),
            Self::Library(action) => action.spec(),
            Self::Settings(action) => action.spec(),
        }
    }
}

const fn spec(name: &'static str, policy: HookPolicy) -> CommandSpec {
    CommandSpec { name, policy }
}
