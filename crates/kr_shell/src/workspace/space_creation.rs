//! Inline sidebar Space creation drawer (`sidebar_space_creation.hpp`,
//! `sidebar_space_creation.cpp`, `SPACE_CREATION`).
//!
//! Renders inside `SidebarChrome` when `Store::workspace_editor().sidebar_creation`
//! is active, replacing the tab strip and workspace switcher while keeping the
//! footer buttons disabled (`sidebar_chrome.cpp:26-50`).

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, CursorStyle, Entity, FocusHandle,
    Focusable as _, FontWeight, KeyDownEvent, Pixels, Render, Rgba, Role, SharedString,
    Subscription, WeakEntity, Window, canvas, div, px,
};
use kr_core::{
    core::{
        color::Color,
        geometry::Rect,
        ids::{ProfileId, SpaceId},
    },
    model::{space::Space, workspace_editor::WorkspaceEditKind},
    presentation::workspace_editor::present_workspace_editor,
    state::workspace_edit::prepare_workspace_edit,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, FocusStop, TextInput, TextInputPolicy, TextInputVariant,
    tokens::workspace::{SPACE_COLORS, SPACE_CREATION},
};

use crate::{
    Browser, ShellSession,
    chrome::{
        backdrop::{core_color_to_rgba, rgba_to_core_color},
        keyboard::SurfaceEdges,
    },
    host::ShellHost,
};

use super::{
    choice::SidebarCreationChoice,
    creation_motion::{self, FormMotion, FormRows, Row},
    icon_picker::WorkspaceIconPicker,
    popup::{AnchoredCardPopup, FlyoutGeometry, FlyoutWindowController},
};

const ACCENT_SWATCH_SIZE: f32 = 28.0;
const ACCENT_SWATCH_GAP: f32 = 8.0;

/// Sidebar entity owning the Space creation form and its child popups.
pub(crate) struct SidebarSpaceCreation {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    name_input: Entity<TextInput>,
    new_profile_input: Entity<TextInput>,
    glyph: Entity<WorkspaceIconPicker>,
    profile_choice: Entity<SidebarCreationChoice>,
    container_choice: Entity<SidebarCreationChoice>,
    theme_button_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    accent_flyout: FlyoutWindowController,
    profile_ids: Vec<ProfileId>,
    profile_names: Vec<String>,
    container_profile: Option<ProfileId>,
    container_ids: Vec<String>,
    container_names: Vec<String>,
    profiles_shown: bool,
    container_supported: bool,
    container_available: bool,
    primary_profile: Option<ProfileId>,
    draft: Option<SpaceId>,
    serial: u32,
    accent: Color,
    open: bool,
    closing: bool,
    waiting_for_popups: bool,
    create_on_close: bool,
    close_interaction: u64,
    pending_initial_focus: bool,
    edges: SurfaceEdges,
    error_visible: bool,
    exit_serial: u64,
    motion: Option<FormMotion>,
    /// The window whose field has, or had, the keyboard.
    typing_window: Option<AnyWindowHandle>,
    _motion_policy: Subscription,
}

impl SidebarSpaceCreation {
    #[must_use]
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak_name = cx.weak_entity();
        let name_input = cx.new(|cx| {
            let mut input = TextInput::new("space-creation-name", t!("space-creation-name"), cx);
            input.set_placeholder(t!("space-creation-name"), cx);
            input.set_variant(TextInputVariant::Bare, cx);
            // `sidebar_space_creation.cpp:205 -> StyleBareInput`: spell check & prediction off.
            input.set_policy(TextInputPolicy::search_or_command(), cx);
            // The field is still being updated when it reports Enter or Escape,
            // and closing the form reads its text.
            let submitted = weak_name.clone();
            input.on_submit(move |_, window, cx| {
                let form = submitted.clone();
                window.defer(cx, move |window, cx| {
                    drop(form.update(cx, |this, cx| {
                        if this.can_submit(cx) && !this.popup_owns_input(cx) {
                            this.request_close(true, window, cx);
                        }
                    }));
                });
            });
            let cancelled = weak_name.clone();
            input.on_cancel(move |_, window, cx| {
                let form = cancelled.clone();
                window.defer(cx, move |window, cx| {
                    drop(form.update(cx, |this, cx| {
                        if !this.popup_owns_input(cx) {
                            this.request_close(false, window, cx);
                        }
                    }));
                });
            });
            input.on_change(move |_, _, cx| {
                if let Some(entity) = weak_name.upgrade() {
                    cx.defer(move |cx| {
                        entity.update(cx, |this, cx| {
                            this.error_visible = false;
                            cx.notify();
                        });
                    });
                }
            });
            input
        });

        let weak_profile_name = cx.weak_entity();
        let new_profile_input = cx.new(|cx| {
            let mut input = TextInput::new(
                "space-creation-profile-name",
                t!("workspace-profile-name"),
                cx,
            );
            input.set_placeholder(t!("workspace-profile-name"), cx);
            input.set_variant(TextInputVariant::Bare, cx);
            input.set_policy(TextInputPolicy::default(), cx);
            input.on_change(move |_, _, cx| {
                if let Some(entity) = weak_profile_name.upgrade() {
                    cx.defer(move |cx| {
                        entity.update(cx, |this, cx| {
                            this.error_visible = false;
                            cx.notify();
                        });
                    });
                }
            });
            input
        });

        let glyph = cx.new(|cx| {
            let mut picker = WorkspaceIconPicker::new(
                "space-creation-glyph",
                session.clone(),
                Rc::clone(&host),
                true,
                false,
                cx,
            );
            picker.set_compact_button(
                SPACE_CREATION.icon_button_size,
                SPACE_CREATION.icon_button_height,
                true,
                SPACE_CREATION.icon_size,
                cx,
            );
            picker
        });
        let weak_glyph_parent = cx.weak_entity();
        glyph.update(cx, |picker, _| {
            let weak_close = weak_glyph_parent.clone();
            picker.set_on_close(move |cx| {
                // The picker is still being updated here, and the form reads it.
                let form = weak_close.clone();
                cx.defer(move |cx| drop(form.update(cx, Self::on_child_popup_closed)));
            });
            let weak_sel = weak_glyph_parent.clone();
            picker.set_on_selection_changed(move |_, cx| {
                drop(weak_sel.update(cx, |_, cx| cx.notify()));
            });
        });

        let weak_profile_entity = cx.weak_entity();
        let profile_choice = cx.new(|_| {
            SidebarCreationChoice::new("space-profile", session.clone(), Rc::clone(&host))
        });
        profile_choice.update(cx, |choice, _| {
            let weak_sel = weak_profile_entity.clone();
            choice.set_on_select(move |_, cx| {
                drop(weak_sel.update(cx, Self::on_profile_selected));
            });
            let weak_close = weak_profile_entity;
            choice.set_on_close(move |cx| {
                drop(weak_close.update(cx, Self::on_child_popup_closed));
            });
        });

        let container_choice = cx.new(|_| {
            SidebarCreationChoice::new("space-container", session.clone(), Rc::clone(&host))
        });
        let weak_container_entity = cx.weak_entity();
        container_choice.update(cx, |choice, _| {
            let weak_close = weak_container_entity;
            choice.set_on_close(move |cx| {
                drop(weak_close.update(cx, Self::on_child_popup_closed));
            });
        });

        for field in [&name_input, &new_profile_input] {
            drop(field.read(cx).focus_handle(cx).tab_stop(true));
        }

        Self {
            session: session.clone(),
            browser,
            name_input,
            new_profile_input,
            glyph,
            profile_choice,
            container_choice,
            theme_button_bounds: Rc::new(Cell::new(None)),
            accent_flyout: FlyoutWindowController::new(session, host),
            profile_ids: Vec::new(),
            profile_names: Vec::new(),
            container_profile: None,
            container_ids: Vec::new(),
            container_names: Vec::new(),
            profiles_shown: false,
            container_supported: false,
            container_available: false,
            primary_profile: None,
            draft: None,
            serial: 0,
            accent: Color::default(),
            open: false,
            closing: false,
            waiting_for_popups: false,
            create_on_close: false,
            close_interaction: 0,
            pending_initial_focus: false,
            edges: SurfaceEdges::new(cx),
            error_visible: false,
            exit_serial: 0,
            motion: None,
            typing_window: None,
            _motion_policy: cx.observe_global::<kr_ui::Theme>(|this, cx| {
                if !cx.theme().animations_enabled(cx) && this.motion.take().is_some() {
                    if this.closing {
                        this.exit_serial = this.exit_serial.wrapping_add(1);
                        this.finish_close(cx);
                    }
                    cx.notify();
                }
            }),
        }
    }

    /// Puts the keyboard in one of the form's fields.
    ///
    /// The sidebar is a child window, which never counts as the active window,
    /// so its fields get no focus events. Each way into a field claims the
    /// keyboard itself.
    fn type_in(&mut self, field: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open || self.closing {
            return;
        }
        field.focus(window, cx);
        self.typing_window = Some(window.window_handle());
        self.claim_keyboard(cx);
    }

    fn claim_keyboard(&self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let serial = self.serial;
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| {
                session.claim_space_creation_text(serial, cx);
            }));
        });
    }

    fn typing(&self, window: &Window, cx: &App) -> bool {
        self.name_input.focus_handle(cx).is_focused(window)
            || self.new_profile_input.focus_handle(cx).is_focused(window)
    }

    /// Returns the keyboard to the field that had it before one of the form's
    /// own popups opened.
    fn resume_typing(&self, cx: &mut Context<Self>) {
        let Some(handle) = self.typing_window else {
            return;
        };
        let form = cx.weak_entity();
        cx.defer(move |cx| {
            drop(handle.update(cx, |_, window, cx| {
                drop(form.update(cx, |form, cx| {
                    // A press outside the form may have taken the keyboard since.
                    let typing = form.typing_window.is_some() && form.typing(window, cx);
                    if form.open && !form.closing && typing {
                        form.claim_keyboard(cx);
                    }
                }));
            }));
        });
    }

    /// Takes the caret out of the form after the page took the keyboard.
    pub(crate) fn leave_typing(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.typing_window.take() else {
            return;
        };
        let form = cx.weak_entity();
        cx.defer(move |cx| {
            drop(handle.update(cx, |_, window, cx| {
                if form
                    .upgrade()
                    .is_some_and(|form| form.read(cx).typing(window, cx))
                {
                    window.blur(cx);
                }
            }));
        });
    }

    fn release_keyboard(&mut self, cx: &mut Context<Self>) {
        self.typing_window = None;
        if let Some(session) = self.session.upgrade() {
            session.update(cx, ShellSession::release_space_creation_text);
        }
    }

    #[must_use]
    pub(crate) fn owns_input(&self, cx: &App) -> bool {
        self.open || self.closing || self.popup_owns_input(cx)
    }

    #[must_use]
    pub(crate) fn popup_owns_input(&self, cx: &App) -> bool {
        self.profile_choice.read(cx).owns_input()
            || self.container_choice.read(cx).owns_input()
            || self.glyph.read(cx).owns_input()
            || self.accent_flyout.is_open()
            || self.session.upgrade().is_some_and(|session| {
                self.draft.is_some()
                    && session
                        .read(cx)
                        .store()
                        .theme_editor()
                        .is_some_and(|editor| editor.space == self.draft)
            })
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.accent_flyout.destroy(cx);
        self.glyph.update(cx, |g, cx| g.destroy(cx));
        self.profile_choice.update(cx, |c, cx| c.destroy(cx));
        self.container_choice.update(cx, |c, cx| c.destroy(cx));
    }

    pub(crate) fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.interrupt(cx);
            return;
        };

        let snapshot = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let vm = present_workspace_editor(
                store.workspace_editor(),
                store.workspaces(),
                Some(store.containers()),
            );
            vm.details.sidebar_creation.map(|sc| {
                let profiles: Vec<(ProfileId, String, bool)> = vm
                    .details
                    .profiles
                    .iter()
                    .map(|p| (p.id, p.name.clone(), p.current))
                    .collect();
                let selected_profile_id = vm
                    .details
                    .profile
                    .or_else(|| vm.containers.and_then(|c| c.primary_profile));
                let active_profile = self.resolve_selected_profile(
                    vm.details.id.is_none() && !profiles.is_empty(),
                    vm.details.profile,
                    &profiles,
                    vm.containers.and_then(|c| c.primary_profile),
                );
                let catalog_entries = active_profile
                    .and_then(|pid| vm.containers.and_then(|c| c.catalog(pid)))
                    .filter(|c| c.available)
                    .map(|c| {
                        c.entries
                            .iter()
                            .map(|e| (e.id.clone(), e.name.clone()))
                            .collect::<Vec<_>>()
                    });
                (
                    sc,
                    vm.details.serial,
                    vm.details.id,
                    vm.details.name.to_owned(),
                    vm.details.glyph.to_owned(),
                    vm.details.profile_locked,
                    profiles,
                    selected_profile_id,
                    vm.containers.is_some(),
                    catalog_entries,
                )
            })
        };

        let Some((
            creation_vm,
            serial,
            draft,
            name,
            glyph_value,
            profile_locked,
            profiles,
            primary_profile,
            container_supported,
            catalog_entries,
        )) = snapshot
        else {
            self.interrupt(cx);
            return;
        };

        let opening = !self.open || self.serial != serial;
        if opening {
            self.interrupt(cx);
            self.serial = serial;
            self.draft = draft;
            self.open = true;
            self.closing = false;
            self.waiting_for_popups = false;
            self.create_on_close = false;
            self.error_visible = false;
            self.pending_initial_focus = true;
            self.profile_ids.clear();
            self.profile_names.clear();
            self.container_profile = None;
            self.container_ids.clear();
            self.container_names.clear();
            self.name_input.update(cx, |input, cx| {
                input.set_value(if draft.is_some() { "" } else { &name }, cx);
            });
            self.glyph.update(cx, |picker, cx| {
                picker.set_value(if draft.is_some() { "" } else { &glyph_value }, false, cx);
            });
            self.new_profile_input.update(cx, |input, cx| {
                input.set_value("", cx);
            });
        }

        self.primary_profile = primary_profile;
        self.container_supported = container_supported;
        self.accent = creation_vm.accent;
        self.sync_profiles(&profiles, primary_profile, profile_locked, cx);
        self.sync_containers(catalog_entries.as_deref(), cx);
        if opening && cx.theme().animations_enabled(cx) {
            self.motion = Some(FormMotion::new(self.motion_rows(), false, cx.theme()));
        }
        cx.notify();
    }

    fn resolve_selected_profile(
        &self,
        profiles_shown: bool,
        vm_profile: Option<ProfileId>,
        profiles: &[(ProfileId, String, bool)],
        fallback: Option<ProfileId>,
    ) -> Option<ProfileId> {
        if !profiles_shown {
            return vm_profile.or(fallback);
        }
        if !self.profile_ids.is_empty() {
            return self
                .profile_ids
                .first()
                .copied()
                .or(vm_profile)
                .or(fallback);
        }
        vm_profile
            .or_else(|| profiles.iter().find(|p| p.2).map(|p| p.0))
            .or(fallback)
    }

    fn sync_profiles(
        &mut self,
        profiles: &[(ProfileId, String, bool)],
        vm_profile: Option<ProfileId>,
        profile_locked: bool,
        cx: &mut Context<Self>,
    ) {
        self.profiles_shown = self.draft.is_none() && !profiles.is_empty();
        if self.draft.is_some() {
            return;
        }
        let closing = self.closing;
        self.profile_choice.update(cx, |c, cx| {
            c.set_label(t!("workspace-profile"), cx);
            c.set_enabled(!closing && !profile_locked, cx);
        });
        if self.profile_choice.read(cx).owns_input() {
            return;
        }
        let unchanged = self.profile_ids.len() == profiles.len()
            && self
                .profile_ids
                .iter()
                .zip(profiles.iter())
                .all(|(a, b)| *a == b.0)
            && self
                .profile_names
                .iter()
                .zip(profiles.iter())
                .all(|(a, b)| *a == b.1);
        if unchanged {
            return;
        }

        let prev_sel = self.profile_choice.read(cx).selected_index();
        let make_new = prev_sel.is_some_and(|i| i == self.profile_ids.len());
        let selected_id = prev_sel
            .and_then(|i| self.profile_ids.get(i).copied())
            .or(vm_profile);

        self.profile_ids.clear();
        self.profile_names.clear();
        let mut labels = Vec::with_capacity(profiles.len() + 1);
        let mut match_idx = None;
        let mut current_idx = None;
        for (idx, (id, name, current)) in profiles.iter().enumerate() {
            if *current {
                current_idx = Some(idx);
            }
            if selected_id == Some(*id) {
                match_idx = Some(idx);
            }
            self.profile_ids.push(*id);
            self.profile_names.push(name.clone());
            labels.push(SharedString::from(name.clone()));
        }
        if self.profiles_shown {
            labels.push(t!("workspace-new-profile"));
        }
        let chosen = if make_new && self.profiles_shown {
            Some(self.profile_ids.len())
        } else {
            match_idx.or(current_idx)
        };
        self.profile_choice.update(cx, |c, cx| {
            c.replace(labels, chosen, cx);
        });
    }

    fn sync_containers(&mut self, entries: Option<&[(String, String)]>, cx: &mut Context<Self>) {
        let profile = self.selected_profile(cx);
        let available = entries.is_some();
        self.container_available = available;
        let label = if self.draft.is_some() {
            t!("workspace-profile")
        } else {
            t!("containers-container-default")
        };
        self.container_choice.update(cx, |c, cx| {
            c.set_label(label, cx);
            c.set_enabled(available && !self.closing, cx);
        });
        if self.container_choice.read(cx).owns_input() {
            return;
        }
        let Some(entries) = entries else {
            return;
        };
        let unchanged = self.container_profile == profile
            && self.container_ids.len() == entries.len() + 1
            && self
                .container_ids
                .iter()
                .skip(1)
                .zip(entries.iter())
                .all(|(a, b)| a == &b.0)
            && self
                .container_names
                .iter()
                .skip(1)
                .zip(entries.iter())
                .all(|(a, b)| a == &b.1);
        if unchanged {
            return;
        }

        let prev_selected = if self.container_profile == profile {
            self.selected_container(cx).to_owned()
        } else {
            String::new()
        };
        self.container_profile = profile;
        self.container_ids.clear();
        self.container_names.clear();
        let default_label = t!("space-creation-default");
        self.container_ids.push(String::new());
        self.container_names.push(default_label.to_string());
        let mut labels = Vec::with_capacity(entries.len() + 1);
        labels.push(default_label);
        let mut index = 0usize;
        for (id, name) in entries {
            if id == &prev_selected {
                index = self.container_ids.len();
            }
            self.container_ids.push(id.clone());
            self.container_names.push(name.clone());
            labels.push(SharedString::from(name.clone()));
        }
        self.container_choice.update(cx, |c, cx| {
            c.replace(labels, Some(index), cx);
        });
    }

    fn creating_profile(&self, cx: &App) -> bool {
        self.profiles_shown
            && self.profile_choice.read(cx).selected_index() == Some(self.profile_ids.len())
    }

    fn selected_profile(&self, cx: &App) -> Option<ProfileId> {
        if !self.profiles_shown {
            return self.primary_profile;
        }
        self.profile_choice
            .read(cx)
            .selected_index()
            .and_then(|idx| self.profile_ids.get(idx).copied())
    }

    fn selected_container(&self, cx: &App) -> &str {
        self.container_choice
            .read(cx)
            .selected_index()
            .filter(|&i| i > 0)
            .and_then(|i| self.container_ids.get(i))
            .map_or("", String::as_str)
    }

    fn can_submit(&self, cx: &App) -> bool {
        let has_name = !self
            .name_input
            .read(cx)
            .value()
            .trim_matches([' ', '\t', '\r', '\n'])
            .is_empty();
        let profile_ok =
            !self.profiles_shown || self.profile_choice.read(cx).selected_index().is_some();
        let make_profile = self.creating_profile(cx);
        let new_profile_ok = !make_profile
            || !self
                .new_profile_input
                .read(cx)
                .value()
                .trim_matches([' ', '\t', '\r', '\n'])
                .is_empty();
        self.open && !self.closing && has_name && profile_ok && new_profile_ok
    }

    fn on_profile_selected(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let profile = self.selected_profile(cx);
        self.container_choice.update(cx, |c, cx| {
            c.select(Some(0), cx);
            c.set_enabled(false, cx);
        });
        if let Some(pid) = profile
            && self.container_supported
        {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.request_container_catalog(pid, cx));
        }
        cx.notify();
    }

    fn on_child_popup_closed(&mut self, cx: &mut Context<Self>) {
        self.try_finish_close(cx);
        self.resume_typing(cx);
        cx.notify();
    }

    fn close_popups(&self, cx: &mut Context<Self>) {
        self.glyph.update(cx, WorkspaceIconPicker::close);
        self.container_choice
            .update(cx, SidebarCreationChoice::close);
        self.profile_choice.update(cx, SidebarCreationChoice::close);
        self.accent_flyout.hide(cx);
    }

    fn open_accent_picker(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.open || self.closing || self.accent_flyout.is_open() {
            return;
        }
        if let Some(draft) = self.draft {
            let session = self.session.clone();
            let serial = self.serial;
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| {
                    let editor = session.store().workspace_editor();
                    if editor.open && editor.serial == serial && editor.value.id == Some(draft) {
                        drop(session.show_theme_editor(Some(draft), cx));
                    }
                }));
            });
            return;
        }
        let Some(bounds) = self.theme_button_bounds.get() else {
            return;
        };
        let theme = cx.theme().clone();
        let swatch_count = SPACE_COLORS.len() as f32;
        let pad = f32::from(theme.sizes.menu.padding) * 2.0
            + f32::from(theme.sizes.menu.border_width) * 2.0
            + 16.0;
        let card_w = swatch_count * ACCENT_SWATCH_SIZE
            + (swatch_count - 1.0).max(0.0) * ACCENT_SWATCH_GAP
            + pad;
        let card_h = ACCENT_SWATCH_SIZE + pad;
        let radius = f32::from(theme.resolve_radius(theme.sizes.menu.radius));
        let border_w = f32::from(theme.sizes.menu.border_width);
        let geometry = FlyoutGeometry::compute(card_w, card_h, radius, border_w, window, cx);

        let weak_self = cx.weak_entity();
        let builder: super::popup::FlyoutContentBuilder =
            Rc::new(move |_window, popup_cx: &mut Context<AnchoredCardPopup>| {
                let Some(creation) = weak_self.upgrade() else {
                    return div().into_any_element();
                };
                render_accent_picker_content(&creation, popup_cx)
            });

        let weak_dismiss = cx.weak_entity();
        let on_dismiss: super::popup::FlyoutDismissCallback = Rc::new(move |cx| {
            drop(weak_dismiss.update(cx, |this, cx| {
                this.accent_flyout.hide(cx);
                this.try_finish_close(cx);
                this.resume_typing(cx);
                cx.notify();
            }));
        });

        let anchor_rect = Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        };
        self.accent_flyout.open(
            window.window_handle(),
            anchor_rect,
            false,
            geometry,
            builder,
            on_dismiss,
            None,
            cx,
        );
        cx.notify();
    }

    const fn motion_rows(&self) -> FormRows {
        FormRows {
            profile: self.profiles_shown,
            container: self.container_available,
            error: self.error_visible,
        }
    }

    fn request_close(&mut self, create: bool, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.open
            || self.closing
            || (create && (!self.can_submit(cx) || self.popup_owns_input(cx)))
        {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };

        let name = self.name_input.read(cx).value().to_owned();
        let glyph = self.glyph.read(cx).value().to_owned();

        if create && let Some(draft) = self.draft {
            let valid = prepare_workspace_edit(
                WorkspaceEditKind::Upsert,
                None,
                false,
                &name,
                &glyph,
                self.accent,
            );
            let Ok(space_value) = valid else {
                self.error_visible = true;
                cx.notify();
                return;
            };
            let container = self.selected_container(cx).to_owned();
            let profile = self.selected_profile(cx);
            let browser = Rc::clone(&self.browser);
            let serial = self.serial;
            self.closing = true;
            self.motion = None;
            self.close_popups(cx);
            self.release_keyboard(cx);
            let weak_creation = cx.weak_entity();
            cx.defer(move |cx| {
                if let Some(pid) = profile
                    && let Err(err) =
                        browser.set_space_default_container(draft, pid, &container, cx)
                {
                    log::warn!("workspace: set_space_default_container failed: {err:?}");
                }
                let committed = Space {
                    id: Some(draft),
                    ..space_value
                };
                browser.edit_workspace(WorkspaceEditKind::Upsert, &committed, cx);
                if browser.finish_space_draft(draft, true, cx) {
                    session_entity.update(cx, |s, cx| s.finish_sidebar_draft(serial, draft, cx));
                } else {
                    drop(weak_creation.update(cx, |this, cx| {
                        if this.serial == serial {
                            this.closing = false;
                            this.error_visible = true;
                            cx.notify();
                        }
                    }));
                }
            });
            cx.notify();
            return;
        }

        self.closing = true;
        self.create_on_close = create && self.draft.is_none();
        self.close_interaction = session_entity.read(cx).input_generation();
        self.close_popups(cx);
        self.release_keyboard(cx);

        let animate = create
            && cx.theme().animations_enabled(cx)
            && cx.theme().customization.motion_speed.scale() > 0.0;
        if !animate {
            self.motion = None;
            self.finish_close(cx);
            return;
        }
        self.exit_serial = self.exit_serial.wrapping_add(1);
        let expected_exit = self.exit_serial;
        let weak = cx.weak_entity();
        let motion = FormMotion::new(self.motion_rows(), true, cx.theme());
        self.motion = Some(motion);
        let duration = motion.duration();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(duration).await;
            drop(weak.update(cx, |this, cx| {
                if this.closing && this.exit_serial == expected_exit {
                    this.finish_close(cx);
                }
            }));
        })
        .detach();
        cx.notify();
    }

    fn finish_close(&mut self, cx: &mut Context<Self>) {
        self.waiting_for_popups = true;
        self.try_finish_close(cx);
    }

    fn try_finish_close(&mut self, cx: &mut Context<Self>) {
        if !self.waiting_for_popups || self.popup_owns_input(cx) {
            return;
        }
        self.waiting_for_popups = false;
        let Some(session_entity) = self.session.upgrade() else {
            self.interrupt(cx);
            return;
        };
        let current_gen = session_entity.read(cx).input_generation();
        let eligible_return = self.close_interaction == current_gen;
        if self.create_on_close && !eligible_return {
            self.cancel_to_session(false, cx);
            self.interrupt(cx);
            return;
        }

        if self.create_on_close {
            let name = self.name_input.read(cx).value().to_owned();
            let glyph = self.glyph.read(cx).value().to_owned();
            let valid = prepare_workspace_edit(
                WorkspaceEditKind::Upsert,
                None,
                false,
                &name,
                &glyph,
                self.accent,
            );
            let make_profile = self.creating_profile(cx);
            let new_profile = if make_profile {
                self.new_profile_input.read(cx).value().to_owned()
            } else {
                String::new()
            };
            let new_profile_trimmed = new_profile.trim_matches([' ', '\t', '\r', '\n']);
            if valid.is_err() || (make_profile && new_profile_trimmed.is_empty()) {
                self.closing = false;
                self.motion = None;
                self.error_visible = true;
                cx.notify();
                return;
            }
            let space_value = valid.unwrap_or_default();
            let profile = self.selected_profile(cx);
            let container = self.selected_container(cx).to_owned();
            let profiles_shown = self.profiles_shown;
            let serial = self.serial;
            let browser = Rc::clone(&self.browser);
            let session_ref = session_entity;
            cx.defer(move |cx| {
                let target_profile = if make_profile { None } else { profile };
                // The browser may answer from inside the call, so remember the
                // container before asking for the Space.
                if let Some(profile) = target_profile
                    && !container.is_empty()
                {
                    session_ref.update(cx, |session, _| {
                        session.expect_container_default(space_value.clone(), profile, container);
                    });
                }
                if profiles_shown && browser.can_set_space_profiles() {
                    browser.create_space(&space_value, target_profile, &new_profile, cx);
                } else {
                    browser.edit_workspace(WorkspaceEditKind::Upsert, &space_value, cx);
                }
                session_ref.update(cx, |s, cx| {
                    if s.store().workspace_editor().serial == serial {
                        s.dismiss_workspace_editor_from_view(eligible_return, cx);
                    }
                });
            });
            self.open = false;
            self.closing = false;
            cx.notify();
            return;
        }

        self.cancel_to_session(eligible_return, cx);
        self.interrupt(cx);
    }

    fn cancel_to_session(&self, eligible_return: bool, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let serial = self.serial;
        cx.defer(move |cx| {
            session_entity.update(cx, |s, cx| {
                if s.store().workspace_editor().serial == serial {
                    s.dismiss_workspace_editor_from_view(eligible_return, cx);
                }
            });
        });
    }

    pub(crate) fn interrupt(&mut self, cx: &mut Context<Self>) {
        if !self.open && !self.closing {
            return;
        }
        self.open = false;
        self.closing = false;
        self.waiting_for_popups = false;
        self.create_on_close = false;
        self.pending_initial_focus = false;
        self.motion = None;
        self.exit_serial = self.exit_serial.wrapping_add(1);
        self.close_popups(cx);
        self.release_keyboard(cx);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if self.closing || self.popup_owns_input(cx) || modifiers.control || modifiers.alt {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.request_close(false, window, cx);
                cx.stop_propagation();
            }
            "tab" => {
                self.edges.cycle(modifiers.shift, window, cx);
                if self.typing(window, cx) {
                    self.typing_window = Some(window.window_handle());
                    self.claim_keyboard(cx);
                }
                cx.stop_propagation();
            }
            // The focused button clicks when the key comes up.
            "enter" | "space" if !self.typing(window, cx) && window.focused(cx).is_some() => {
                cx.stop_propagation();
            }
            _ => {}
        }
    }
}

impl Render for SidebarSpaceCreation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        if self.pending_initial_focus {
            self.pending_initial_focus = false;
            let serial = self.serial;
            let weak = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                drop(weak.update(cx, |this, cx| {
                    let Some(session) = this.session.upgrade() else {
                        return;
                    };
                    let target = session.read(cx);
                    let editor = target.store().workspace_editor();
                    if !editor.open || editor.serial != serial || this.closing {
                        return;
                    }
                    let eligible = target.presented()
                        && target.layout().sidebar_visible
                        && editor.sidebar_creation.is_some_and(|state| {
                            state.interaction == target.input_generation()
                                && state.native_interaction
                                    == target.host().interaction_generation()
                        });
                    if eligible {
                        let name = this.name_input.focus_handle(cx);
                        this.type_in(&name, window, cx);
                    } else {
                        cx.defer(move |cx| {
                            session.update(cx, |session, cx| {
                                if session.store().workspace_editor().serial == serial {
                                    session.cancel_space_creation_from_host(cx);
                                }
                            });
                        });
                    }
                }));
            });
        }

        let theme = cx.theme().clone();
        let now = Instant::now();
        let motion = self
            .motion
            .filter(|run| theme.animations_enabled(cx) && run.running(now));
        if motion.is_some() {
            window.request_animation_frame();
        } else if !self.closing || !theme.animations_enabled(cx) {
            self.motion = None;
        }
        let animated =
            |row, element| creation_motion::wrap(row, element, motion.or(self.motion), now);
        let contrast = theme.system.high_contrast;
        let theme_ink = if matches!(theme.appearance, Appearance::Dark) {
            SPACE_CREATION.dark_ink
        } else {
            SPACE_CREATION.light_ink
        };
        let with_alpha = |rgba: Rgba, alpha: u8| Rgba {
            a: f32::from(alpha) / 255.0,
            ..rgba
        };
        let field_fill = if contrast {
            theme.palette.pill
        } else {
            with_alpha(theme_ink, SPACE_CREATION.field_alpha)
        };
        let secondary_fill = if contrast {
            theme.palette.pill
        } else {
            with_alpha(theme_ink, SPACE_CREATION.secondary_alpha)
        };
        let outline_ink = if contrast {
            theme.chrome_ink.text
        } else {
            with_alpha(theme_ink, SPACE_CREATION.outline_alpha)
        };

        self.glyph.update(cx, |g, cx| {
            g.set_outline_ink(Some(outline_ink), cx);
        });
        self.profile_choice.update(cx, |c, cx| {
            c.set_fills(field_fill, secondary_fill, cx);
        });
        self.container_choice.update(cx, |c, cx| {
            c.set_fills(field_fill, secondary_fill, cx);
        });

        let field_radius = theme.corner(|corners| corners.field, SPACE_CREATION.field_radius);
        let description_opacity = if contrast {
            1.0
        } else {
            SPACE_CREATION.description_opacity
        };
        let font_family = theme.typography.family.clone();
        let body_size = theme.scale_font(theme.typography.size);
        let heading_size = theme.scale_font(SPACE_CREATION.heading_size);

        let name_row = div()
            .w_full()
            .rounded(field_radius)
            .bg(field_fill)
            .pl(SPACE_CREATION.field_padding_leading)
            .pr(SPACE_CREATION.field_padding_inline)
            .py(SPACE_CREATION.field_padding_block)
            .flex()
            .items_center()
            .gap(SPACE_CREATION.field_gap)
            .child(self.glyph.clone())
            .child(
                div()
                    .id("space-creation-name-field")
                    .flex_1()
                    .min_w_0()
                    .min_h(theme.spacing.pill_height)
                    .px(theme.spacing.field_padding)
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::IBeam)
                    .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                        let name = this.name_input.focus_handle(cx);
                        this.type_in(&name, window, cx);
                    }))
                    .child(self.name_input.clone()),
            );

        let make_profile = self.creating_profile(cx);
        let can_submit = self.can_submit(cx);
        let bounds_slot = Rc::clone(&self.theme_button_bounds);
        let theme_probe = canvas(
            move |bounds, _, _| {
                bounds_slot.set(Some(bounds));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        let hover_bg = theme.palette.tab_hover;
        let accent_btn_text = if matches!(theme.appearance, Appearance::Dark) {
            SPACE_CREATION.light_ink
        } else {
            SPACE_CREATION.dark_ink
        };
        let (accent_btn_bg, accent_btn_text) = theme.accent_fill(theme.accent, accent_btn_text);

        let mut fields = div()
            .w_full()
            .mt(SPACE_CREATION.section_gap)
            .flex()
            .flex_col()
            .gap(SPACE_CREATION.row_gap)
            .child(animated(Row::Name, name_row.into_any_element()));

        if self.profiles_shown {
            let mut profile_col = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(SPACE_CREATION.row_gap)
                .child(self.profile_choice.clone());
            if make_profile {
                profile_col = profile_col.child(
                    div()
                        .w_full()
                        .min_h(SPACE_CREATION.row_min_height)
                        .px(SPACE_CREATION.field_padding_inline)
                        .py(SPACE_CREATION.field_padding_block)
                        .rounded(field_radius)
                        .bg(field_fill)
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .id("space-creation-profile-field")
                                .flex_1()
                                .min_w_0()
                                .capture_any_mouse_down(cx.listener(|this, _, window, cx| {
                                    let profile = this.new_profile_input.focus_handle(cx);
                                    this.type_in(&profile, window, cx);
                                }))
                                .child(self.new_profile_input.clone()),
                        ),
                );
            }
            fields = fields.child(animated(Row::Profile, profile_col.into_any_element()));
        }

        if self.container_available {
            fields = fields.child(animated(
                Row::Container,
                self.container_choice.clone().into_any_element(),
            ));
        }

        let theme_btn = div()
            .id("space-creation-theme")
            .role(Role::Button)
            .aria_label(t!("space-creation-theme"))
            .relative()
            .w_full()
            .min_h(SPACE_CREATION.row_min_height)
            .p(SPACE_CREATION.theme_padding)
            .rounded(field_radius)
            .bg(field_fill)
            .hover(move |s| s.bg(hover_bg))
            .flex()
            .items_center()
            .justify_between()
            .font_family(font_family.clone())
            .text_size(body_size)
            .text_color(theme.chrome_ink.text)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_accent_picker(window, cx);
            }))
            .child(theme_probe)
            .child(t!("space-creation-theme"))
            .child(
                div()
                    .size(px(14.0))
                    .rounded(px(7.0))
                    .bg(core_color_to_rgba(self.accent))
                    .border(theme.sizes.menu.border_width)
                    .border_color(theme.menu.border),
            );
        fields = fields.child(animated(
            Row::Theme,
            FocusStop::new(theme_btn, field_radius).into_any_element(),
        ));

        if self.error_visible {
            fields = fields.child(animated(
                Row::Error,
                div()
                    .w_full()
                    .font_family(font_family.clone())
                    .text_size(body_size)
                    .text_color(theme.palette.text)
                    .child(t!("space-creation-failed"))
                    .into_any_element(),
            ));
        }

        let submit = div()
            .id("space-creation-submit")
            .role(Role::Button)
            .aria_label(t!("space-creation-create"))
            .w_full()
            .min_h(SPACE_CREATION.row_min_height)
            .px(SPACE_CREATION.field_padding_inline)
            .py(SPACE_CREATION.field_padding_block)
            .rounded(field_radius)
            .bg(if can_submit {
                accent_btn_bg
            } else {
                secondary_fill
            })
            .when(!can_submit, |el| el.opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .font_family(font_family.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(body_size)
            .text_color(if can_submit {
                accent_btn_text
            } else {
                theme.chrome_ink.text
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.request_close(true, window, cx);
            }))
            .child(t!("space-creation-create"));
        let submit = if can_submit {
            FocusStop::new(submit, field_radius).into_any_element()
        } else {
            submit.into_any_element()
        };
        let cancel = div()
            .id("space-creation-cancel")
            .role(Role::Button)
            .aria_label(t!("workspace-cancel"))
            .w_full()
            .min_h(SPACE_CREATION.row_min_height)
            .px(SPACE_CREATION.field_padding_inline)
            .py(SPACE_CREATION.field_padding_block)
            .rounded(field_radius)
            .bg(secondary_fill)
            .hover(move |s| s.bg(hover_bg))
            .flex()
            .items_center()
            .justify_center()
            .font_family(font_family.clone())
            .text_size(body_size)
            .text_color(theme.chrome_ink.text)
            .on_click(cx.listener(|this, _, window, cx| {
                this.request_close(false, window, cx);
            }))
            .child(t!("workspace-cancel"));
        let footer = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(SPACE_CREATION.footer_gap)
            .child(animated(Row::Submit, submit))
            .child(animated(
                Row::Cancel,
                FocusStop::new(cancel, field_radius).into_any_element(),
            ));

        let content = div()
            .id("space-creation-form")
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .px(SPACE_CREATION.padding_inline)
            .py(SPACE_CREATION.padding_block)
            .flex()
            .flex_col()
            .justify_between()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.edges.start())
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(SPACE_CREATION.heading_gap)
                            .child(animated(
                                Row::Heading,
                                div()
                                    .w_full()
                                    .text_center()
                                    .font_family(font_family.clone())
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(heading_size)
                                    .text_color(theme.chrome_ink.text)
                                    .child(t!("space-creation-title"))
                                    .into_any_element(),
                            ))
                            .child(animated(
                                Row::Description,
                                div()
                                    .w_full()
                                    .text_center()
                                    .font_family(font_family)
                                    .text_size(body_size)
                                    .text_color(theme.chrome_ink.text)
                                    .opacity(description_opacity)
                                    .child(t!("space-creation-description"))
                                    .into_any_element(),
                            )),
                    )
                    .child(fields),
            )
            .child(footer)
            .child(self.edges.end())
            .when(self.closing, |el| {
                el.child(div().absolute().inset_0().occlude())
            });

        content.into_any_element()
    }
}

fn render_accent_picker_content(creation: &Entity<SidebarSpaceCreation>, cx: &App) -> AnyElement {
    let theme = cx.theme().clone();
    let current = creation.read(cx).accent;
    let session = creation.read(cx).session.clone();
    let border_color = theme.menu.border;
    let selected_border = theme.chrome_ink.text;

    let swatches: Vec<AnyElement> = SPACE_COLORS
        .into_iter()
        .enumerate()
        .map(|(idx, rgba)| {
            let color = rgba_to_core_color(rgba);
            let active = color == current;
            let s = session.clone();
            let weak_creation = creation.downgrade();
            div()
                .id(("space-accent-swatch", idx))
                .role(Role::Button)
                .aria_label(t!("space-creation-accent"))
                .aria_selected(active)
                .size(px(ACCENT_SWATCH_SIZE))
                .rounded(px(ACCENT_SWATCH_SIZE / 2.0))
                .bg(rgba)
                .border(if active {
                    px(2.0)
                } else {
                    theme.sizes.menu.border_width
                })
                .border_color(if active {
                    selected_border
                } else {
                    border_color
                })
                .on_click(move |_, _, cx| {
                    if let Some(session_entity) = s.upgrade() {
                        session_entity.update(cx, |sess, cx| {
                            sess.set_space_creation_accent(color, cx);
                        });
                    }
                    if let Some(c) = weak_creation.upgrade() {
                        c.update(cx, |this, cx| {
                            this.accent_flyout.hide(cx);
                            this.resume_typing(cx);
                            cx.notify();
                        });
                    }
                })
                .into_any_element()
        })
        .collect();

    div()
        .size_full()
        .p(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(ACCENT_SWATCH_GAP))
        .children(swatches)
        .into_any_element()
}
