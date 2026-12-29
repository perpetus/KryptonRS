//! Workspace and tab icon dialog hosted as an owned editor surface.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, SharedString, WeakEntity, Window, div,
};
use kr_core::{
    core::ids::{ProfileId, SpaceId},
    model::{space::SpaceProfileStatus, workspace_editor::WorkspaceEditKind},
    presentation::workspace_editor::present_workspace_editor,
    state::workspace_edit::prepare_workspace_edit,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ComboBox, ComboBoxItem, FocusStop, TextInput, TextInputVariant, Theme,
    tokens::{boost_editor::text_box as header, workspace::dialog},
};

use crate::{
    ShellHost, ShellSession,
    chrome::{
        content_dialog::{DialogLook, dialog_button, dialog_commands},
        text_box::text_box,
    },
    workspace::icon_picker::WorkspaceIconPicker,
};

#[derive(Clone, Copy)]
enum ProfileChoice {
    Existing(ProfileId),
    New,
}

/// What the dialog shows. Kept while it closes, when the request is gone.
#[derive(Default)]
struct Shown {
    icon_only: bool,
    can_remove: bool,
    space: Option<SpaceId>,
    profiles: Vec<(ProfileId, SharedString)>,
    profile_locked: bool,
    profile_ready: bool,
    container: Option<DefaultContainer>,
    can_edit_theme: bool,
}

/// The container that new tabs of the Space start in.
struct DefaultContainer {
    names: Vec<SharedString>,
    selected: usize,
    enabled: bool,
}

pub(super) struct WorkspaceDialog {
    shown: Shown,
    session: WeakEntity<ShellSession>,
    serial: u32,
    name: Entity<TextInput>,
    new_profile: Entity<TextInput>,
    glyph: Entity<WorkspaceIconPicker>,
    profile: Option<ProfileChoice>,
    container: Option<String>,
    show_error: bool,
}

impl WorkspaceDialog {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (serial, name, glyph, icon_only, profile) = session.upgrade().map_or_else(
            || (0, String::new(), String::new(), false, None),
            |shell| {
                let store = shell.read(cx).store();
                let editor = store.workspace_editor();
                let current = editor
                    .value
                    .id
                    .and_then(|id| store.workspaces().find_profile(id)?.profile)
                    .or_else(|| {
                        store
                            .workspaces()
                            .profile_choices()
                            .iter()
                            .find(|profile| profile.current)
                            .map(|profile| profile.id)
                    });
                (
                    editor.serial,
                    editor.value.name.clone(),
                    editor.value.glyph.clone(),
                    editor.icon_tab.is_some(),
                    current,
                )
            },
        );
        let entity = cx.weak_entity();
        let name = cx.new(move |cx| {
            let mut input = TextInput::new("workspace-dialog-name", t!("workspace-name"), cx);
            input.set_value(&name, cx);
            Self::prepare_field(&mut input, entity, cx);
            input
        });
        let entity = cx.weak_entity();
        let new_profile = cx.new(|cx| {
            let mut input = TextInput::new(
                "workspace-dialog-profile-name",
                t!("workspace-profile-name"),
                cx,
            );
            Self::prepare_field(&mut input, entity, cx);
            input
        });
        let glyph = cx.new(|cx| {
            let mut picker = WorkspaceIconPicker::new(
                "workspace-dialog-icon",
                session.clone(),
                host,
                true,
                icon_only,
                cx,
            );
            picker.set_value(&glyph, false, cx);
            picker
        });
        Self {
            shown: Shown::default(),
            session,
            serial,
            name,
            new_profile,
            glyph,
            profile: profile.map(ProfileChoice::Existing),
            container: None,
            show_error: false,
        }
    }

    /// Enter saves from either field, and Tab reaches both.
    fn prepare_field(input: &mut TextInput, dialog: WeakEntity<Self>, cx: &mut Context<TextInput>) {
        input.set_variant(TextInputVariant::Bare, cx);
        drop(input.focus_handle(cx).tab_stop(true));
        input.on_submit(move |_, _, cx| {
            let dialog = dialog.clone();
            cx.defer(move |cx| {
                drop(dialog.update(cx, |dialog, cx| {
                    dialog.submit(WorkspaceEditKind::Upsert, cx);
                }));
            });
        });
    }

    /// Starts on the name, or on the icon button when there is no name.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        let Some(shell) = self.session.upgrade() else {
            return;
        };
        let editor = shell.read(cx).store().workspace_editor();
        if !editor.open || editor.serial != self.serial {
            return;
        }
        if editor.icon_tab.is_some() {
            window.focus_next(cx);
        } else {
            self.name.focus_handle(cx).focus(window, cx);
        }
    }

    pub(super) fn close_child(&self, cx: &mut App) {
        self.glyph.update(cx, WorkspaceIconPicker::close);
    }

    fn submit(&mut self, kind: WorkspaceEditKind, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let store = session.store();
        let editor = store.workspace_editor();
        if !editor.open || editor.serial != self.serial || self.glyph.read(cx).owns_input() {
            return;
        }
        let glyph = self.glyph.read(cx).value();
        let callback = Rc::clone(session.browser());
        let tab = editor.icon_tab;
        if let Some(tab) = tab {
            if store.tabs().find(tab).is_none() || glyph.len() > 128 || glyph.contains('\0') {
                return;
            }
            let glyph = if kind == WorkspaceEditKind::Remove {
                String::new()
            } else {
                glyph.to_owned()
            };
            let serial = self.serial;
            cx.defer(move |cx| {
                if close(&entity, serial, cx) {
                    callback.set_tab_icon(tab, &glyph, cx);
                }
            });
            return;
        }
        let profile = match self.profile {
            Some(ProfileChoice::Existing(id)) => Some(id),
            Some(ProfileChoice::New) | None => None,
        };
        let new_profile = if matches!(self.profile, Some(ProfileChoice::New)) {
            self.new_profile.read(cx).value().trim()
        } else {
            ""
        };
        let current = editor
            .value
            .id
            .and_then(|id| store.workspaces().find_profile(id));
        let changed = kind == WorkspaceEditKind::Upsert
            && callback.can_set_space_profiles()
            && (!new_profile.is_empty()
                || profile.is_some_and(|id| {
                    current.map_or_else(
                        || {
                            store
                                .workspaces()
                                .profile_choices()
                                .iter()
                                .any(|choice| choice.id == id && !choice.current)
                        },
                        |existing| existing.profile != Some(id),
                    )
                }));
        let result = prepare_workspace_edit(
            kind,
            editor.value.id.map(|_| &editor.value),
            editor.can_remove,
            self.name.read(cx).value(),
            glyph,
            editor.value.color,
        );
        let Ok(value) = result else {
            self.show_error = true;
            cx.notify();
            return;
        };
        if kind == WorkspaceEditKind::Upsert
            && ((matches!(self.profile, Some(ProfileChoice::New))
                && (new_profile.is_empty()
                    || new_profile.len() > 128
                    || new_profile.contains('\0')))
                || (changed && current.is_some_and(|profile| profile.in_use)))
        {
            self.show_error = true;
            cx.notify();
            return;
        }
        let new_profile = new_profile.to_owned();
        let container = self.container.clone();
        let serial = self.serial;
        cx.defer(move |cx| {
            if !close(&entity, serial, cx) {
                return;
            }
            if changed && value.id.is_none() {
                callback.create_space(&value, profile, &new_profile, cx);
            } else {
                callback.edit_workspace(kind, &value, cx);
                if let Some(space) = value.id
                    && kind == WorkspaceEditKind::Upsert
                {
                    if changed {
                        callback.set_space_profile(space, profile, &new_profile, cx);
                    } else if let (Some(profile), Some(container)) = (profile, container) {
                        drop(callback.set_space_default_container(space, profile, &container, cx));
                    }
                }
            }
        });
    }

    fn button(
        id: &'static str,
        label: SharedString,
        primary: bool,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> FocusStop {
        let theme = cx.theme();
        FocusStop::new(
            dialog_button(id, label, primary, true, theme)
                .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx))),
            theme.resolve_radius(theme.radii.button),
        )
    }

    /// Reads what to show, unless the dialog is closing.
    fn refresh(&mut self, session: &ShellSession) {
        let store = session.store();
        let editor = store.workspace_editor();
        if !editor.open || editor.serial != self.serial {
            return;
        }
        let vm =
            present_workspace_editor(editor, store.workspaces(), Some(store.containers())).details;
        let container = vm.id.filter(|_| vm.icon_tab.is_none()).and_then(|space| {
            let containers = store.containers();
            let profile = vm.profile.or(containers.primary_profile)?;
            let catalog = containers.catalog(profile)?;
            let chosen = self
                .container
                .as_deref()
                .or_else(|| containers.default_id(space, profile));
            let selected = chosen
                .and_then(|id| catalog.entries.iter().position(|entry| entry.id == id))
                .map_or(0, |index| index + 1);
            let profile_kept = match self.profile {
                Some(ProfileChoice::Existing(id)) => id == profile,
                Some(ProfileChoice::New) => false,
                None => true,
            };
            Some(DefaultContainer {
                names: std::iter::once(t!("containers-container-none"))
                    .chain(
                        catalog
                            .entries
                            .iter()
                            .map(|entry| SharedString::from(entry.name.clone())),
                    )
                    .collect(),
                selected,
                enabled: catalog.available && profile_kept,
            })
        });
        self.shown = Shown {
            icon_only: vm.icon_tab.is_some(),
            can_remove: vm.can_remove,
            space: vm.id,
            profiles: vm
                .profiles
                .iter()
                .map(|choice| (choice.id, SharedString::from(choice.name.clone())))
                .collect(),
            profile_locked: vm.profile_locked,
            profile_ready: vm.profile_status == SpaceProfileStatus::Ready,
            container,
            can_edit_theme: session.browser().can_edit_workspace_theme(),
        };
    }

    fn choose_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        self.profile = if index == self.shown.profiles.len() {
            Some(ProfileChoice::New)
        } else {
            self.shown
                .profiles
                .get(index)
                .map(|(id, _)| ProfileChoice::Existing(*id))
        };
        self.container = None;
        cx.notify();
    }

    fn choose_container(&mut self, index: usize, cx: &mut Context<Self>) {
        self.container = match index.checked_sub(1) {
            None => Some(String::new()),
            Some(entry) => self.session.upgrade().and_then(|shell| {
                let store = shell.read(cx).store();
                let containers = store.containers();
                let space = self.shown.space?;
                let profile = store
                    .workspaces()
                    .find_profile(space)
                    .and_then(|space| space.profile)
                    .or(containers.primary_profile)?;
                let entry = containers.catalog(profile)?.entries.get(entry)?;
                Some(entry.id.clone())
            }),
        };
        cx.notify();
    }

    fn profile_fields(&self, theme: &Theme, cx: &Context<Self>) -> Vec<AnyElement> {
        if self.shown.profiles.is_empty() {
            return Vec::new();
        }
        let items = self
            .shown
            .profiles
            .iter()
            .map(|(_, name)| ComboBoxItem::option(name.clone()))
            .chain(std::iter::once(ComboBoxItem::option(t!(
                "workspace-new-profile"
            ))))
            .collect();
        let selected = self.profile.and_then(|select| match select {
            ProfileChoice::Existing(id) => {
                self.shown.profiles.iter().position(|(row, _)| *row == id)
            }
            ProfileChoice::New => Some(self.shown.profiles.len()),
        });
        let weak = cx.weak_entity();
        let mut fields = vec![Self::label(
            t!("workspace-profile"),
            ComboBox::new("workspace-dialog-profile", t!("workspace-profile"), items)
                .selected(selected)
                .enabled(!self.shown.profile_locked)
                .on_select(move |index, _, cx| {
                    drop(weak.update(cx, |dialog, cx| dialog.choose_profile(index, cx)));
                }),
        )];
        if matches!(self.profile, Some(ProfileChoice::New)) {
            fields.push(text_box(
                &self.new_profile,
                Some(t!("workspace-profile-name")),
                None,
                theme,
            ));
        }
        if self.shown.profile_locked || !self.shown.profile_ready {
            let note = if self.shown.profile_ready {
                t!("workspace-profile-locked")
            } else {
                t!("workspace-profile-unavailable")
            };
            fields.push(div().child(note).into_any_element());
        }
        fields
    }

    fn space_fields(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut fields = Vec::new();
        if let Some(container) = &self.shown.container {
            let weak = cx.weak_entity();
            let items = container
                .names
                .iter()
                .map(|name| ComboBoxItem::option(name.clone()))
                .collect();
            fields.push(Self::label(
                t!("containers-container-default"),
                ComboBox::new(
                    "workspace-dialog-container",
                    t!("containers-container-default"),
                    items,
                )
                .selected(Some(container.selected))
                .enabled(container.enabled)
                .on_select(move |index, _, cx| {
                    drop(weak.update(cx, |dialog, cx| dialog.choose_container(index, cx)));
                }),
            ));
        }
        if let Some(space) = self.shown.space
            && !self.shown.icon_only
            && self.shown.can_edit_theme
        {
            let theme_button = Self::button(
                "workspace-dialog-theme",
                t!("space-creation-theme"),
                false,
                move |dialog, cx| {
                    let shell = dialog.session.clone();
                    let serial = dialog.serial;
                    cx.defer(move |cx| {
                        drop(shell.update(cx, |session, cx| {
                            if session.store().workspace_editor().serial == serial {
                                drop(session.show_theme_editor(Some(space), cx));
                            }
                        }));
                    });
                },
                cx,
            );
            fields.push(div().flex().child(theme_button).into_any_element());
        }
        fields
    }

    fn commands(&self, cx: &Context<Self>) -> impl IntoElement {
        let remove = self.shown.can_remove.then(|| {
            let label = if self.shown.icon_only {
                t!("tabs-reset-tab-icon")
            } else {
                t!("workspace-delete")
            };
            Self::button(
                "workspace-dialog-delete",
                label,
                false,
                |this, cx| this.submit(WorkspaceEditKind::Remove, cx),
                cx,
            )
        });
        dialog_commands()
            .child(Self::button(
                "workspace-dialog-save",
                t!("workspace-save"),
                true,
                |this, cx| this.submit(WorkspaceEditKind::Upsert, cx),
                cx,
            ))
            .children(remove)
            .child(Self::button(
                "workspace-dialog-cancel",
                t!("workspace-cancel"),
                false,
                |this, cx| {
                    let session = this.session.clone();
                    let serial = this.serial;
                    cx.defer(move |cx| {
                        if let Some(entity) = session.upgrade() {
                            let _ = close(&entity, serial, cx);
                        }
                    });
                },
                cx,
            ))
    }

    fn label(label: SharedString, field: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(header::HEADER_GAP)
            .child(div().text_size(header::HEADER_SIZE).child(label))
            .child(field)
            .into_any_element()
    }
}

fn close(entity: &Entity<ShellSession>, serial: u32, cx: &mut App) -> bool {
    entity.update(cx, |session, cx| {
        let editor = session.store().workspace_editor();
        if !editor.open || editor.serial != serial {
            return false;
        }
        // The owned popup returns activation before hiding. The dialog's
        // callbacks run after this lease and never explicitly focus the page.
        session.dismiss_workspace_editor_from_view(false, cx);
        true
    })
}

impl Render for WorkspaceDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(entity) = self.session.upgrade() {
            self.refresh(entity.read(cx));
        }
        let theme = cx.theme();
        let title = if self.shown.icon_only {
            t!("tab-preview-tab-icon-editor")
        } else {
            t!("workspace-editor")
        };
        let viewport = window.viewport_size();
        let look = DialogLook::new(theme).with_base(theme.palette.overlay);
        let name = (!self.shown.icon_only)
            .then(|| text_box(&self.name, Some(t!("workspace-name")), None, theme));
        let fields = div()
            .flex()
            .flex_col()
            .gap(theme.spacing.section_gap)
            .children(name)
            .child(self.glyph.clone())
            .children(self.profile_fields(theme, cx))
            .children(self.space_fields(cx))
            .when(self.show_error, |fields| {
                fields.child(t!("workspace-name-required"))
            });
        // As wide as its content asks for, within the platform's limits.
        look.card(viewport, theme)
            .id("workspace-dialog")
            .role(gpui::Role::Dialog)
            .aria_label(title.clone())
            .min_w(dialog::MIN_WIDTH.min(viewport.width))
            .max_w(dialog::MAX_WIDTH.min(viewport.width))
            .child(look.body("workspace-dialog-fields", title).child(fields))
            .child(self.commands(cx))
    }
}
