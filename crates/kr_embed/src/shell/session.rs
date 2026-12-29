//! Session mutations and the synchronous host snapshot.

use super::{SHELLS, Shell, with_live};
use crate::{
    address_abi, reentrancy, registry::ShellId, snapshot::ShellSnapshot, surfaces::SurfacePlacement,
};
use gpui::{App, AsyncApp};
use kr_core::{
    core::ids::ActionId,
    model::window::{Theme, WindowFlag, WindowState},
    state::store::{AutomaticAddressFocus, Changes, Store},
};
use kr_shell::ShellSession;
use std::rc::Rc;
use std::time::Instant;

impl Shell {
    pub(crate) fn snapshot(&self) -> std::cell::Ref<'_, ShellSnapshot> {
        self.snapshot.borrow()
    }

    pub(crate) fn snapshot_mut(&self) -> std::cell::RefMut<'_, ShellSnapshot> {
        self.snapshot.borrow_mut()
    }

    pub(crate) fn publish_window_state(&self, state: WindowState) {
        let input = Rc::clone(self.input.state());
        self.snapshot_mut()
            .record_window_state(effective_window_state(state, input.window_activation()));
        // Win32 tells the module about activation itself.
        #[cfg(target_os = "linux")]
        input.observe_activation(state.flags.has(WindowFlag::Active));
        self.mutate_session(
            move |store, _| {
                apply_window_state(
                    store,
                    effective_window_state(state, input.window_activation()),
                )
            },
            dispatch_window_activation,
        );
    }

    pub(crate) fn mutate_session<R: 'static>(
        &self,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R) + 'static,
        dispatch: impl FnOnce(&Shell, R, &mut App) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                return;
            };
            let result = shell.apply_in_app(cx, mutate);
            dispatch(&shell, result, cx);
        });
    }

    pub(crate) fn mutate_session_changes(
        &self,
        mutate: impl FnOnce(&mut Store) -> Changes + 'static,
    ) {
        self.mutate_session(move |store, _| (mutate(store), ()), |_, (), _| {});
    }

    pub(crate) fn defer_session(
        &self,
        action: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |session, cx, _| action(session, cx));
            });
        });
    }

    pub(crate) fn update_url_drag(
        &self,
        point: kr_core::core::geometry::Point,
        active: bool,
    ) -> bool {
        let (accepted, was_active) = {
            let mut snap = self.snapshot.borrow_mut();
            let was = snap.url_drag_active;
            snap.url_drag_active = active;
            snap.url_drag_point = point;
            let layout = &snap.layout;
            let inside = active
                && ((layout.sidebar_visible && layout.sidebar.contains(point))
                    || (layout.toolbar_visible && layout.toolbar.contains(point))
                    || layout.sidebar_hover.contains(point)
                    || layout.toolbar_hover.contains(point));
            (inside, was)
        };
        if active && !was_active {
            self.defer_session(|session, cx| {
                session.dismiss_tab_preview(true, cx);
            });
        }
        self.input.state().queue_hover_refresh();
        if !active {
            self.input.state().queue_focus_return();
        }
        accepted
    }

    pub(crate) fn drop_url(&self, url: String) {
        self.defer_session(move |session, cx| {
            let _handled = session.handle_url_drop(url, cx);
        });
    }

    pub(crate) fn apply_host_theme(&self, theme: Theme) {
        self.mutate_session_changes(move |store| store.set_theme(theme));
    }

    pub(crate) fn try_mutate_session<R>(
        &self,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R),
    ) -> Option<R> {
        reentrancy::with_app_update(&self.app, |cx| self.apply_in_app(cx, mutate))
    }

    pub(crate) fn try_update_catalog<R>(
        &self,
        update: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) -> R,
    ) -> Option<R> {
        reentrancy::with_app_update(&self.app, |cx| self.session.update(cx, update))
    }

    /// Load samples and split membership change the chrome views. Neither
    /// publishes a new outer card or a new native frame layout.
    pub(crate) fn publish_chrome_data<R>(
        &self,
        mutation: impl FnOnce(&mut Store) -> (Changes, R) + 'static,
        on_deferred: impl FnOnce(R) + 'static,
    ) -> Option<R> {
        let mut pending = Some(mutation);
        let result = reentrancy::with_app_update(&self.app, |cx| {
            pending
                .take()
                .map(|mutation| self.apply_chrome_data(cx, mutation))
        })
        .flatten();
        if let Some(mutation) = pending {
            let id = self.id;
            reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
                let shell = SHELLS.with_borrow(|shells| shells.get(id));
                if let Some(shell) = shell {
                    on_deferred(shell.apply_chrome_data(cx, mutation));
                }
            });
        }
        result
    }

    fn apply_chrome_data<R>(
        &self,
        cx: &mut App,
        mutation: impl FnOnce(&mut Store) -> (Changes, R),
    ) -> R {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let result = self
            .session
            .update(cx, |session, cx| session.update_store(cx, mutation));
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
        result
    }

    pub(crate) fn queue_catalog_update(
        &self,
        update: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                return;
            };
            shell.session.update(cx, update);
        });
    }

    fn apply_in_app<R>(
        &self,
        cx: &mut App,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R),
    ) -> R {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let snapshot = Rc::clone(&self.snapshot);
        let prev_menu = self.snapshot.borrow().menu_id;
        let prev_popup = self.snapshot.borrow().extension_popup;
        let mut applied_changes = Changes::EMPTY;
        let result = self.session.update(cx, |s, cx| {
            s.update_store(cx, |store| {
                let mut snap = snapshot.borrow_mut();
                let (changes, result) = mutate(store, &mut snap);
                applied_changes = changes;
                snap.sync_from_store(store, changes);
                (changes, result)
            })
        });
        {
            let guard = self.session.read(cx);
            self.snapshot.borrow_mut().sync_session(guard);
        }
        self.sync_titlebar(cx);
        let placement = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        self.surfaces.place(placement, Some(cx));
        self.publish_geometry(cx);
        self.input.state().refresh_focus_surfaces_from_snapshot();
        let menu_changed = prev_menu != self.snapshot.borrow().menu_id;
        let layout_dirty = applied_changes.has(kr_core::state::store::Dirty::Layout);
        if layout_dirty {
            self.reveals.bump_sidebar_serial();
        }
        let affects_reveals = menu_changed
            || prev_popup != self.snapshot.borrow().extension_popup
            || [
                kr_core::state::store::Dirty::Layout,
                kr_core::state::store::Dirty::Window,
                kr_core::state::store::Dirty::CommandBar,
                kr_core::state::store::Dirty::WorkspaceEditor,
                kr_core::state::store::Dirty::Theme,
                kr_core::state::store::Dirty::Settings,
            ]
            .into_iter()
            .any(|flag| applied_changes.has(flag));
        if affects_reveals {
            self.input.state().queue_hover_refresh();
        }
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
        result
    }

    pub(crate) fn update_session_direct(
        &self,
        cx: &mut App,
        action: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>, &mut ShellSnapshot),
    ) {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let prev_menu = self.snapshot.borrow().menu_id;
        let snapshot = Rc::clone(&self.snapshot);
        self.session.update(cx, |s, cx| {
            let mut snap = snapshot.borrow_mut();
            action(s, cx, &mut snap);
        });
        {
            let guard = self.session.read(cx);
            self.snapshot.borrow_mut().sync_session(guard);
        }
        self.sync_titlebar(cx);
        let placement = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        self.surfaces.place(placement, Some(cx));
        self.publish_geometry(cx);
        self.input.state().refresh_focus_surfaces_from_snapshot();
        let next_menu = self.snapshot.borrow().menu_id;
        if prev_menu != next_menu {
            self.input.state().queue_hover_refresh();
            if next_menu.is_none() {
                self.embed_host.release_popup_anchor_if_idle();
            }
        }
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
    }

    pub(crate) fn address_focus_generation(&self, check_eligibility: bool) -> Option<u64> {
        self.input
            .state()
            .address_focus_generation(check_eligibility)
    }

    /// Whether the current press already closed the Library.
    pub(crate) fn take_library_press(&self) -> bool {
        self.input.state().take_library_press()
    }

    /// Whether the current press already closed the popup of `action`.
    pub(crate) fn take_extension_popup_press(&self, action: ActionId) -> bool {
        self.input.state().extension_popup_press.take() == Some(action)
    }

    pub(crate) fn defer_address_focus(&self, pending: AutomaticAddressFocus) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            cx.spawn(async move |_cx: &mut AsyncApp| {
                let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                    return;
                };
                reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
                    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                        return;
                    };
                    {
                        let (effects, state) = shell.apply_in_app(cx, |store, _| {
                            let eligible = shell.address_focus_generation(true);
                            let effects = store.finish_automatic_address_focus(pending, eligible);
                            let changes = effects.changes;
                            let state = address_abi::snapshot_address_state(store, &effects);
                            (changes, (effects, state))
                        });
                        address_abi::schedule_effects(&shell, effects, state, cx);
                    }
                });
            })
            .detach();
        });
    }
}

fn effective_window_state(mut state: WindowState, activation: Option<bool>) -> WindowState {
    if let Some(active) = activation {
        state.flags.set(WindowFlag::Active, active);
    }
    state
}

fn apply_window_state(store: &mut Store, state: WindowState) -> (Changes, bool) {
    let update = store.set_window_state(state);
    (update.changes, update.refresh_downloads)
}

fn dispatch_window_activation(shell: &Shell, refresh_downloads: bool, cx: &mut App) {
    if refresh_downloads {
        let id = shell.id;
        cx.defer(move |cx| with_live(id, |live| live.host.refresh_downloads(cx)));
    }
}

/// A popup can lose activation without the already inactive frame publishing another state.
pub(crate) fn queue_window_activation(id: ShellId) {
    reentrancy::defer_native_activation(id, move |cx| {
        with_live(id, |shell| {
            let input = shell.input.state();
            if !input.is_presented() {
                return;
            }
            let previous = shell.session.read(cx).window_state();
            let updated = effective_window_state(previous, input.window_activation());
            if previous.flags != updated.flags {
                let refresh = shell.apply_in_app(cx, |store, _| apply_window_state(store, updated));
                dispatch_window_activation(shell, refresh, cx);
            }
        });
    });
}
