//! Workspace theme and page styling editor transactions.

use crate::{
    core::{
        ids::SpaceId,
        result::{Error, ErrorCode, Result},
    },
    model::{
        boost::{BoostDraft, BoostEdit, BoostEditorState, valid_boost},
        workspace_theme::{ThemeEdit, WorkspaceTheme},
    },
    state::theme_editor_state::{ThemeChange, ThemeEditorState},
};

use super::{Changes, Dirty, MenuUpdate, Store};

/// Store operation that ended an open appearance editor.
#[derive(Clone, Copy, Debug)]
pub enum AppearanceDismissalSource {
    /// The host hid the shell.
    HideShell,
    /// Activation moved outside the frame and its chrome popups.
    WindowDeactivated,
    /// A settings page opened.
    Settings,
    /// A new menu was requested.
    Menu,
    /// A URL drag started.
    UrlDrag,
    /// The host focused the address field.
    FocusAddress,
    /// The host replaced the address field's text.
    SetAddressText,
    /// The launcher opened.
    Launcher,
    /// The Library opened.
    Library,
    /// The split selection dialog opened.
    SplitChooser,
    /// First-run setup took the window.
    Onboarding,
}

/// Editor drafts closed because a different surface opened. As natively
/// (`Shell::DismissBoostEditor`, `Shell::OnThemeEditorDismissed`), the theme
/// and Boost drafts are kept; only an unfinished sidebar Space is cancelled.
#[derive(Debug, Default)]
pub struct AppearanceDismissals {
    pub theme: Option<(Option<SpaceId>, WorkspaceTheme)>,
    pub boost: Option<(AppearanceDismissalSource, BoostDraft)>,
    pub space_draft: Option<SpaceId>,
}

impl Store {
    /// Checks that the requested workspace is available to the theme editor.
    #[must_use]
    pub fn can_open_theme_editor(&self, space: Option<SpaceId>) -> bool {
        let space = space.or_else(|| self.workspaces.active());
        let is_creation = self.workspace_editor.open && self.workspace_editor.value.id == space;
        !self.onboarding.open
            && (is_creation || space.is_none_or(|id| self.workspaces.find(id).is_some()))
    }

    /// Drains host actions created by a transient dismissal.
    #[must_use]
    pub fn take_appearance_dismissals(&mut self) -> AppearanceDismissals {
        std::mem::take(&mut self.appearance_dismissals)
    }

    pub(super) fn retire_boost_draft(&mut self, source: AppearanceDismissalSource) -> Changes {
        if !self.boost.open {
            return Changes::EMPTY;
        }
        self.appearance_dismissals.boost = Some((source, self.boost.draft.clone()));
        self.boost.close();
        Dirty::WorkspaceEditor.into()
    }

    /// The current workspace theme draft, if an editor owns it.
    #[must_use]
    pub const fn theme_editor(&self) -> Option<&ThemeEditorState> {
        self.themes.editor()
    }

    /// Opens a theme draft after resolving the requested workspace.
    pub fn open_theme_editor(&mut self, space: Option<SpaceId>) -> Result<MenuUpdate> {
        let space = space.or_else(|| self.workspaces.active());
        if !self.can_open_theme_editor(space) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "workspace theme editor is unavailable",
            ));
        }
        let closed = self.menus.retire();
        let changes = self.close_address() | self.dismiss_preview() | self.dismiss_switcher();
        self.themes.open(
            space,
            &self.workspaces,
            self.window.theme.accent,
            &self.onboarding,
        );
        Ok(MenuUpdate {
            closed,
            changes: changes | Dirty::ThemeEditor.into(),
            ..MenuUpdate::default()
        })
    }

    /// Applies one local control change before a coalesced host preview.
    #[must_use]
    pub fn edit_theme_draft(&mut self, edit: ThemeEdit) -> Changes {
        match self
            .themes
            .edit(edit, self.settings.appearance().window_material)
        {
            ThemeChange::Unchanged => Changes::EMPTY,
            ThemeChange::Window => Dirty::Theme.into(),
            ThemeChange::Editor => Dirty::ThemeEditor.into(),
            ThemeChange::WindowAndEditor => Changes::from(Dirty::Theme) | Dirty::ThemeEditor.into(),
        }
    }

    /// Finishes the draft and returns the value to confirm with the browser.
    #[must_use]
    pub fn finish_theme_draft(
        &mut self,
        commit: bool,
    ) -> (Changes, Option<(Option<SpaceId>, WorkspaceTheme)>) {
        if self.themes.editor().is_none() {
            return (Changes::EMPTY, None);
        }
        (
            Changes::from(Dirty::Theme) | Dirty::ThemeEditor.into(),
            self.themes.finish(commit),
        )
    }

    /// Current Boost draft and page-picker state.
    #[must_use]
    pub const fn boost_editor(&self) -> &BoostEditorState {
        &self.boost
    }

    /// Opens a live-tab draft or accepts the matching page-picker reply.
    pub fn open_boost_editor(&mut self, value: BoostDraft) -> Result<MenuUpdate> {
        if self.onboarding.open
            || value.tab.is_none_or(|tab| self.tabs.find(tab).is_none())
            || !valid_boost(&value)
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Boost editor is unavailable",
            ));
        }
        let closed = self.menus.retire();
        let changes = self.close_address()
            | self.close_library()
            | self.dismiss_preview()
            | self.dismiss_switcher();
        self.boost.open(value);
        Ok(MenuUpdate {
            closed,
            changes: changes | Dirty::WorkspaceEditor.into(),
            ..MenuUpdate::default()
        })
    }

    /// Checks that an edit still targets the draft that started the interaction.
    #[must_use]
    pub fn accepts_boost_edit(&self, value: &BoostDraft) -> bool {
        let editor = &self.boost;
        editor.open
            && editor.draft.id == value.id
            && editor.draft.tab == value.tab
            && editor.draft.serial == value.serial
            && editor.draft.revision == value.revision
            && valid_boost(value)
    }

    /// Applies a successful browser edit to the still-current draft.
    #[must_use]
    pub fn apply_boost_edit(&mut self, kind: BoostEdit, value: BoostDraft) -> Changes {
        if !self.accepts_boost_edit(&value) {
            return Changes::EMPTY;
        }
        match kind {
            BoostEdit::Commit | BoostEdit::Cancel | BoostEdit::Remove => self.boost.close(),
            BoostEdit::Zap | BoostEdit::Focus => self.boost.update(value, true),
            BoostEdit::Preview | BoostEdit::Share => self.boost.update(value, false),
        }
        Dirty::WorkspaceEditor.into()
    }
}
