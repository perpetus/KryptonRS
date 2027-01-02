//! Settings top-level tool window, adaptive navigation, search, and Phase 1
//! pages (General & Appearance), ported from `settings_window.cpp:1-915`.

mod actions;
mod appearance;
pub(crate) mod appearance_options;
mod assistant;
mod assistant_programs;
mod browser_icon;
mod browser_pages;
mod browser_rows;
mod containers;
pub(crate) mod control_style;
pub(crate) mod dropdown;
mod general;
mod glass_row;
mod interface_switch;
pub(crate) mod layout_diagram;
mod links;
mod local_models;
mod look_cards;
mod new_tab_start;
mod plugins;
pub(crate) mod privacy;
mod reorder;
mod search;
mod services;
mod shortcuts;
mod space_order;
pub(crate) mod style;
mod workspaces;

use self::control_style::SettingsControlFrame as _;

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    num::NonZeroIsize,
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AsyncApp, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable as _,
    KeyDownEvent, MouseButton, MouseDownEvent, Role, ScrollHandle, SharedString, Subscription,
    Task, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, fill, point, px, size,
};
use kr_core::{
    core::ids::{PrivacyFeatureId, SpaceId},
    model::settings::SettingsSection,
    presentation::{
        privacy_features::PrivacyFeatureRows,
        settings::{
            local_models::ModelChoices,
            pages::{SettingsPages, SettingsSources, present_settings},
            sections::{SettingsSectionIcon, settings_description},
        },
    },
};
use kr_ui::{
    ActiveTheme as _, Glide, IconRole, NavPaneItem, NavPaneMode, SettingsNavPane, TextInput,
    TextInputVariant, tokens::motion::curves, tokens::settings::SETTINGS,
};

use crate::{
    Browser, DirtySignal, ShellHost, ShellSession, ToolWindowKind,
    chrome::{
        hidden_tools,
        window_frame::{self, CaptionButtons, FrameButtons, TitleStrip, WindowFrame, framed},
    },
    host::forward_unhandled_root_key,
    sync::{Place, SyncPanel},
};

use self::{
    appearance::render_appearance,
    appearance_options::AppearanceCallbacks,
    assistant::{AssistantPage, render_assistant},
    browser_icon::render_browser_icon,
    browser_pages::{
        BrowserPageCallbacks, render_about, render_accessibility, render_downloads,
        render_languages, render_search,
    },
    containers::{ContainerCallbacks, ContainersUiState, render_containers},
    general::{GeneralCallbacks, render_general},
    links::render_links,
    local_models::{LocalModelChoiceHandler, LocalModelCommandHandler, LocalModelsPage},
    privacy::{PrivacyCallbacks, render_privacy},
    search::search_settings,
    shortcuts::{ShortcutCallbacks, ShortcutsUiState, keystroke_to_chord, render_shortcuts},
    style::{SettingsStyle, navigation_fill},
    workspaces::{WorkspaceDialogDraft, WorkspacesCallbacks, render_workspaces},
};

/// Coordinates lazy creation, visibility, hide/show, and teardown for the
/// Settings top-level tool window (mirroring `BrowserToolsHost`).
pub(crate) struct SettingsHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    window: Option<WindowHandle<SettingsView>>,
    opening: bool,
    visible: bool,
    serial: u32,
    /// Closes the window if it stays hidden.
    idle: Option<Task<()>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![cx.observe(signal, |this, _, cx| {
            this.sync(cx);
        })];
        Self {
            session,
            browser,
            host,
            window: None,
            opening: false,
            visible: false,
            serial: 0,
            idle: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.allow_close.set(true);
        self.close(cx);
    }

    /// Keeps a hidden window for a while, then lets its memory go.
    fn close_when_idle(&mut self, cx: &Context<Self>) {
        self.idle = Some(hidden_tools::close_later(cx, |this, cx| {
            if let Some(idle) = this.idle.take() {
                // This is that task, which ends here by itself.
                idle.detach();
            }
            if !this.visible {
                this.close(cx);
            }
        }));
    }

    fn close(&mut self, cx: &mut App) {
        self.visible = false;
        self.idle = None;
        if let Some(window) = self.window.take() {
            self.host.tool_window_closing(ToolWindowKind::Settings);
            drop(window.update(cx, |_, window, cx| {
                kr_ui::combo_box::popup::release_dropdown_owner(window, cx);
                window.remove_window();
            }));
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (open, serial) = {
            let guard = session_entity.read(cx);
            let state = guard.store().settings();
            (state.open, state.open_serial)
        };
        if !open {
            if !self.host.hides_tool_windows() {
                self.close(cx);
            } else if self.visible {
                self.visible = false;
                if let Some(window) = self.window {
                    let host = Rc::clone(&self.host);
                    let updated = window.update(cx, |view, window, cx| {
                        view.prepare_hidden(window, cx);
                        host.tool_window_visibility_changed(
                            ToolWindowKind::Settings,
                            window,
                            false,
                        );
                    });
                    if updated.is_err() {
                        self.window = None;
                    } else {
                        self.close_when_idle(cx);
                    }
                }
            }
            return;
        }
        self.idle = None;
        if let Some(window) = self.window {
            let activate = !self.visible || self.serial != serial;
            self.serial = serial;
            self.visible = true;
            let host = Rc::clone(&self.host);
            let updated = window.update(cx, |view, window, cx| {
                view.sync_from_session(cx);
                if activate {
                    host.tool_window_visibility_changed(ToolWindowKind::Settings, window, true);
                    window.activate_window();
                }
            });
            if updated.is_ok() {
                return;
            }
            self.window = None;
            self.visible = false;
        }

        if self.opening {
            return;
        }
        self.opening = true;
        let title = kr_i18n::t!("settings-title");
        let options = settings_window_options(title, self.host.tool_window_parent());
        let session_clone = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let host = Rc::clone(&self.host);
        let allow_close = Rc::clone(&self.allow_close);
        let open_task = cx.open_window(options, move |window, cx| {
            if let Some(session) = session_clone.upgrade() {
                window.set_context_entity(session.entity_id(), cx);
            }
            let view = cx.new(|cx| {
                SettingsView::new(
                    session_clone,
                    browser,
                    Rc::clone(&host),
                    allow_close,
                    window,
                    cx,
                )
            });
            view.update(cx, |view, cx| view.observe_outside_press(window, cx));
            host.configure_tool_window(
                ToolWindowKind::Settings,
                window,
                f32::from(SETTINGS.window_width),
                f32::from(SETTINGS.window_height),
                f32::from(SETTINGS.minimum_width),
                f32::from(SETTINGS.minimum_height),
            );
            host.tool_window_visibility_changed(ToolWindowKind::Settings, window, true);
            view
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| match open_task.await {
            Ok(window) => {
                drop(weak_self.update(cx, |this, cx| {
                    this.opening = false;
                    let still_open = this
                        .session
                        .upgrade()
                        .is_some_and(|s| s.read(cx).store().settings().open);
                    this.window = Some(window);
                    this.serial = serial;
                    if still_open {
                        this.visible = true;
                    } else {
                        this.visible = false;
                        let host = Rc::clone(&this.host);
                        drop(window.update(cx, |view, window, cx| {
                            view.prepare_hidden(window, cx);
                            host.tool_window_visibility_changed(
                                ToolWindowKind::Settings,
                                window,
                                false,
                            );
                        }));
                        this.close_when_idle(cx);
                    }
                }));
            }
            Err(error) => {
                log::warn!("settings: failed to open Settings window: {error:#}");
                drop(weak_self.update(cx, |this, _| {
                    this.opening = false;
                }));
            }
        })
        .detach();
    }
}

fn settings_window_options(title: SharedString, parent: Option<NonZeroIsize>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(120.0), px(80.0)),
            size: size(SETTINGS.window_width, SETTINGS.window_height),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: true,
        // The Win32 host shows it once its frame is ready.
        show: !cfg!(windows),
        kind: if parent.is_some() {
            WindowKind::Floating
        } else {
            WindowKind::Normal
        },
        native_child_parent: parent,
        is_movable: true,
        is_resizable: true,
        is_minimizable: false,
        // C++ Settings uses Mica; only the navigation pane shows it, because
        // the content pane takes the opaque Settings background
        // (`settings_window.cpp:93, 136-140`).
        window_background: if cfg!(windows) {
            WindowBackgroundAppearance::MicaBackdrop
        } else if cfg!(target_os = "linux") {
            // The frame's shadow and corners need it.
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        window_decorations: window_frame::decorations(),
        window_min_size: Some(size(SETTINGS.minimum_width, SETTINGS.minimum_height)),
        ..WindowOptions::default()
    }
}

/// Top-level Settings view mounted inside the lazily created Settings window.
pub struct SettingsView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    focus_handle: FocusHandle,
    search_input: Entity<TextInput>,
    shortcuts_search_input: Entity<TextInput>,
    container_name_input: Entity<TextInput>,
    workspace_name_input: Entity<TextInput>,
    workspace_glyph_input: Entity<TextInput>,
    sidebar_width_input: Entity<TextInput>,
    sync_panel: Entity<SyncPanel>,
    pages: SettingsPages,
    last_section: SettingsSection,
    section_transition_id: u64,
    open_dropdown: Option<SharedString>,
    pane_open_compact: bool,
    scroll_handle: ScrollHandle,
    scroll_offsets: HashMap<SettingsSection, gpui::Point<gpui::Pixels>>,
    privacy_rows: PrivacyFeatureRows,
    privacy_revision: u64,
    expanded_privacy: HashSet<PrivacyFeatureId>,
    shortcuts_ui: ShortcutsUiState,
    containers_ui: ContainersUiState,
    model_choices: ModelChoices,
    space_drag: Option<reorder::RowDrag<SpaceId>>,
    workspace_dialog: Option<WorkspaceDialogDraft>,
    /// The user is asked whether every saved chat should go.
    deleting_chats: bool,
    /// The visit to the AI page that asked for its programs.
    programs_listed: Option<u32>,
    search_open: bool,
    subscriptions: Vec<Subscription>,
}

/// Creates a standalone [`SettingsView`] entity attached to `session`.
pub fn mount_settings(
    session: &Entity<ShellSession>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SettingsView> {
    let browser = Rc::clone(session.read(cx).browser());
    let host = Rc::clone(session.read(cx).host());
    let weak = session.downgrade();
    let allow_close = Rc::new(Cell::new(false));
    cx.new(|cx| SettingsView::new(weak, browser, host, allow_close, window, cx))
}

impl SettingsView {
    /// Light-dismisses Settings when it loses activation to an actual press
    /// outside it (`SettingsWindow` `Activated`, `Shell::OnSettingsDeactivated`).
    fn observe_outside_press(&mut self, window: &mut Window, cx: &Context<Self>) {
        let subscription = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active()
                || this.workspace_dialog.is_some()
                || !this.host.deactivated_by_outside_press(window)
            {
                return;
            }
            let Some(session) = this.session.upgrade() else {
                return;
            };
            cx.defer(move |cx| {
                session.update(cx, |session, cx| {
                    if session.store().should_dismiss_settings_on_deactivate() {
                        session.close_settings(cx);
                    }
                });
            });
        });
        self.subscriptions.push(subscription);
    }

    fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        allow_close: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if cfg!(not(target_os = "windows")) {
            // The font list offers only what is installed.
            kr_ui::InstalledFonts::list(cx);
        }
        let search_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-search-input",
                kr_i18n::t!("settings-search-placeholder"),
                cx,
            );
            input.set_variant(TextInputVariant::Search { attached: false }, cx);
            input.set_placeholder(kr_i18n::t!("settings-search-placeholder"), cx);
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let shortcuts_search_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-shortcuts-search-input",
                kr_i18n::t!("shortcuts-shortcut-search"),
                cx,
            );
            input.set_variant(TextInputVariant::Search { attached: false }, cx);
            input.set_placeholder(kr_i18n::t!("shortcuts-shortcut-search"), cx);
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let container_name_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-container-name-input",
                kr_i18n::t!("containers-container-name"),
                cx,
            );
            input.set_placeholder(kr_i18n::t!("containers-container-name"), cx);
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let workspace_name_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-workspace-name-input",
                kr_i18n::t!("settings-workspace-name"),
                cx,
            );
            input.set_placeholder(kr_i18n::t!("settings-workspace-name"), cx);
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let workspace_glyph_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-workspace-glyph-input",
                kr_i18n::t!("settings-workspace-icon"),
                cx,
            );
            input.set_placeholder(kr_i18n::t!("settings-workspace-icon"), cx);
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let sidebar_width_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "settings-sidebar-width-input",
                kr_i18n::t!("settings-sidebar-width"),
                cx,
            );
            input.set_policy(
                kr_ui::TextInputPolicy {
                    spell_check: false,
                    scope: kr_ui::TextInputScope::Number,
                    ..kr_ui::TextInputPolicy::default()
                },
                cx,
            );
            input
        });
        let search_sub = cx.observe(&search_input, |this, _, cx| {
            let has_text = !this.search_input.read(cx).value().trim().is_empty();
            this.search_open = has_text;
            cx.notify();
        });
        let shortcuts_search_sub = cx.observe(&shortcuts_search_input, |_, _, cx| {
            cx.notify();
        });
        // The frame shows whether the window is the active one.
        let activation = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        let sync_panel = {
            let session = session.clone();
            cx.new(|cx| SyncPanel::new(session, Place::Settings, cx))
        };
        let mut subscriptions = vec![search_sub, shortcuts_search_sub, activation];
        if let Some(session_entity) = session.upgrade() {
            let signal = session_entity.read(cx).settings_signal();
            subscriptions.push(cx.observe(&signal, |this, _, cx| {
                this.sync_from_session(cx);
            }));
        }
        dropdown::install(window, session.clone(), cx);
        crate::chrome::text_menu::install(window, session.clone(), cx);
        let close_session = session.clone();
        window.on_window_should_close(cx, move |_window, cx| {
            if allow_close.get() {
                return true;
            }
            if let Some(session_entity) = close_session.upgrade() {
                cx.defer(move |cx| {
                    session_entity.update(cx, |session, cx| {
                        session.close_settings(cx);
                    });
                });
            }
            false
        });

        let mut view = Self {
            session,
            browser,
            host,
            focus_handle: cx.focus_handle(),
            search_input,
            shortcuts_search_input,
            container_name_input,
            workspace_name_input,
            workspace_glyph_input,
            sidebar_width_input,
            sync_panel,
            pages: SettingsPages::default(),
            last_section: SettingsSection::General,
            section_transition_id: 0,
            open_dropdown: None,
            pane_open_compact: false,
            scroll_handle: ScrollHandle::new(),
            scroll_offsets: HashMap::new(),
            privacy_rows: PrivacyFeatureRows::default(),
            privacy_revision: u64::MAX,
            expanded_privacy: HashSet::new(),
            shortcuts_ui: ShortcutsUiState::default(),
            containers_ui: ContainersUiState::default(),
            model_choices: ModelChoices::default(),
            space_drag: None,
            workspace_dialog: None,
            deleting_chats: false,
            programs_listed: None,
            search_open: false,
            subscriptions,
        };
        view.sync_from_session(cx);
        view
    }

    fn prepare_hidden(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.open_dropdown = None;
        kr_ui::combo_box::popup::close_owned_dropdown(window, cx);
        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
        cx.notify();
    }

    fn sync_from_session(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (section, width_text, new_container) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let sources = SettingsSources {
                settings: store.settings(),
                browser: store.browser_settings(),
                services: store.browser_services(),
                local_models: store.local_models(),
                layout: store.window().prefs(),
                workspaces: store.workspaces(),
                privacy: store.privacy_features(),
                containers: Some(store.containers()),
                agent: store.agent(),
            };
            self.pages.rebuild(&sources);
            if sources.privacy.revision != self.privacy_revision {
                self.privacy_rows.rebuild(sources.privacy);
                self.privacy_revision = sources.privacy.revision;
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "sidebar width is positive DIPs in normal layout range"
            )]
            let width = store
                .window()
                .prefs()
                .sidebar_width
                .unwrap_or(240.0)
                .max(0.0)
                .round() as u32;
            let new_container = guard
                .new_container_requested()
                .then_some(store.containers().primary_profile)
                .flatten();
            (store.settings().section, format!("{width}"), new_container)
        };
        if section != self.last_section {
            if self.shortcuts_ui.recording.is_some() {
                self.cancel_shortcut_recording(cx);
            }
            self.containers_ui.cancel_drag();
            self.containers_ui.close_dialog();
            self.space_drag = None;
            self.workspace_dialog = None;
            self.deleting_chats = false;
            self.scroll_offsets
                .insert(self.last_section, self.scroll_handle.offset());
            self.last_section = section;
            self.open_dropdown = None;
            self.section_transition_id = self.section_transition_id.wrapping_add(1);
            if let Some(&saved) = self.scroll_offsets.get(&section) {
                self.scroll_handle.set_offset(saved);
            } else {
                self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
            }
        }
        if let Some(profile) = new_container
            && section == SettingsSection::Containers
        {
            session_entity.update(cx, |session, _| session.new_container_editor_opened());
            self.open_container_editor(profile, None, false, cx);
        }
        self.list_programs(cx);
        let current = self.sidebar_width_input.read(cx).value().to_owned();
        if current != width_text {
            self.sidebar_width_input.update(cx, |input, cx| {
                input.set_value(width_text, cx);
            });
        }
        cx.notify();
    }
}

fn section_icon_role(icon: SettingsSectionIcon) -> IconRole {
    match icon {
        SettingsSectionIcon::Settings => IconRole::Settings,
        SettingsSectionIcon::Apps => IconRole::Apps,
        SettingsSectionIcon::Archive => IconRole::Archive,
        SettingsSectionIcon::Sync => IconRole::ArrowRepeatAll,
        SettingsSectionIcon::Link => IconRole::Link,
        SettingsSectionIcon::Color => IconRole::Color,
        SettingsSectionIcon::Image => IconRole::Image,
        SettingsSectionIcon::Privacy => IconRole::Privacy,
        SettingsSectionIcon::Search => IconRole::Search,
        SettingsSectionIcon::Assistant => IconRole::Sparkles,
        SettingsSectionIcon::Download => IconRole::Download,
        SettingsSectionIcon::LocalLanguage => IconRole::LocalLanguage,
        SettingsSectionIcon::Keyboard => IconRole::Keyboard,
        SettingsSectionIcon::Accessibility => IconRole::Accessibility,
        SettingsSectionIcon::Info => IconRole::Info,
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = SettingsStyle::resolve(cx);
        let theme = cx.theme();
        let frame = WindowFrame::seamless(window, theme);
        let viewport_w = frame.content_width(window);
        let can_expand = viewport_w >= SETTINGS.expanded_threshold;
        let query = self.search_input.read(cx).value().to_owned();
        let hits = if self.search_open {
            search_settings(&self.pages, &query)
        } else {
            Vec::new()
        };

        let Some(session_entity) = self.session.upgrade() else {
            return div().size_full().bg(style.background).into_any_element();
        };

        let view_entity = cx.entity();
        let open_dropdown = self.open_dropdown.clone();
        let on_toggle_dd: appearance_options::DropdownToggleHandler = {
            let entity = view_entity.clone();
            Rc::new(move |next, _, cx| {
                entity.update(cx, |this, cx| {
                    this.open_dropdown = next;
                    cx.notify();
                });
            })
        };
        let on_appearance_edit: appearance_options::AppearanceEditHandler = {
            let entity = view_entity.clone();
            Rc::new(move |edit, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_appearance_edit(edit, cx);
                });
            })
        };
        let on_layout_choice: appearance_options::LayoutChoiceHandler = {
            let entity = view_entity.clone();
            Rc::new(move |choice, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_layout_choice(choice, cx);
                });
            })
        };
        let on_layout_edit: appearance_options::LayoutEditHandler = {
            let entity = view_entity.clone();
            Rc::new(move |edit, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_layout_edit(edit, cx);
                });
            })
        };
        let on_look: appearance_options::LookHandler = {
            let entity = view_entity.clone();
            Rc::new(move |look, _, cx| {
                entity.update(cx, |this, cx| this.apply_look(look, cx));
            })
        };
        let on_browser_setting: general::BrowserSettingHandler = {
            let entity = view_entity.clone();
            Rc::new(move |setting, value, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_browser_setting(setting, value, cx);
                });
            })
        };
        let on_privacy_expand: privacy::PrivacyExpandHandler = {
            let entity = view_entity.clone();
            Rc::new(move |id, _, cx| {
                entity.update(cx, |this, cx| {
                    if !this.expanded_privacy.remove(&id) {
                        this.expanded_privacy.insert(id);
                    }
                    cx.notify();
                });
            })
        };
        let on_privacy_toggle: privacy::PrivacyToggleHandler = {
            let entity = view_entity.clone();
            Rc::new(move |id, enabled, _, cx| {
                entity.update(cx, |this, cx| {
                    this.request_privacy_feature(id, enabled, cx);
                });
            })
        };
        let on_privacy_confirm: privacy::PrivacyConfirmHandler = {
            let entity = view_entity.clone();
            Rc::new(move |id, accepted, _, cx| {
                entity.update(cx, |this, cx| {
                    this.confirm_privacy_feature(id, accepted, cx);
                });
            })
        };
        let on_privacy_manage: privacy::PrivacyManageHandler = {
            let entity = view_entity.clone();
            Rc::new(move |id, _, cx| {
                entity.update(cx, |this, cx| {
                    this.manage_privacy_feature(id, cx);
                });
            })
        };
        let on_privacy_relaunch: privacy::PrivacyRelaunchHandler = {
            let entity = view_entity.clone();
            Rc::new(move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.relaunch_for_privacy(cx);
                });
            })
        };
        let on_shortcut_record: shortcuts::ShortcutRecordHandler = {
            let entity = view_entity.clone();
            Rc::new(move |command, window, cx| {
                entity.update(cx, |this, cx| {
                    this.start_shortcut_recording(command, window, cx);
                });
            })
        };
        let on_shortcut_unassign: shortcuts::ShortcutActionHandler = {
            let entity = view_entity.clone();
            Rc::new(move |command, _, cx| {
                entity.update(cx, |this, cx| {
                    this.unassign_shortcut(command, cx);
                });
            })
        };
        let on_shortcut_reset: shortcuts::ShortcutActionHandler = {
            let entity = view_entity.clone();
            Rc::new(move |command, _, cx| {
                entity.update(cx, |this, cx| {
                    this.reset_shortcut(command, cx);
                });
            })
        };
        let on_shortcut_replace: shortcuts::ShortcutReplaceHandler = {
            let entity = view_entity.clone();
            Rc::new(move |command, _, cx| {
                entity.update(cx, |this, cx| {
                    this.replace_shortcut_conflict(command, cx);
                });
            })
        };
        let on_shortcut_reset_all: shortcuts::ShortcutResetAllHandler = {
            let entity = view_entity.clone();
            Rc::new(move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.reset_shortcut(0, cx);
                });
            })
        };
        let shortcuts_query = self.shortcuts_search_input.read(cx).value().to_owned();
        let can_edit_shortcuts = self.browser.can_edit_shortcuts();
        let can_edit_containers = self.browser.can_edit_containers();
        let on_container_open_editor = {
            let entity = view_entity.clone();
            Rc::new(
                move |profile: kr_core::core::ids::ProfileId,
                      existing: Option<kr_core::model::containers::Container>,
                      remove: bool,
                      _: &mut Window,
                      cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.open_container_editor(profile, existing, remove, cx);
                    });
                },
            )
        };
        let on_container_move = {
            let entity = view_entity.clone();
            Rc::new(
                move |profile: kr_core::core::ids::ProfileId,
                      entry: kr_core::model::containers::Container,
                      to_index: usize,
                      _: &mut Window,
                      cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.move_container(profile, entry, to_index, cx);
                    });
                },
            )
        };
        let on_container_drag_start = {
            let entity = view_entity.clone();
            Rc::new(
                move |id: String, idx: usize, y: f32, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.containers_ui.dragging_id = Some(id);
                        this.containers_ui.drop_index = Some(idx);
                        this.containers_ui.drag_origin_y = y;
                        cx.notify();
                    });
                },
            )
        };
        let on_container_drag_hover = {
            let entity = view_entity.clone();
            Rc::new(move |idx: usize, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    if this.containers_ui.dragging_id.is_some()
                        && this.containers_ui.drop_index != Some(idx)
                    {
                        this.containers_ui.drop_index = Some(idx);
                        cx.notify();
                    }
                });
            })
        };
        let on_container_drag_drop = {
            let entity = view_entity.clone();
            Rc::new(
                move |profile: kr_core::core::ids::ProfileId, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.drop_container(profile, cx);
                    });
                },
            )
        };
        let on_container_drag_cancel = {
            let entity = view_entity.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    if this.containers_ui.dragging_id.is_some() {
                        this.containers_ui.cancel_drag();
                        cx.notify();
                    }
                });
            })
        };
        let assistant_callbacks = self.assistant_callbacks(cx);
        let can_manage_models = self.browser.can_manage_local_models();
        let on_model_command: LocalModelCommandHandler = {
            let entity = view_entity.clone();
            Rc::new(move |kind, id, command, _, cx| {
                entity.update(cx, |this, cx| {
                    this.manage_local_model(kind, id, command, cx);
                });
            })
        };
        let on_model_choice: LocalModelChoiceHandler = {
            let entity = view_entity.clone();
            Rc::new(move |kind, id, _, cx| {
                entity.update(cx, |this, cx| this.choose_local_model(kind, id, cx));
            })
        };
        let on_workspace_open_editor: workspaces::WorkspaceOpenEditorHandler = {
            let entity = view_entity.clone();
            Rc::new(move |existing, remove, _, cx| {
                entity.update(cx, |this, cx| {
                    this.open_workspace_editor(existing, remove, cx);
                });
            })
        };
        let workspace_dialog_overlay = self.build_workspace_dialog(&view_entity, style, cx);
        let container_dialog_overlay = self.build_container_dialog(&view_entity, style, cx);
        let on_switch_space: workspaces::SpaceSwitchHandler = {
            let entity = view_entity.clone();
            Rc::new(move |space, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_switch_space(space, cx);
                });
            })
        };
        let on_search_engine: browser_pages::SearchEngineHandler = {
            let entity = view_entity.clone();
            Rc::new(move |engine, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_search_engine(engine, cx);
                });
            })
        };
        let on_action: general::SettingsActionHandler = {
            let entity = view_entity.clone();
            Rc::new(move |action, _, cx| {
                entity.update(cx, |this, cx| {
                    this.invoke_action(action, cx);
                });
            })
        };
        let on_site_settings: privacy::SiteSettingsHandler = {
            let session = self.session.clone();
            Rc::new(move |_, cx| {
                drop(session.update(cx, |session, cx| {
                    session.open_site_settings(String::new(), cx);
                }));
            })
        };
        let on_sidebar_width: appearance_options::SidebarWidthHandler = {
            let entity = view_entity.clone();
            Rc::new(move |width, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_sidebar_width(width, cx);
                });
            })
        };
        let on_interface_font: appearance_options::InterfaceFontHandler = {
            let entity = view_entity.clone();
            Rc::new(move |family, _, cx| {
                entity.update(cx, |this, cx| {
                    this.apply_interface_font(family, cx);
                });
            })
        };

        let (
            section,
            collapsed,
            nav_items,
            has_error,
            body_sections,
            title_text,
            desc_text,
            privacy_confirm,
        ) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let sources = SettingsSources {
                settings: store.settings(),
                browser: store.browser_settings(),
                services: store.browser_services(),
                local_models: store.local_models(),
                layout: store.window().prefs(),
                workspaces: store.workspaces(),
                privacy: store.privacy_features(),
                containers: Some(store.containers()),
                agent: store.agent(),
            };
            let native_titlebar = store.window().native_titlebar;
            let panel = present_settings(&self.pages, &sources, native_titlebar.enabled);
            let section = panel.state.section;
            let nav_items: Vec<NavPaneItem> = self
                .pages
                .sections()
                .iter()
                .map(|item| NavPaneItem {
                    id: SharedString::from(format!("settings-nav-{}", item.label.fluent_id()))
                        .into(),
                    label: kr_i18n::text(item.label.fluent_id()),
                    icon: section_icon_role(item.icon),
                    selected: item.section == section,
                })
                .collect();
            let title_text = self
                .pages
                .sections()
                .iter()
                .find(|item| item.section == section)
                .map_or_else(
                    || kr_i18n::t!("settings-title"),
                    |item| kr_i18n::text(item.label.fluent_id()),
                );
            let desc_text = kr_i18n::text(settings_description(section).fluent_id());
            let browser_cb = BrowserPageCallbacks {
                open_dropdown: open_dropdown.clone(),
                on_toggle_dropdown: Rc::clone(&on_toggle_dd),
                on_browser_setting: Rc::clone(&on_browser_setting),
                on_search_engine,
                on_action: Rc::clone(&on_action),
            };
            let privacy_cb = PrivacyCallbacks {
                on_action: Rc::clone(&on_action),
                on_browser_setting: Rc::clone(&browser_cb.on_browser_setting),
                on_site_settings,
                on_toggle_expand: on_privacy_expand,
                on_toggle_feature: on_privacy_toggle,
                on_manage: on_privacy_manage,
                on_relaunch: on_privacy_relaunch,
            };
            let body_sections: Vec<AnyElement> = match section {
                SettingsSection::General => render_general(
                    &panel,
                    style,
                    &GeneralCallbacks {
                        open_dropdown,
                        on_toggle_dropdown: Rc::clone(&on_toggle_dd),
                        on_browser_setting,
                        on_appearance_edit: Rc::clone(&on_appearance_edit),
                        on_layout_edit: Rc::clone(&on_layout_edit),
                        on_action,
                    },
                    cx,
                ),
                SettingsSection::Plugins => plugins::render(session_entity.read(cx), style, cx),
                SettingsSection::Appearance => render_appearance(
                    &panel,
                    style,
                    &AppearanceCallbacks {
                        open_dropdown,
                        on_toggle_dropdown: on_toggle_dd,
                        on_look,
                        on_appearance_edit,
                        on_browser_setting,
                        on_action,
                        on_interface_font,
                        on_layout_choice,
                        on_layout_edit,
                        on_sidebar_width,
                        sidebar_width_input: self.sidebar_width_input.clone(),
                    },
                    plugins::look_rows(&session_entity, style, cx),
                    cx,
                ),
                SettingsSection::Workspaces => render_workspaces(
                    &panel,
                    style,
                    &WorkspacesCallbacks {
                        on_switch_space,
                        on_open_editor: on_workspace_open_editor,
                        on_layout_edit: Rc::clone(&on_layout_edit),
                        on_action: Rc::clone(&on_action),
                        order: self.space_order(store.workspaces().spaces().len(), &view_entity),
                    },
                    cx,
                ),
                SettingsSection::Containers => render_containers(
                    &panel,
                    &self.containers_ui,
                    can_edit_containers,
                    style,
                    &ContainerCallbacks {
                        on_appearance_edit: Rc::clone(&on_appearance_edit),
                        on_open_editor: on_container_open_editor,
                        on_move: on_container_move,
                        on_drag_start: on_container_drag_start,
                        on_drag_hover: on_container_drag_hover,
                        on_drag_drop: on_container_drag_drop,
                        on_drag_cancel: on_container_drag_cancel,
                    },
                    cx,
                ),
                SettingsSection::Links => render_links(&panel, style, &on_layout_edit),
                SettingsSection::Privacy => render_privacy(
                    &panel,
                    store.privacy_features(),
                    &self.privacy_rows,
                    &self.expanded_privacy,
                    style,
                    &privacy_cb,
                    store.agent().switch,
                    cx,
                ),
                SettingsSection::Assistant => render_assistant(
                    &AssistantPage {
                        agent: store.agent(),
                        features: store.privacy_features(),
                        expanded: &self.expanded_privacy,
                        privacy: &privacy_cb,
                        open_dropdown: browser_cb.open_dropdown.as_ref(),
                        on_toggle_dropdown: &browser_cb.on_toggle_dropdown,
                        callbacks: assistant_callbacks,
                        style,
                    },
                    cx,
                ),
                SettingsSection::Search => render_search(&panel, style, &browser_cb, cx),
                SettingsSection::Downloads => render_downloads(&panel, style, &browser_cb, cx),
                SettingsSection::Languages => render_languages(
                    &panel,
                    &LocalModelsPage {
                        state: store.local_models(),
                        choices: self.model_choices,
                        can_manage: can_manage_models,
                        style,
                        open_dropdown: browser_cb.open_dropdown.as_ref(),
                        on_toggle_dropdown: &browser_cb.on_toggle_dropdown,
                        on_command: &on_model_command,
                        on_choice: &on_model_choice,
                    },
                    &browser_cb,
                    cx,
                ),
                SettingsSection::KeyboardShortcuts => render_shortcuts(
                    &panel,
                    &self.shortcuts_ui,
                    &shortcuts_query,
                    can_edit_shortcuts,
                    style,
                    &ShortcutCallbacks {
                        search_input: self.shortcuts_search_input.clone(),
                        on_appearance_edit: Rc::clone(&on_appearance_edit),
                        on_record: on_shortcut_record,
                        on_unassign: on_shortcut_unassign,
                        on_reset: on_shortcut_reset,
                        on_replace: on_shortcut_replace,
                        on_reset_all: on_shortcut_reset_all,
                    },
                    cx,
                ),
                SettingsSection::Accessibility => {
                    render_accessibility(&panel, style, &browser_cb, cx)
                }
                SettingsSection::Sync => vec![self.sync_panel.clone().into_any_element()],
                SettingsSection::About => render_about(&panel, style, &browser_cb, cx),
                SettingsSection::BrowserIcon => {
                    let content_w = (viewport_w
                        - SETTINGS.navigation_width
                        - if can_expand {
                            SETTINGS.page_padding * 2.0
                        } else {
                            SETTINGS.narrow_padding * 2.0
                        })
                    .min(SETTINGS.content_max_width);
                    render_browser_icon(&panel, content_w, style, &on_appearance_edit, cx)
                }
            };
            let privacy_confirm = section
                .lists_optional_features()
                .then(|| {
                    let privacy = store.privacy_features();
                    privacy
                        .confirmation
                        .and_then(|id| privacy.find(id))
                        .map(|feature| {
                            (
                                feature.id,
                                privacy::render_confirmation_dialog(
                                    feature,
                                    style,
                                    Rc::clone(&on_privacy_confirm),
                                    None,
                                    cx,
                                ),
                            )
                        })
                })
                .flatten();
            (
                section,
                panel.state.navigation_collapsed,
                nav_items,
                panel.browser.error,
                body_sections,
                title_text,
                desc_text,
                privacy_confirm,
            )
        };
        let _ = section;
        let nav_mode = if can_expand && !collapsed {
            NavPaneMode::Expanded
        } else {
            NavPaneMode::Compact
        };
        let pane_open = nav_mode == NavPaneMode::Expanded || self.pane_open_compact;
        let sections_copy: Vec<SettingsSection> =
            self.pages.sections().iter().map(|s| s.section).collect();

        let search_footer = div()
            .relative()
            .w_full()
            .child(
                div()
                    .w_full()
                    .settings_field(&style)
                    .flex()
                    .items_center()
                    .child(self.search_input.clone()),
            )
            .when(self.search_open, |el| {
                let hover_bg = theme.palette.button_hover;
                let popup = if hits.is_empty() {
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .text_size(theme.settings_font(SETTINGS.description_size))
                        .text_color(style.secondary)
                        .child(kr_i18n::t!("settings-no-results"))
                        .into_any_element()
                } else {
                    div()
                        .id("settings-search-results")
                        .w_full()
                        .max_h(px(280.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(hits.into_iter().enumerate().map(|(idx, hit)| {
                            let target = hit.section;
                            let entity = view_entity.clone();
                            div()
                                .id(SharedString::from(format!("settings-hit-{idx}")))
                                .role(Role::MenuItem)
                                .w_full()
                                .px(px(10.0))
                                .py(px(6.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_: &ClickEvent, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.select_section(target, cx);
                                    });
                                })
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(theme.settings_font(SETTINGS.body_size))
                                        .text_color(style.foreground)
                                        .child(SharedString::from(hit.title)),
                                )
                                .child(
                                    div()
                                        .text_size(theme.settings_font(SETTINGS.description_size))
                                        .text_color(style.secondary)
                                        .child(SharedString::from(hit.section_title)),
                                )
                        }))
                        .into_any_element()
                };
                el.child(
                    div()
                        .absolute()
                        .bottom(theme.sizes.settings.button_min_height + px(4.0))
                        .left_0()
                        .right_0()
                        .rounded(cx.theme().resolve_radius(theme.sizes.settings.card_radius))
                        .border(SETTINGS.border_width)
                        .border_color(style.border)
                        .bg(style.surface)
                        .py(px(4.0))
                        .child(popup),
                )
            });

        let nav_select_entity = view_entity.clone();
        let nav_dbl_entity = view_entity.clone();
        let nav_toggle_entity = view_entity;
        let nav_pane = SettingsNavPane::new(
            nav_mode,
            pane_open,
            nav_items,
            style.foreground,
            style.secondary,
            style.accent,
        )
        .footer(
            div().flex().flex_col().child(search_footer).children(
                (!matches!(
                    section,
                    SettingsSection::Plugins
                        | SettingsSection::Privacy
                        | SettingsSection::Assistant
                ))
                .then(|| {
                    session_entity.read(cx).plugin_slot(
                        kr_core::plugin::slots::SlotId::SettingsNav,
                        crate::plugins::slots::SlotSide::After,
                        cx,
                    )
                })
                .flatten(),
            ),
        )
        .top_room(if frame.leading { frame.strip } else { px(8.0) })
        .on_select(move |idx, _, cx| {
            if let Some(&target) = sections_copy.get(idx) {
                nav_select_entity.update(cx, |this, cx| {
                    this.select_section(target, cx);
                });
            }
        })
        .on_toggle_pane(move |_, cx| {
            nav_toggle_entity.update(cx, |this, cx| {
                this.pane_open_compact = !this.pane_open_compact;
                cx.notify();
            });
        })
        .on_double_click(move |_, cx| {
            nav_dbl_entity.update(cx, |this, cx| {
                if let Some(session_entity) = this.session.upgrade() {
                    let next = !collapsed;
                    cx.defer(move |cx| {
                        session_entity.update(cx, |session, cx| {
                            session.set_settings_navigation_collapsed(next, cx);
                        });
                    });
                }
            });
        });

        let page_pad = if can_expand {
            SETTINGS.page_padding
        } else {
            SETTINGS.narrow_padding
        };
        let empty_visible = body_sections.is_empty();
        let content_column = div()
            .w_full()
            .max_w(SETTINGS.content_max_width)
            .mx_auto()
            .flex()
            .flex_col()
            .gap(theme.sizes.settings.section_gap)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(SETTINGS.label_gap)
                    .child(
                        div()
                            .text_size(theme.settings_font(SETTINGS.page_title_size))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(style.foreground)
                            .child(title_text),
                    )
                    .child(
                        div()
                            .text_size(theme.settings_font(SETTINGS.description_size))
                            .text_color(style.secondary)
                            .child(desc_text),
                    ),
            )
            .when(has_error, |el| {
                el.child(browser_rows::error_banner(style, cx))
            })
            .when(empty_visible, |el| {
                el.child(
                    div()
                        .text_size(theme.settings_font(SETTINGS.description_size))
                        .text_color(style.secondary)
                        .child(kr_i18n::t!("settings-empty")),
                )
            })
            .children(body_sections);

        // A new section fades in under a layer of the page's own colour that
        // clears, so the page itself is drawn once.
        let page_color = style.background;
        let section_fade =
            (theme.animations_enabled(cx) && self.section_transition_id > 0).then(|| {
                Glide::new(
                    ("settings-page", self.section_transition_id),
                    theme.duration(167.0),
                    curves::ICON_PACK_SWAP.easing(),
                    move |progress, area, window, _| {
                        window.paint_quad(fill(area, page_color.alpha(1.0 - progress)));
                    },
                )
            });

        let host = Rc::clone(&self.host);
        let text_focused = self
            .search_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
            || self
                .shortcuts_search_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .container_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .workspace_name_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .workspace_glyph_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self
                .sidebar_width_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self.sync_panel.read(cx).typing(window, cx);

        let privacy_confirm_id = privacy_confirm.as_ref().map(|(id, _)| *id);
        let privacy_confirm_overlay = privacy_confirm.map(|(_, el)| el);
        let close = cx.weak_entity();
        // Only what lies free of the navigation's items moves the window.
        let strip_left = if frame.leading {
            px(0.0)
        } else if pane_open && nav_mode == NavPaneMode::Expanded {
            SETTINGS.navigation_width
        } else {
            SETTINGS.navigation_compact_width
        };
        let content = div()
            .id("settings-root")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .when_some(navigation_fill(theme, &style), Styled::bg)
            .text_color(style.foreground)
            .flex()
            .flex_row()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let dismissed =
                        kr_ui::combo_box::popup::dismiss_on_owner_press(window, event.position, cx);
                    if dismissed {
                        this.open_dropdown = None;
                    }
                    if dismissed || this.search_open {
                        this.search_open = false;
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if let Some(recording_cmd) = this.shortcuts_ui.recording {
                    cx.stop_propagation();
                    if event.keystroke.key == "escape" {
                        this.cancel_shortcut_recording(cx);
                    } else if let Some(chord) = keystroke_to_chord(&event.keystroke) {
                        this.apply_shortcut_chord(recording_cmd, chord, 0, cx);
                    }
                    return;
                }
                if event.keystroke.key == "escape" {
                    if this.workspace_dialog.is_some() {
                        cx.stop_propagation();
                        this.workspace_dialog = None;
                        cx.notify();
                        return;
                    }
                    if this.containers_ui.dialog.is_some() {
                        cx.stop_propagation();
                        this.containers_ui.close_dialog();
                        cx.notify();
                        return;
                    }
                    if this.containers_ui.dragging_id.is_some() {
                        cx.stop_propagation();
                        this.containers_ui.cancel_drag();
                        cx.notify();
                        return;
                    }
                    if this.cancel_space_drag(cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if this
                        .sync_panel
                        .update(cx, |panel, cx| panel.close_question(window, cx))
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if this.ask_about_chats(false, window, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if let Some(id) = privacy_confirm_id {
                        cx.stop_propagation();
                        this.confirm_privacy_feature(id, false, cx);
                        return;
                    }
                    if this.open_dropdown.is_some() {
                        this.open_dropdown = None;
                        kr_ui::combo_box::popup::close_owned_dropdown(window, cx);
                        kr_ui::text_menu::close(window.window_handle().window_id(), cx);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if this.search_open {
                        this.search_open = false;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    cx.stop_propagation();
                    this.request_close(cx);
                    return;
                }
                forward_unhandled_root_key(host.as_ref(), event, text_focused, false, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .border_r(SETTINGS.border_width)
                    .border_color(style.border)
                    .child(nav_pane),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("settings-content-scroll")
                            .track_scroll(&self.scroll_handle)
                            .bg(style.background)
                            .size_full()
                            .overflow_y_scroll()
                            .px(page_pad)
                            .pt(SETTINGS.page_top_padding)
                            .pb(page_pad)
                            .child(content_column),
                    )
                    .children(section_fade),
            )
            .child(TitleStrip::new(frame, strip_left))
            .child(CaptionButtons::new(
                frame,
                FrameButtons::Close,
                style.foreground,
                move |_, cx| {
                    let _closed = close.update(cx, |this, cx| this.request_close(cx));
                },
            ))
            .when_some(privacy_confirm_overlay, ParentElement::child)
            .when_some(container_dialog_overlay, ParentElement::child)
            .when_some(workspace_dialog_overlay, ParentElement::child)
            .into_any_element();
        framed(frame, content, window, cx.theme())
    }
}
