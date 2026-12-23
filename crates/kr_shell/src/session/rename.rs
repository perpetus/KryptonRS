//! Inline tab and folder title editing, guarded across menu dismissal and host callbacks.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{Context, Entity, EntityId, Focusable, Render, Subscription, WeakEntity, Window, div};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{FolderId, SpaceId, TabId},
    },
    model::{
        folder::{FolderCommand, FolderCommandKind, LiveFolderProvider},
        layout::TabLayout,
        tabs::TabFlag,
    },
};
use kr_i18n::t;
use kr_ui::{TextInput, TextInputPolicy, TextInputVariant};

use super::{
    ShellSession, TextInputSurface, feed_folder::PendingFeed, rename_flyout::RenameFlyout,
};
use crate::ChromeSurface;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameTarget {
    Tab(TabId),
    Folder(FolderId),
}

#[derive(Clone, Copy)]
struct FolderMenuAnchor {
    bounds: Rect,
    edit: FolderMenuEdit,
    surface: ChromeSurface,
    serial: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderMenuEdit {
    Rename,
    Icon,
    Live(Option<LiveFolderProvider>),
}

struct Pending {
    target: RenameTarget,
    title: String,
    space: Option<SpaceId>,
    eligible: Box<dyn Fn() -> bool>,
    /// The menu's row anchor survives its close and focus hand-back.
    folder_menu_anchor: Option<FolderMenuAnchor>,
}

#[derive(Default)]
pub(super) struct RenameState {
    pending: Option<Pending>,
    pending_feed: Option<PendingFeed>,
    pub(super) editor: Option<Entity<RenameEditor>>,
    target: Option<RenameTarget>,
    surface: Option<ChromeSurface>,
    flyout: Option<Entity<RenameFlyout>>,
    live_editor: Option<Entity<super::live_folder::LiveFolderEditor>>,
    /// Surface anchoring the open flyout, shared with [`RenameFlyout`].
    flyout_surface: Rc<Cell<Option<ChromeSurface>>>,
}

impl RenameState {
    pub(super) fn keeps_sidebar_open(&self) -> bool {
        self.surface == Some(ChromeSurface::SidebarReveal)
            || self.flyout_surface.get() == Some(ChromeSurface::SidebarReveal)
            || self.feed_waits_on(ChromeSurface::SidebarReveal)
            || self
                .pending
                .as_ref()
                .and_then(|pending| pending.folder_menu_anchor)
                .is_some_and(|anchor| anchor.surface == ChromeSurface::SidebarReveal)
    }

    pub(super) fn keeps_toolbar_open(&self) -> bool {
        self.surface == Some(ChromeSurface::ToolbarReveal)
            || self.flyout_surface.get() == Some(ChromeSurface::ToolbarReveal)
            || self.feed_waits_on(ChromeSurface::ToolbarReveal)
    }

    /// Queues a feed address request in place of a rename still waiting.
    pub(super) fn queue_feed(&mut self, feed: PendingFeed) {
        self.pending = None;
        self.pending_feed = Some(feed);
    }

    fn feed_waits_on(&self, surface: ChromeSurface) -> bool {
        self.pending_feed
            .as_ref()
            .is_some_and(|feed| feed.surface() == surface)
    }

    /// Holds `surface` open for a flyout that opens once the session is free.
    pub(super) fn hold_flyout(&self, surface: ChromeSurface) {
        self.flyout_surface.set(Some(surface));
    }

    pub(super) fn flyout_open(&self) -> bool {
        self.flyout_surface.get().is_some()
    }

    /// Destroys the flyout window at session release.
    pub(super) fn destroy(&mut self, cx: &mut gpui::App) {
        if let Some(editor) = self.live_editor.take() {
            editor.update(cx, |editor, cx| editor.destroy(cx));
        }
        if let Some(flyout) = self.flyout.take() {
            flyout.update(cx, |flyout, cx| flyout.destroy(cx));
        }
    }
}

impl ShellSession {
    /// Queues a browser-published tab rename, using the current title when the override is empty.
    pub fn show_tab_rename_editor(
        &mut self,
        tab: TabId,
        title: String,
        eligible: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        self.rename.pending = Some(Pending {
            target: RenameTarget::Tab(tab),
            title,
            space: self.store.workspaces().active(),
            eligible: Box::new(eligible),
            folder_menu_anchor: None,
        });
        self.defer_inline_rename(cx);
    }

    /// Queues the title editor for a folder already published by the browser.
    pub fn request_folder_rename(
        &mut self,
        space: SpaceId,
        folder: FolderId,
        eligible: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        if self
            .store
            .folders()
            .find(folder)
            .is_none_or(|folder| folder.space != Some(space))
        {
            return;
        }
        self.rename.pending = Some(Pending {
            target: RenameTarget::Folder(folder),
            title: String::new(),
            space: Some(space),
            eligible: Box::new(eligible),
            folder_menu_anchor: None,
        });
        self.defer_inline_rename(cx);
    }

    /// Starts a folder edit after its context menu closes.
    pub(crate) fn request_folder_menu_edit(
        &mut self,
        serial: u32,
        folder: FolderId,
        edit: FolderMenuEdit,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self
            .local_folder_menu
            .filter(|menu| menu.serial == serial && menu.folder_id == folder)
        else {
            return;
        };
        let Some(space) = self.store.workspaces().active() else {
            return;
        };
        if self
            .store
            .folders()
            .find(folder)
            .is_none_or(|folder| folder.space != Some(space))
        {
            return;
        }
        self.rename.pending = Some(Pending {
            target: RenameTarget::Folder(folder),
            title: String::new(),
            space: Some(space),
            eligible: Box::new(|| true),
            folder_menu_anchor: Some(FolderMenuAnchor {
                bounds: match edit {
                    FolderMenuEdit::Rename | FolderMenuEdit::Live(_) => menu.anchor,
                    FolderMenuEdit::Icon => menu.icon_anchor,
                },
                edit,
                surface: if self.layout.sidebar_overlays {
                    ChromeSurface::SidebarReveal
                } else {
                    ChromeSurface::Sidebar
                },
                serial,
            }),
        });
        self.dismiss_folder_menu(Some(serial), cx);
    }

    pub(crate) fn defer_inline_rename(&self, cx: &mut Context<Self>) {
        if self.rename.pending.is_some() || self.rename.pending_feed.is_some() {
            let weak = cx.weak_entity();
            cx.defer(move |cx| {
                drop(weak.update(cx, ShellSession::start_inline_rename));
            });
        }
    }

    fn start_inline_rename(&mut self, cx: &mut Context<Self>) {
        if self.store.menu().is_some()
            || self.local_folder_menu.is_some()
            || self.menu_host.read(cx).is_presenting()
        {
            return;
        }
        if let Some(feed) = self.rename.pending_feed.take() {
            self.open_pending_feed(&feed, cx);
            return;
        }
        let Some(mut pending) = self.rename.pending.take() else {
            return;
        };
        // A rename asked for from a Library card happens in the sidebar.
        if self.library_open() {
            self.dismiss_library(cx);
        }
        if !self.presented
            || self.has_owning_transient_surface()
            || pending.space != self.store.workspaces().active()
            || !(pending.eligible)()
        {
            if pending.folder_menu_anchor.is_some() {
                self.recompute_layout(cx);
            }
            return;
        }
        if let Some(anchor) = pending.folder_menu_anchor
            && let RenameTarget::Folder(id) = pending.target
        {
            let Some(folder) = self.store.folders().find(id).filter(|folder| {
                folder.space == pending.space && anchor.serial == self.folder_menu_serial
            }) else {
                self.recompute_layout(cx);
                return;
            };
            match anchor.edit {
                FolderMenuEdit::Live(preset) => {
                    if !folder.live_supported {
                        self.recompute_layout(cx);
                        return;
                    }
                    if let Some(provider) = preset.filter(|provider| {
                        kr_core::presentation::menus::live_folder::is_github_live_folder(*provider)
                    }) {
                        let draft =
                            kr_core::presentation::menus::live_folder::present_live_folder_draft(
                                folder,
                                Some(provider),
                            );
                        let source = draft.source.to_owned();
                        let interval = draft.interval_minutes;
                        let limit = draft.max_items;
                        let browser = Rc::clone(&self.browser);
                        self.recompute_layout(cx);
                        cx.defer(move |cx| {
                            let _updated = browser.folder_command(
                                &FolderCommand {
                                    kind: FolderCommandKind::SetLive,
                                    folder: Some(id),
                                    live_kind: provider,
                                    live_source: &source,
                                    live_interval_minutes: interval,
                                    live_max_items: limit,
                                    ..FolderCommand::default()
                                },
                                cx,
                            );
                        });
                        return;
                    }
                    let editor = self.live_folder_editor(cx);
                    self.rename.hold_flyout(anchor.surface);
                    self.dismiss_tab_preview(true, cx);
                    self.recompute_layout(cx);
                    cx.defer(move |cx| {
                        editor.update(cx, |editor, cx| editor.open(id, preset, anchor.bounds, cx));
                    });
                    return;
                }
                FolderMenuEdit::Icon => {
                    let glyph = folder.glyph.clone();
                    let flyout = self.prepare_rename_flyout(anchor.surface, cx);
                    cx.defer(move |cx| {
                        flyout.update(cx, |flyout, cx| {
                            flyout.open_icon(id, anchor.bounds, anchor.surface, &glyph, cx);
                        });
                    });
                    return;
                }
                FolderMenuEdit::Rename
                    if !self.layout.sidebar_visible
                        || self.layout.tabs != TabLayout::Vertical
                        || self.layout.sidebar_icon_only
                        || self.layout.narrow_sidebar_rail =>
                {
                    self.open_rename_flyout(
                        pending.target,
                        folder.name.clone(),
                        anchor.surface,
                        Some(anchor.bounds),
                        cx,
                    );
                    return;
                }
                FolderMenuEdit::Rename => {}
            }
        }

        let layout = self.layout;
        let vertical = layout.tabs == TabLayout::Vertical;
        let sidebar_surface = if layout.sidebar_overlays {
            ChromeSurface::SidebarReveal
        } else {
            ChromeSurface::Sidebar
        };
        let toolbar_surface = if layout.toolbar_overlays {
            ChromeSurface::ToolbarReveal
        } else {
            ChromeSurface::Toolbar
        };
        // `ShowTabRenameEditor`: edit in place when the row shows its title,
        // otherwise in a flyout anchored to the row or Essential tile.
        let (title, surface, inline) = match pending.target {
            RenameTarget::Tab(id) => {
                let Some(tab) = self.store.tabs().find(id) else {
                    return;
                };
                let favorite = tab.flags.has(TabFlag::Favorite);
                let (surface, inline) = if vertical && layout.sidebar_visible {
                    let titled =
                        !favorite && !layout.sidebar_icon_only && !layout.narrow_sidebar_rail;
                    (sidebar_surface, titled)
                } else if !vertical && layout.tab_strip_visible {
                    (
                        toolbar_surface,
                        !favorite && !tab.flags.has(TabFlag::Pinned),
                    )
                } else {
                    return;
                };
                let title = std::mem::take(&mut pending.title);
                (
                    if title.is_empty() {
                        tab.title.to_string()
                    } else {
                        title
                    },
                    surface,
                    inline,
                )
            }
            RenameTarget::Folder(id) => {
                let Some(folder) = self.store.folders().find(id) else {
                    return;
                };
                // The browser's rename after creation is inline only.
                if !vertical
                    || !layout.sidebar_visible
                    || layout.sidebar_icon_only
                    || layout.narrow_sidebar_rail
                {
                    return;
                }
                (folder.name.clone(), sidebar_surface, true)
            }
        };
        if !inline {
            self.open_rename_flyout(pending.target, title, surface, None, cx);
            return;
        }

        let session = cx.weak_entity();
        self.rename.target = Some(pending.target);
        self.rename.surface = Some(surface);
        self.rename.editor =
            Some(cx.new(|cx| RenameEditor::new(session, surface, title, pending, cx)));
        self.dismiss_tab_preview(true, cx);
        self.notify_rename_rows(cx);
    }

    pub(super) fn live_folder_editor(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Entity<super::live_folder::LiveFolderEditor> {
        if let Some(editor) = &self.rename.live_editor {
            return editor.clone();
        }
        let session = cx.weak_entity();
        let host = Rc::clone(&self.host);
        let surface = Rc::clone(&self.rename.flyout_surface);
        let editor =
            cx.new(|cx| super::live_folder::LiveFolderEditor::new(session, host, surface, cx));
        self.rename.live_editor = Some(editor.clone());
        editor
    }

    pub(crate) fn inline_rename(&self, target: RenameTarget) -> Option<Entity<RenameEditor>> {
        (self.rename.target == Some(target))
            .then_some(self.rename.editor.as_ref()?)
            .cloned()
    }

    /// Opens the flyout editor anchored to the target's row or tile on `surface`.
    fn open_rename_flyout(
        &mut self,
        target: RenameTarget,
        title: String,
        surface: ChromeSurface,
        anchor: Option<Rect>,
        cx: &mut Context<Self>,
    ) {
        let sidebar = matches!(
            surface,
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal
        );
        let Some(anchor) = anchor.or_else(|| {
            let bounds = if sidebar {
                self.sidebar.read(cx).rename_anchor(target, cx)
            } else {
                self.horizontal_strip.read(cx).rename_anchor(target)
            }?;
            Some(self.surface_bounds_to_frame(sidebar, bounds))
        }) else {
            return;
        };
        let flyout = self.prepare_rename_flyout(surface, cx);
        cx.defer(move |cx| {
            flyout.update(cx, |flyout, cx| {
                flyout.open(target, anchor, surface, title, cx);
            });
        });
    }

    fn prepare_rename_flyout(
        &mut self,
        surface: ChromeSurface,
        cx: &mut Context<Self>,
    ) -> Entity<RenameFlyout> {
        let flyout = if let Some(flyout) = self.rename.flyout.clone() {
            flyout
        } else {
            let session = cx.weak_entity();
            let browser = Rc::clone(&self.browser);
            let host = Rc::clone(&self.host);
            let cell = Rc::clone(&self.rename.flyout_surface);
            let flyout = cx.new(|cx| RenameFlyout::new(session, browser, host, cell, cx));
            self.rename.flyout = Some(flyout.clone());
            flyout
        };
        // Hold the reveal open from now; the flyout opens once the session is free.
        self.rename.flyout_surface.set(Some(surface));
        self.dismiss_tab_preview(true, cx);
        self.recompute_layout(cx);
        flyout
    }

    /// The flyout hid: release its editor and let compact chrome retract.
    pub(crate) fn rename_flyout_closed(&mut self, cx: &mut Context<Self>) {
        self.release_text_input(TextInputSurface::Popup, cx);
        self.recompute_layout(cx);
    }

    fn close_rename_flyout(&self, cx: &mut Context<Self>) {
        if !self.rename.flyout_open() {
            return;
        }
        if let Some(editor) = self.rename.live_editor.clone() {
            cx.defer(move |cx| editor.update(cx, super::live_folder::LiveFolderEditor::hide));
        }
        if let Some(flyout) = self.rename.flyout.clone() {
            cx.defer(move |cx| flyout.update(cx, RenameFlyout::hide));
        }
    }

    pub(super) fn discard_removed_rename_target(&mut self, cx: &mut Context<Self>) {
        let live_target = self
            .rename
            .live_editor
            .as_ref()
            .and_then(|editor| editor.read(cx).folder())
            .map(RenameTarget::Folder);
        let flyout_target = self
            .rename
            .flyout
            .as_ref()
            .and_then(|flyout| flyout.read(cx).target());
        let active = self.store.workspaces().active();
        let new_feed_gone = self
            .rename
            .live_editor
            .as_ref()
            .and_then(|editor| editor.read(cx).new_feed_space())
            .is_some_and(|space| Some(space) != active);
        let gone = |target: Option<RenameTarget>| match target {
            Some(RenameTarget::Tab(id)) => self
                .store
                .tabs()
                .find(id)
                .is_none_or(|tab| tab.space != active && !tab.flags.has(TabFlag::Pinned)),
            Some(RenameTarget::Folder(id)) => self
                .store
                .folders()
                .find(id)
                .is_none_or(|folder| folder.space != active),
            None => false,
        };
        let inline_gone = gone(self.rename.target);
        let flyout_gone = gone(flyout_target) || gone(live_target) || new_feed_gone;
        if inline_gone {
            self.cancel_inline_rename(cx);
        } else if flyout_gone {
            self.close_rename_flyout(cx);
        }
    }

    /// Whether an inline rename editor owns a chrome text field.
    #[must_use]
    pub fn inline_rename_active(&self) -> bool {
        self.rename.editor.is_some()
    }

    /// Identity of the published inline editor, for cross-surface native presses.
    #[must_use]
    pub fn inline_rename_id(&self) -> Option<EntityId> {
        self.rename.editor.as_ref().map(Entity::entity_id)
    }

    /// Cancels only the inline editor that was active at the press.
    pub fn cancel_inline_rename_after_press(&mut self, id: EntityId, cx: &mut Context<Self>) {
        self.finish_inline_rename(id, None, cx);
    }

    /// Cancels a mounted inline editor when a native page press leaves GPUI.
    pub fn cancel_inline_rename_from_host(&mut self, cx: &mut Context<Self>) {
        self.close_inline_rename(cx);
    }

    pub(super) fn cancel_inline_rename(&mut self, cx: &mut Context<Self>) {
        self.rename.pending = None;
        self.rename.pending_feed = None;
        self.close_inline_rename(cx);
        self.close_rename_flyout(cx);
    }

    fn close_inline_rename(&mut self, cx: &mut Context<Self>) {
        self.rename.target = None;
        if let Some(surface) = self.rename.surface.take() {
            self.rename.editor = None;
            self.release_text_input(TextInputSurface::Chrome(surface), cx);
            self.notify_rename_rows(cx);
            self.recompute_layout(cx);
        }
    }

    fn notify_rename_rows(&self, cx: &mut Context<Self>) {
        self.sidebar_signal.update(cx, |_, cx| cx.notify());
        self.horizontal_strip_signal.update(cx, |_, cx| cx.notify());
    }

    fn finish_inline_rename(
        &mut self,
        id: EntityId,
        title: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self
            .rename
            .editor
            .as_ref()
            .is_none_or(|editor| editor.entity_id() != id)
        {
            return;
        }
        let target = self.rename.target;
        self.close_inline_rename(cx);
        let Some(title) = title else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        match target {
            Some(RenameTarget::Tab(tab)) if self.store.tabs().find(tab).is_some() => {
                cx.defer(move |cx| {
                    let _renamed = browser.rename_tab(tab, &title, cx);
                });
            }
            Some(RenameTarget::Folder(folder)) if !title.trim().is_empty() => {
                if let Some(value) = self.store.folders().find(folder) {
                    let glyph = value.glyph.clone();
                    let space = value.space;
                    cx.defer(move |cx| {
                        let command = FolderCommand {
                            kind: FolderCommandKind::Rename,
                            folder: Some(folder),
                            space,
                            name: &title,
                            glyph: &glyph,
                            ..FolderCommand::default()
                        };
                        let _renamed = browser.folder_command(&command, cx);
                    });
                }
            }
            _ => {}
        }
    }
}

pub(crate) struct RenameEditor {
    input: Entity<TextInput>,
    session: WeakEntity<ShellSession>,
    surface: ChromeSurface,
    eligible: Option<Box<dyn Fn() -> bool>>,
    started: bool,
    subscriptions: Vec<Subscription>,
}

impl RenameEditor {
    fn new(
        session: WeakEntity<ShellSession>,
        surface: ChromeSurface,
        title: String,
        pending: Pending,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = cx.entity_id();
        let submit_session = session.clone();
        let cancel_session = session.clone();
        let input = cx.new(|cx| {
            let label = match pending.target {
                RenameTarget::Tab(_) => t!("tabs-rename-tab"),
                RenameTarget::Folder(_) => t!("folders-rename-folder"),
            };
            let mut input = TextInput::new("inline-title-editor", label, cx);
            input.set_variant(TextInputVariant::InlineRename, cx);
            input.set_policy(
                TextInputPolicy {
                    spell_check: false,
                    ..TextInputPolicy::default()
                },
                cx,
            );
            input.set_value(title, cx);
            input.on_submit(move |title, _, cx| {
                let title = title.to_owned();
                let session = submit_session.clone();
                cx.defer(move |cx| {
                    drop(session.update(cx, |session, cx| {
                        session.finish_inline_rename(id, Some(title), cx);
                    }));
                });
            });
            input.on_cancel(move |_, _, cx| {
                let session = cancel_session.clone();
                cx.defer(move |cx| {
                    drop(
                        session
                            .update(cx, |session, cx| session.finish_inline_rename(id, None, cx)),
                    );
                });
            });
            input
        });
        Self {
            input,
            session,
            surface,
            eligible: Some(pending.eligible),
            started: false,
            subscriptions: Vec::new(),
        }
    }

    fn mount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.input.focus_handle(cx);
        let id = cx.entity_id();
        let session = self.session.clone();
        let valid = session.upgrade().is_some_and(|session| {
            session
                .read(cx)
                .rename
                .editor
                .as_ref()
                .is_some_and(|editor| editor.entity_id() == id)
        });
        if !valid || !self.eligible.take().is_some_and(|eligible| eligible()) {
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| session.finish_inline_rename(id, None, cx)));
            });
            return;
        }
        self.subscriptions
            .push(cx.on_focus_out(&focus, window, |editor, _, window, cx| {
                editor.cancel_on_blur(window, cx);
            }));
        self.subscriptions
            .push(cx.observe_window_activation(window, |editor, window, cx| {
                if !window.is_window_active() {
                    editor.cancel_on_blur(window, cx);
                }
            }));
        self.input
            .update(cx, |input, cx| input.select_all(Some(window), cx));
        focus.focus(window, cx);
        let surface = self.surface;
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| {
                if session
                    .rename
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.entity_id() == id)
                {
                    session.publish_text_input(Some(TextInputSurface::Chrome(surface)), cx);
                }
            }));
        });
    }

    /// Losing focus closes without submitting (`tab_list.cpp` `LostFocus`),
    /// except to the editor's own text menu.
    fn cancel_on_blur(&self, window: &Window, cx: &mut Context<Self>) {
        if kr_ui::text_menu::is_open_for(
            window.window_handle().window_id(),
            self.input.entity_id(),
            cx,
        ) {
            return;
        }
        let session = self.session.clone();
        let id = cx.entity_id();
        cx.defer(move |cx| {
            drop(session.update(cx, |session, cx| session.finish_inline_rename(id, None, cx)));
        });
    }
}

impl Render for RenameEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.started {
            self.started = true;
            let weak = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                drop(weak.update(cx, |editor, cx| editor.mount(window, cx)));
            });
        }
        div()
            .w_full()
            .min_w_0()
            .on_mouse_down_out(cx.listener(|editor, _, window, cx| {
                editor.cancel_on_blur(window, cx);
            }))
            .child(self.input.clone())
    }
}
