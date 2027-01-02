use crate::{
    core::{flags::Flags, ids::ImageId},
    layout::{
        page_frame::PageFrame,
        shell_layout::{
            ShellLayout, can_override_sidebar, clamp_sidebar_width, next_sidebar_mode,
            sidebar_mode_of, with_sidebar_mode,
        },
    },
    model::{
        layout::{
            LayoutFlag, LayoutPrefs, SidebarToggle, TabLayout, ToolbarLayout, browser_layout_of,
            tab_layout_of,
        },
        multi_page::glance::GlancePhase,
        settings::LayoutEdit,
        tabs::TabFlag,
        window::{NativeTitleBarMetrics, QuickWindowInfo, Theme, WindowFlag, WindowState},
    },
    presentation::settings::layout::edit_layout,
    state::store::{Changes, Dirty, Store, change},
};

/// Result of routing a sidebar mode or compact toggle (`shell.cpp:928-948`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SidebarToggleOutcome {
    /// Space creation owns the sidebar or the layout rejects a local restore.
    Ignored,
    /// Restored a window-locally hidden docked sidebar without asking the host.
    LocalChanges(Changes),
    /// Request updated persistent layout preferences from the host.
    SetLayoutPrefs(LayoutPrefs),
}

/// Layout and transient changes from a native window update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowUpdate {
    pub changes: Changes,
    /// The browser refreshes the Library download list on activation.
    pub refresh_downloads: bool,
}

impl Store {
    /// How the page card meets the chrome. `content_radii` says whether the
    /// browser can round the page's top and bottom corners apart.
    #[must_use]
    pub fn page_frame(&self, content_radii: bool) -> PageFrame {
        let theme = self.window.theme;
        let split = self
            .tabs
            .active()
            .is_some_and(|tab| self.multi_page.split_for_tab(tab).is_some());
        let glance = !matches!(self.multi_page.glance().phase(), GlancePhase::Closed);
        PageFrame {
            corners: self.settings.appearance().customization.corners,
            joinable: content_radii
                && !theme.high_contrast
                && !theme.incognito
                && !self.onboarding.open
                && !split
                && !glance,
            chat: self.chat_place(),
            chat_width: self.chat_panel.width(),
        }
    }

    /// Tabs shown for the active Space, Essentials included.
    #[must_use]
    pub fn visible_tab_count(&self) -> usize {
        let space = self.workspaces.active();
        self.tabs
            .tabs()
            .iter()
            .filter(|tab| tab.flags.has(TabFlag::Favorite) || space.is_none() || tab.space == space)
            .count()
    }

    /// Updates the native caption insets used by shell layout.
    #[must_use]
    pub fn set_native_titlebar(&mut self, metrics: NativeTitleBarMetrics) -> Changes {
        let changed = self.window.native_titlebar != metrics;
        self.window.native_titlebar = metrics;
        change(Dirty::Layout, changed)
    }

    /// Whether the system lets windows show what lies behind them. The window's
    /// material and live glass both need it (`store.cpp:209-214`).
    #[must_use]
    pub fn set_window_transparency(&mut self, enabled: bool) -> Changes {
        let changed = std::mem::replace(&mut self.window.window_transparency, enabled) != enabled;
        change(Dirty::Theme, changed)
    }

    /// Publishes quick-window metadata (`store.cpp:179-189`).
    #[must_use]
    pub fn set_quick_window(&mut self, info: QuickWindowInfo) -> Changes {
        let update = self.window.set_quick_window(info);
        if !update.changed {
            return Changes::EMPTY;
        }
        Changes::from(Dirty::Window)
            | Dirty::Nav.into()
            | Dirty::Library.into()
            | change(Dirty::Layout, update.layout)
    }

    /// Applies browser-owned window bounds and activation state.
    #[must_use]
    pub fn set_window_state(&mut self, state: WindowState) -> WindowUpdate {
        let previous = self.window.window;
        let active = state.flags.has(WindowFlag::Active);
        let was_active = previous.flags.has(WindowFlag::Active);
        let fullscreen = Flags::from(WindowFlag::Fullscreen) | WindowFlag::TabFullscreen.into();
        let entering_fullscreen =
            state.flags.has_any(fullscreen) && !previous.flags.has_any(fullscreen);
        self.window.window = state;
        let mut changes = change(Dirty::Window, state != previous);
        if !active {
            changes |= self.dismiss_switcher();
            if was_active {
                changes |= self.retire_boost_draft(
                    super::appearance_editors::AppearanceDismissalSource::WindowDeactivated,
                );
            }
        }
        if entering_fullscreen {
            changes |= self.close_sidebar_creation();
            if self.command_bar.automatic_focus.is_some() {
                changes |= self.close_address();
            }
        }
        if entering_fullscreen || !active {
            changes |= self.close_library();
        }
        WindowUpdate {
            changes,
            refresh_downloads: active && !was_active,
        }
    }

    /// Updates layout preferences and dismisses transients affected by the new layout.
    #[must_use]
    pub fn set_layout_prefs(&mut self, prefs: LayoutPrefs) -> Changes {
        let old = *self.window.prefs();
        let mut changes = change(Dirty::Layout, old != prefs);
        if tab_layout_of(old.flags) != tab_layout_of(prefs.flags) {
            changes |= self.dismiss_preview();
        }
        if self.window.set_layout_prefs(prefs) {
            changes |= self.close_sidebar_creation();
        }
        changes
    }

    /// Updates compact sidebar and toolbar reveal targets (`shell.cpp:854-924`).
    #[must_use]
    pub fn set_reveal_targets(&mut self, sidebar: bool, toolbar: bool) -> Changes {
        let changed =
            self.window.sidebar_revealed != sidebar || self.window.toolbar_revealed != toolbar;
        self.window.sidebar_revealed = sidebar;
        self.window.toolbar_revealed = toolbar;
        change(Dirty::Layout, changed)
    }

    /// Computes updated layout preferences for a sidebar drag resize, or returns
    /// `None` when Space creation owns the sidebar or the clamped width is unchanged
    /// (`shell.cpp:950-965`).
    #[must_use]
    pub fn sidebar_resize_prefs(&self, width: f32) -> Option<LayoutPrefs> {
        if self.workspace_editor.sidebar_creation.is_some() {
            return None;
        }
        let mut prefs = *self.window.prefs();
        let metrics = self.settings.look().metrics();
        let current = prefs
            .sidebar_width
            .filter(|&w| w > 0.0)
            .unwrap_or(metrics.sidebar_default_width);
        let native_titlebar = self.window.native_titlebar.enabled;
        let requested = clamp_sidebar_width(width, prefs.flags, native_titlebar, metrics);
        if requested.to_bits()
            == clamp_sidebar_width(current, prefs.flags, native_titlebar, metrics).to_bits()
        {
            return None;
        }
        prefs.sidebar_width = Some(requested);
        Some(prefs)
    }

    /// Routes a sidebar mode or compact toggle, restoring a window-locally
    /// hidden docked sidebar before toggling Compact mode (`shell.cpp:877-948`).
    #[must_use]
    pub fn toggle_sidebar(&mut self, toggle: SidebarToggle) -> SidebarToggleOutcome {
        if self.workspace_editor.sidebar_creation.is_some() {
            return SidebarToggleOutcome::Ignored;
        }
        let prefs = *self.window.prefs();
        // Matches `shell.cpp:932-940` and the `sidebar_visibility` restore branch
        // of `Shell::ToggleSidebar` (`shell.cpp:877-890`).
        if toggle == SidebarToggle::Compact
            && self.window.sidebar_visibility == Some(false)
            && tab_layout_of(prefs.flags) == TabLayout::Vertical
            && browser_layout_of(prefs.flags) != ToolbarLayout::Single
        {
            if !can_override_sidebar(&self.window.window, &prefs) {
                return SidebarToggleOutcome::Ignored;
            }
            self.window.sidebar_visibility = None;
            return SidebarToggleOutcome::LocalChanges(Dirty::Layout.into());
        }
        let next = if toggle == SidebarToggle::Compact {
            edit_layout(
                prefs,
                LayoutEdit::CompactMode(!prefs.flags.has(LayoutFlag::CompactMode)),
            )
        } else {
            LayoutPrefs {
                flags: with_sidebar_mode(
                    prefs.flags,
                    next_sidebar_mode(sidebar_mode_of(prefs.flags), toggle),
                ),
                ..prefs
            }
        };
        SidebarToggleOutcome::SetLayoutPrefs(next)
    }

    /// Shows or hides the sidebar in this window only, leaving the saved layout
    /// alone (`shell.cpp:877-900`). `layout` is the one on screen.
    #[must_use]
    pub fn toggle_sidebar_visibility(&mut self, layout: &ShellLayout) -> Changes {
        if self.workspace_editor.sidebar_creation.is_some()
            || !can_override_sidebar(&self.window.window, self.window.prefs())
        {
            return Changes::EMPTY;
        }
        match self.window.sidebar_visibility.take() {
            Some(shown) => {
                if shown {
                    self.window.sidebar_revealed = false;
                }
            }
            None if layout.sidebar_overlays => self.window.sidebar_revealed = false,
            None => self.window.sidebar_visibility = Some(!layout.sidebar_visible),
        }
        Dirty::Layout.into()
    }

    /// Updates the host's theme snapshot.
    #[must_use]
    pub fn set_theme(&mut self, theme: Theme) -> Changes {
        let changed = self.window.theme != theme;
        self.window.theme = theme;
        change(Dirty::Theme, changed)
    }

    /// Updates the host's text-direction override.
    #[must_use]
    pub fn set_text_direction(&mut self, right_to_left: bool) -> Changes {
        let changed = self.window.right_to_left != right_to_left;
        self.window.right_to_left = right_to_left;
        change(Dirty::Text, changed)
    }

    /// Copies the pixels for one browser image and advances its generation.
    #[must_use]
    pub fn put_image(
        &mut self,
        id: ImageId,
        width: usize,
        height: usize,
        stride: usize,
        pixels: &[u8],
    ) -> Changes {
        change(
            Dirty::Images,
            self.images.put(id, width, height, stride, pixels),
        )
    }

    /// Releases a browser image and queues that ID for view-cache eviction.
    #[must_use]
    pub fn drop_image(&mut self, id: ImageId) -> Changes {
        let present = self.images.find(id).is_some();
        self.images.drop_image(id);
        change(Dirty::Images, present)
    }

    fn close_sidebar_creation(&mut self) -> Changes {
        if self.workspace_editor.sidebar_creation.is_none() {
            return Changes::EMPTY;
        }
        let _closed = self.workspace_editor.close();
        Changes::from(Dirty::WorkspaceEditor) | Dirty::Layout.into()
    }
}
