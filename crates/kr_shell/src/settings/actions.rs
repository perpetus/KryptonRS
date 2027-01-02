//! Action dispatch, shortcut recording, and modal dialog helpers for
//! [`SettingsView`] (split behaviour-neutrally from `settings/mod.rs`).

use std::rc::Rc;

use gpui::{AnyElement, App, Context, Entity, Window};
use kr_core::{
    core::{
        color::Color,
        ids::{PrivacyFeatureId, ProfileId, SearchEngineId, SpaceId},
    },
    model::{
        appearance::AppearanceEdit,
        browser_settings::{BrowserSetting, SettingsAction},
        containers::{Container, ContainerEdit, ContainerIcon},
        local_models::{LocalModelCommand, LocalModelFlag, LocalModelKind},
        look::InterfaceLook,
        settings::{LayoutChoice, LayoutEdit, SettingsSection, ShortcutChord, ShortcutResult},
        space::Space,
        workspace_editor::WorkspaceEditKind,
    },
    presentation::settings::local_models::ModelStatus,
};

use super::{
    SettingsView,
    containers::{ContainerDialogCallbacks, ContainerDialogDraft, render_container_dialog},
    style::SettingsStyle,
    workspaces::{WorkspaceDialogCallbacks, render_workspace_dialog},
};

impl SettingsView {
    pub(super) fn select_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.shortcuts_ui.recording.is_some() {
            self.cancel_shortcut_recording(cx);
        }
        self.containers_ui.cancel_drag();
        self.containers_ui.close_dialog();
        self.cancel_space_drag(cx);
        self.workspace_dialog = None;
        self.open_dropdown = None;
        self.search_open = false;
        self.pane_open_compact = false;
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.select_settings_section(section, cx);
                });
            });
        }
        cx.notify();
    }

    pub(super) fn request_close(&self, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.close_settings(cx);
                });
            });
        }
    }

    pub(super) fn apply_appearance_edit(&self, edit: AppearanceEdit, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.edit_settings_appearance(edit, cx);
                });
            });
        }
    }

    pub(super) fn apply_layout_choice(&self, choice: LayoutChoice, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.select_settings_layout(choice, cx);
                });
            });
        }
    }

    pub(super) fn apply_layout_edit(&self, edit: LayoutEdit, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.edit_settings_layout(edit, cx);
                });
            });
        }
    }

    pub(super) fn apply_browser_setting(
        &self,
        setting: BrowserSetting,
        value: u32,
        cx: &mut Context<Self>,
    ) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.edit_browser_setting(setting, value, cx);
                });
            });
        }
    }

    pub(super) fn request_privacy_feature(
        &self,
        id: PrivacyFeatureId,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.request_privacy_feature(id, enabled, cx);
                });
            });
        }
    }

    pub(super) fn confirm_privacy_feature(
        &self,
        id: PrivacyFeatureId,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.confirm_privacy_feature(id, accepted, cx);
                });
            });
        }
    }

    pub(super) fn manage_privacy_feature(&self, id: PrivacyFeatureId, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.manage_privacy_feature(id, cx);
                });
            });
        }
    }

    pub(super) fn relaunch_for_privacy(&self, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.relaunch_for_privacy(cx);
                });
            });
        }
    }

    pub(super) fn cancel_shortcut_recording(&mut self, cx: &mut Context<Self>) {
        if self.shortcuts_ui.recording.take().is_some() {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.suspend_shortcuts(false, cx));
            cx.notify();
        }
    }

    pub(super) fn start_shortcut_recording(
        &mut self,
        command: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shortcuts_ui.recording == Some(command) {
            self.cancel_shortcut_recording(cx);
            return;
        }
        window.focus(&self.focus_handle, cx);
        let was_recording = self.shortcuts_ui.recording.replace(command).is_some();
        self.shortcuts_ui.clear_feedback(command);
        if !was_recording {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.suspend_shortcuts(true, cx));
        }
        cx.notify();
    }

    pub(super) fn apply_shortcut_chord(
        &mut self,
        command: u32,
        chord: ShortcutChord,
        replace_conflict: u32,
        cx: &mut Context<Self>,
    ) {
        self.cancel_shortcut_recording(cx);
        let browser = Rc::clone(&self.browser);
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            let result = browser.set_shortcut(command, chord, replace_conflict, cx);
            drop(weak.update(cx, |this, cx| {
                this.shortcuts_ui
                    .record_result(command, result, Some(chord), true);
                cx.notify();
            }));
        });
    }

    pub(super) fn unassign_shortcut(&mut self, command: u32, cx: &mut Context<Self>) {
        self.cancel_shortcut_recording(cx);
        let browser = Rc::clone(&self.browser);
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            let result = browser.unassign_shortcut(command, cx);
            drop(weak.update(cx, |this, cx| {
                this.shortcuts_ui
                    .record_result(command, result, None, false);
                cx.notify();
            }));
        });
    }

    pub(super) fn reset_shortcut(&mut self, command: u32, cx: &mut Context<Self>) {
        self.cancel_shortcut_recording(cx);
        let browser = Rc::clone(&self.browser);
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            let result = browser.reset_shortcut(command, cx);
            drop(weak.update(cx, |this, cx| {
                if command == 0 {
                    this.shortcuts_ui.reset_all_error = result != ShortcutResult::Ok;
                    if result == ShortcutResult::Ok {
                        this.shortcuts_ui.feedback.clear();
                    }
                } else {
                    this.shortcuts_ui
                        .record_result(command, result, None, false);
                }
                cx.notify();
            }));
        });
    }

    pub(super) fn open_workspace_editor(
        &mut self,
        existing: Option<Space>,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        let space = existing.unwrap_or_default();
        if !remove {
            let name = space.name.clone();
            let glyph = space.glyph.clone();
            self.workspace_name_input.update(cx, |input, cx| {
                input.set_value(name, cx);
            });
            self.workspace_glyph_input.update(cx, |input, cx| {
                input.set_value(glyph, cx);
            });
        }
        self.workspace_dialog = Some(super::workspaces::WorkspaceDialogDraft {
            space,
            remove,
            name_error: false,
        });
        cx.notify();
    }

    pub(super) fn submit_workspace_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(mut draft) = self.workspace_dialog.take() else {
            return;
        };
        if !draft.remove {
            let name = self.workspace_name_input.read(cx).value().trim().to_owned();
            if name.is_empty() {
                draft.name_error = true;
                self.workspace_dialog = Some(draft);
                cx.notify();
                return;
            }
            draft.space.name = name;
            self.workspace_glyph_input
                .read(cx)
                .value()
                .trim()
                .clone_into(&mut draft.space.glyph);
        }
        let kind = if draft.remove {
            WorkspaceEditKind::Remove
        } else {
            WorkspaceEditKind::Upsert
        };
        let space = draft.space;
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.edit_workspace(kind, &space, cx);
        });
        cx.notify();
    }

    /// Points a dropdown at a pack. A voice pack that is already here is in use
    /// from then on, without another button.
    pub(super) fn choose_local_model(
        &mut self,
        kind: LocalModelKind,
        id: u32,
        cx: &mut Context<Self>,
    ) {
        self.open_dropdown = None;
        match kind {
            LocalModelKind::Translation => self.model_choices.translation = Some(id),
            LocalModelKind::Voice => {
                self.model_choices.voice = Some(id);
                let ready = self.session.upgrade().is_some_and(|session| {
                    let session = session.read(cx);
                    session.store().local_models().rows.iter().any(|row| {
                        row.kind == kind
                            && row.id == id
                            && row.status() == ModelStatus::Downloaded
                            && row.flags.has(LocalModelFlag::CanSelect)
                    })
                });
                if ready {
                    self.manage_local_model(kind, id, LocalModelCommand::Select, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn manage_local_model(
        &self,
        kind: LocalModelKind,
        id: u32,
        command: LocalModelCommand,
        cx: &mut Context<Self>,
    ) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.manage_local_model(kind, id, command, cx);
                });
            });
        }
    }

    pub(super) fn open_container_editor(
        &mut self,
        profile: ProfileId,
        existing: Option<Container>,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        self.containers_ui.cancel_drag();
        let (id, name, icon, color) = if let Some(entry) = existing {
            (entry.id, entry.name, entry.icon, entry.color)
        } else {
            (
                String::new(),
                String::new(),
                ContainerIcon::Personal,
                Color::from_argb(0xFF, 0x37, 0xAD, 0xFF),
            )
        };
        if !remove {
            self.container_name_input.update(cx, |input, cx| {
                input.set_value(name, cx);
            });
        }
        self.containers_ui.dialog = Some(ContainerDialogDraft {
            profile,
            id,
            icon,
            color,
            remove,
            error: false,
        });
        cx.notify();
    }

    pub(super) fn submit_container_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.containers_ui.dialog.clone() else {
            return;
        };
        let name = self.container_name_input.read(cx).value().trim().to_owned();
        if !draft.remove && name.is_empty() {
            if let Some(active) = self.containers_ui.dialog.as_mut() {
                active.error = true;
            }
            cx.notify();
            return;
        }
        let kind = if draft.remove {
            ContainerEdit::Remove
        } else if draft.id.is_empty() {
            ContainerEdit::Create
        } else {
            ContainerEdit::Update
        };
        let container = Container {
            id: draft.id,
            name,
            icon: draft.icon,
            color: draft.color,
        };
        let profile = draft.profile;
        let browser = Rc::clone(&self.browser);
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            let result = browser.edit_container(profile, kind, &container, 0, cx);
            drop(weak.update(cx, |this, cx| {
                if result.is_ok() {
                    this.containers_ui.close_dialog();
                } else if let Some(active) = this.containers_ui.dialog.as_mut() {
                    active.error = true;
                }
                cx.notify();
            }));
        });
    }

    pub(super) fn move_container(
        &mut self,
        profile: ProfileId,
        container: Container,
        to_index: usize,
        cx: &mut Context<Self>,
    ) {
        self.containers_ui.cancel_drag();
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Err(err) =
                browser.edit_container(profile, ContainerEdit::Move, &container, to_index, cx)
            {
                log::warn!("settings: container move rejected: {err:?}");
            }
        });
        cx.notify();
    }

    pub(super) fn drop_container(&mut self, profile: ProfileId, cx: &mut Context<Self>) {
        let Some(dragging_id) = self.containers_ui.dragging_id.take() else {
            return;
        };
        let Some(target) = self.containers_ui.drop_index.take() else {
            cx.notify();
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            cx.notify();
            return;
        };
        let found = {
            let guard = session_entity.read(cx);
            guard
                .store()
                .containers()
                .catalog(profile)
                .and_then(|catalog| {
                    catalog
                        .entries
                        .iter()
                        .enumerate()
                        .find(|(_, e)| e.id == dragging_id)
                        .map(|(old_idx, entry)| (old_idx, entry.clone()))
                })
        };
        if let Some((old_idx, entry)) = found
            && target != old_idx
        {
            self.move_container(profile, entry, target, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn replace_shortcut_conflict(&mut self, command: u32, cx: &mut Context<Self>) {
        let Some(entry) = self.shortcuts_ui.feedback.get(&command).copied() else {
            return;
        };
        if entry.conflict_target == 0 {
            return;
        }
        let Some(proposed) = entry.proposed else {
            return;
        };
        self.apply_shortcut_chord(command, proposed, entry.conflict_target, cx);
    }

    pub(super) fn apply_switch_space(&self, space: SpaceId, cx: &mut Context<Self>) {
        crate::session::commands::request(
            &self.session,
            kr_core::command::UiCommand::Spaces(kr_core::command::spaces::SpaceAction::Select(
                space,
            )),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }

    pub(super) fn apply_search_engine(&self, engine: SearchEngineId, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.set_default_search_engine(engine, cx);
                });
            });
        }
    }

    pub(super) fn invoke_action(&self, action: SettingsAction, cx: &mut Context<Self>) {
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                session_entity.update(cx, |session, cx| {
                    session.invoke_settings_action(action, cx);
                });
            });
        }
    }

    pub(super) fn apply_sidebar_width(&self, width: f32, cx: &mut Context<Self>) {
        crate::session::commands::request(
            &self.session,
            kr_core::command::UiCommand::Layout(
                kr_core::command::layout::LayoutAction::ResizeSidebar(width),
            ),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }

    pub(super) fn apply_look(&self, look: InterfaceLook, cx: &mut Context<Self>) {
        if let Some(session) = self.session.upgrade() {
            session.update(cx, |session, cx| session.choose_look(look, cx));
        }
    }

    pub(super) fn apply_interface_font(&self, family: String, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        if let Some(session_entity) = self.session.upgrade() {
            cx.defer(move |cx| {
                let prefs = *session_entity.read(cx).store().settings().appearance();
                browser.set_appearance_prefs(prefs, Some(&family), cx);
            });
        }
    }

    pub(super) fn build_workspace_dialog(
        &self,
        view_entity: &Entity<Self>,
        style: SettingsStyle,
        cx: &App,
    ) -> Option<AnyElement> {
        let draft = self.workspace_dialog.as_ref()?;
        let on_submit = {
            let entity = view_entity.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.submit_workspace_dialog(cx);
                });
            })
        };
        let on_cancel = {
            let entity = view_entity.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.workspace_dialog = None;
                    cx.notify();
                });
            })
        };
        Some(render_workspace_dialog(
            draft,
            style,
            &WorkspaceDialogCallbacks {
                name_input: self.workspace_name_input.clone(),
                glyph_input: self.workspace_glyph_input.clone(),
                on_submit,
                on_cancel,
            },
            cx,
        ))
    }

    pub(super) fn build_container_dialog(
        &self,
        view_entity: &Entity<Self>,
        style: SettingsStyle,
        cx: &App,
    ) -> Option<AnyElement> {
        let draft = self.containers_ui.dialog.as_ref()?;
        let on_select_color = {
            let entity = view_entity.clone();
            Rc::new(move |color: Color, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    if let Some(active) = this.containers_ui.dialog.as_mut() {
                        active.color = color;
                        active.error = false;
                        cx.notify();
                    }
                });
            })
        };
        let on_select_icon = {
            let entity = view_entity.clone();
            Rc::new(move |icon: ContainerIcon, _: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    if let Some(active) = this.containers_ui.dialog.as_mut() {
                        active.icon = icon;
                        active.error = false;
                        cx.notify();
                    }
                });
            })
        };
        let on_submit = {
            let entity = view_entity.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.submit_container_dialog(cx);
                });
            })
        };
        let on_cancel = {
            let entity = view_entity.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                entity.update(cx, |this, cx| {
                    this.containers_ui.close_dialog();
                    cx.notify();
                });
            })
        };
        Some(render_container_dialog(
            draft,
            style,
            &ContainerDialogCallbacks {
                name_input: self.container_name_input.clone(),
                on_select_color,
                on_select_icon,
                on_submit,
                on_cancel,
            },
            cx,
        ))
    }
}
