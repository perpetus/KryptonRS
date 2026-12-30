//! Spaces as a strip of cards, each a small copy of the sidebar.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, Focusable as _, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, Role, ScrollHandle, Subscription, Task, UniformListScrollHandle, WeakEntity,
    Window, canvas, div, point, px,
};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{FolderId, SpaceId, TabId},
    },
    model::{library::LibrarySection, ui_text::library::LibraryText},
    presentation::library::spaces::{LibrarySpaces, SpaceRowKind},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FadeTextCache, Icon, IconRole, IconView, ProgressRing, TextInput,
    TextInputPolicy,
    tokens::{library::LIBRARY_SPACES, library_panel::PANEL_EASE},
};

use super::colors::LibraryColors;
use crate::{
    ChromeSurface, ShellSession, TextInputSurface,
    chrome::{backdrop::sync_backdrop_surface, gradient_renderer::GradientSurface},
    session::TabDetails,
    workspace::icon_picker::WorkspaceIconPicker,
};

/// How long a dropped card waits for the browser's new order.
const DROP_WAIT: Duration = Duration::from_millis(300);
/// Travel before a pressed tab starts to drag.
const TAB_DRAG_THRESHOLD: f32 = 4.0;

/// A card carried by its handle.
struct CardDrag {
    space: SpaceId,
    from: usize,
    to: usize,
    start_x: Pixels,
    pointer_x: Pixels,
    start_scroll: Pixels,
    dropped: bool,
}

/// A tab pressed in one card, on its way to another.
#[derive(Clone, Copy)]
pub(super) struct TabDrag {
    pub(super) tab: TabId,
    source: SpaceId,
    start: Point<Pixels>,
    pub(super) pointer: Point<Pixels>,
    pub(super) moving: bool,
    pub(super) over: Option<TabDrop>,
}

/// Where the carried tab would land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TabDrop {
    pub(super) space: SpaceId,
    /// Position in the card's visible rows, where the line is drawn.
    pub(super) row: usize,
    /// The browser's index among the Space's tabs.
    index: usize,
}

/// A neighbour making room for the carried card.
#[derive(Clone, Copy)]
struct Shift {
    from: f32,
    to: f32,
    started: Instant,
}

/// What a card keeps between renders.
pub(super) struct CardView {
    pub(super) backdrop: Entity<GradientSurface>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) list_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Positions of the rows shown, in the shared row buffer.
    pub(super) rows: Vec<usize>,
    _drawn: Subscription,
}

pub(super) struct SpacesSection {
    pub(super) session: WeakEntity<ShellSession>,
    pub(super) spaces: LibrarySpaces,
    pub(super) cards: HashMap<SpaceId, CardView>,
    pub(super) titles: RefCell<FadeTextCache>,
    /// Folders opened or closed here only. The sidebar keeps its own state.
    pub(super) folders: HashMap<FolderId, bool>,
    pub(super) renaming: Option<(SpaceId, Entity<TextInput>)>,
    pub(super) icon_picker: Entity<WorkspaceIconPicker>,
    pub(super) hovered_card: Option<SpaceId>,
    icon_space: Option<SpaceId>,
    drag: Option<CardDrag>,
    shifts: HashMap<SpaceId, Shift>,
    drop_wait: Option<Task<()>>,
    pub(super) tab_drag: Option<TabDrag>,
    add_hovered: bool,
    dirty: bool,
    strip: ScrollHandle,
    strip_bounds: Rc<Cell<Bounds<Pixels>>>,
    subscriptions: Vec<Subscription>,
}

impl SpacesSection {
    pub(super) fn new(session: &Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let weak = session.downgrade();
        let (library, sidebar, host) = {
            let session = session.read(cx);
            (
                session.library_signal(),
                session.sidebar_signal(),
                Rc::clone(session.host()),
            )
        };
        let refresh = |this: &mut Self, cx: &mut Context<Self>| {
            this.dirty = true;
            cx.notify();
        };
        let subscriptions = vec![
            cx.observe(&library, move |this, _, cx| refresh(this, cx)),
            cx.observe(&sidebar, move |this, _, cx| refresh(this, cx)),
            cx.subscribe(&sidebar, move |this, _, _: &TabDetails, cx| {
                refresh(this, cx);
            }),
        ];
        let icon_picker = cx.new(|cx| {
            WorkspaceIconPicker::new("library-space-icon", weak.clone(), host, true, false, cx)
        });
        let section = cx.weak_entity();
        icon_picker.update(cx, |picker, _| {
            let chosen = section.clone();
            picker.set_on_selection_changed(move |glyph, cx| {
                let glyph = glyph.to_owned();
                let chosen = chosen.clone();
                cx.defer(move |cx| {
                    let _closed = chosen.update(cx, |this, cx| this.set_icon(&glyph, cx));
                });
            });
            picker.set_on_close(move |cx| {
                let section = section.clone();
                cx.defer(move |cx| {
                    let _closed = section.update(cx, |this, _| this.icon_space = None);
                });
            });
        });
        Self {
            session: weak,
            spaces: LibrarySpaces::default(),
            cards: HashMap::new(),
            titles: RefCell::new(FadeTextCache::with_capacity(256)),
            folders: HashMap::new(),
            renaming: None,
            icon_picker,
            hovered_card: None,
            icon_space: None,
            drag: None,
            shifts: HashMap::new(),
            drop_wait: None,
            tab_drag: None,
            add_hovered: false,
            dirty: true,
            strip: ScrollHandle::new(),
            strip_bounds: Rc::default(),
            subscriptions,
        }
    }

    pub(super) fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, update);
        });
    }

    /// Ends drags and edits that must not outlive the open panel.
    pub(super) fn closing(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.shifts.clear();
        self.tab_drag = None;
        self.renaming = None;
        self.icon_picker.update(cx, WorkspaceIconPicker::close);
        cx.notify();
    }

    /// Ends a rename or drag. Returns whether there was one.
    pub(super) fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.renaming.is_some() || self.drag.is_some() || self.tab_drag.is_some();
        if busy {
            self.renaming = None;
            self.drag = None;
            self.shifts.clear();
            self.tab_drag = None;
            cx.notify();
        }
        busy
    }

    /// Rebuilds rows and backdrops from the session's current state.
    fn sync(
        &mut self,
        session: &Entity<ShellSession>,
        height: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) {
        // A closing panel keeps its last cards while it slides out.
        let library = session.read(cx).store().library();
        if self.dirty && library.open && library.section == LibrarySection::Spaces {
            self.dirty = false;
            let missing: Vec<SpaceId> = session
                .read(cx)
                .store()
                .workspaces()
                .spaces()
                .iter()
                .filter_map(|space| space.id)
                .filter(|id| !self.cards.contains_key(id))
                .collect();
            for id in missing {
                let backdrop = cx.new(|_| GradientSurface::new());
                let drawn = cx.observe(&backdrop, |_, _, cx| cx.notify());
                self.cards.insert(
                    id,
                    CardView {
                        backdrop,
                        scroll: UniformListScrollHandle::new(),
                        list_bounds: Rc::default(),
                        rows: Vec::new(),
                        _drawn: drawn,
                    },
                );
            }
            self.sync_rows(session.read(cx));
        }
        self.sync_backdrops(session, height, scale, cx);
    }

    fn sync_rows(&mut self, session: &ShellSession) {
        let store = session.store();
        let (workspaces, folders) = (store.workspaces(), store.folders());
        self.spaces
            .rebuild(workspaces, folders, store.tabs(), store.multi_page());
        self.cards.retain(|&id, _| workspaces.find(id).is_some());
        self.folders.retain(|&id, _| folders.find(id).is_some());
        let layout: Vec<(SpaceId, std::ops::Range<usize>)> = self
            .spaces
            .cards(workspaces, store.themes(), session.onboarding())
            .filter_map(|card| Some((card.id?, card.first..card.first + card.count)))
            .collect();
        for (id, range) in layout {
            let Some(card) = self.cards.get_mut(&id) else {
                continue;
            };
            card.rows.clear();
            // Rows inside a closed folder are skipped by their depth.
            let mut closed_at: Option<usize> = None;
            for position in range {
                let Some(row) =
                    self.spaces
                        .row_at(position, folders, store.tabs(), store.multi_page())
                else {
                    continue;
                };
                if closed_at.is_some_and(|depth| row.depth > depth) {
                    continue;
                }
                closed_at = None;
                if let SpaceRowKind::Folder { id, .. } = row.kind {
                    let collapsed =
                        self.folders.get(&id).copied().unwrap_or_else(|| {
                            folders.find(id).is_some_and(|folder| folder.collapsed)
                        });
                    if collapsed {
                        closed_at = Some(row.depth);
                    }
                }
                card.rows.push(position);
            }
        }
        // The browser has published the order a dropped card asked for.
        if let Some(drag) = &self.drag
            && drag.dropped
            && workspaces
                .spaces()
                .iter()
                .position(|space| space.id == Some(drag.space))
                == Some(drag.to)
        {
            self.drag = None;
            self.shifts.clear();
            self.drop_wait = None;
        }
    }

    /// Draws each card's own Space theme at the card's size.
    fn sync_backdrops(
        &self,
        session: &Entity<ShellSession>,
        height: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) {
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: f32::from(LIBRARY_SPACES.card_width),
            height,
        };
        let high_contrast = cx.theme().system.high_contrast;
        for (&id, card) in &self.cards {
            let gradient = session.read(cx).space_gradient(Some(id), cx);
            sync_backdrop_surface(
                &card.backdrop,
                gradient,
                area,
                area,
                scale,
                high_contrast,
                cx,
            );
        }
    }

    /// Where the strip starts in the panel's window.
    pub(super) fn strip_origin(&self) -> Point<Pixels> {
        self.strip_bounds.get().origin
    }

    // Name and icon

    pub(super) fn start_rename(
        &mut self,
        space: SpaceId,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("library-space-name", t!("library-space-rename"), cx);
            input.set_policy(TextInputPolicy::inline_rename(), cx);
            input.set_value(name, cx);
            input.select_all(None, cx);
            input
        });
        let section = cx.weak_entity();
        input.update(cx, |input, _| {
            let done = section.clone();
            input.on_submit(move |_, _, cx| {
                let done = done.clone();
                cx.defer(move |cx| {
                    let _closed = done.update(cx, Self::finish_rename);
                });
            });
            input.on_cancel(move |_, _, cx| {
                let section = section.clone();
                cx.defer(move |cx| {
                    let _closed = section.update(cx, |this, cx| {
                        this.renaming = None;
                        cx.notify();
                    });
                });
            });
        });
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
        let blurred = cx.on_blur(&focus, window, |this, _, cx| this.finish_rename(cx));
        self.renaming = Some((space, input));
        self.subscriptions.truncate(2);
        self.subscriptions.push(blurred);
        self.update_session(cx, |session, cx| {
            session.publish_text_input(Some(TextInputSurface::Chrome(ChromeSurface::Library)), cx);
        });
        cx.notify();
    }

    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some((space, input)) = self.renaming.take() else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        if !name.is_empty() {
            self.update_session(cx, move |session, cx| {
                let glyph = session
                    .store()
                    .workspaces()
                    .find(space)
                    .map(|space| space.glyph.clone());
                if let Some(glyph) = glyph {
                    session.edit_library_space(space, &name, &glyph, cx);
                }
            });
        }
        cx.notify();
    }

    pub(super) fn open_icon_picker(
        &mut self,
        space: SpaceId,
        glyph: &str,
        bounds: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.icon_space = Some(space);
        self.icon_picker.update(cx, |picker, cx| {
            picker.set_value(glyph, false, cx);
            picker.keep_open_on_pick();
            picker.open_at(bounds, window, cx);
        });
    }

    fn set_icon(&self, glyph: &str, cx: &mut Context<Self>) {
        let Some(space) = self.icon_space else {
            return;
        };
        let glyph = glyph.to_owned();
        self.update_session(cx, move |session, cx| {
            let name = session
                .store()
                .workspaces()
                .find(space)
                .map(|space| space.name.clone());
            if let Some(name) = name {
                session.edit_library_space(space, &name, &glyph, cx);
            }
        });
    }

    pub(super) fn toggle_folder(&mut self, folder: FolderId, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let collapsed = self.folders.get(&folder).copied().unwrap_or_else(|| {
            session
                .read(cx)
                .store()
                .folders()
                .find(folder)
                .is_some_and(|folder| folder.collapsed)
        });
        self.folders.insert(folder, !collapsed);
        self.dirty = true;
        cx.notify();
    }

    // Card order

    pub(super) fn start_card_drag(&mut self, space: SpaceId, x: Pixels, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let store = session.read(cx).store();
        let Some(from) = store
            .workspaces()
            .spaces()
            .iter()
            .position(|item| item.id == Some(space))
        else {
            return;
        };
        self.shifts.clear();
        self.drop_wait = None;
        self.drag = Some(CardDrag {
            space,
            from,
            to: from,
            start_x: x,
            pointer_x: x,
            start_scroll: self.strip.offset().x,
            dropped: false,
        });
        cx.notify();
    }

    /// How far the carried card has moved, scrolling included.
    fn card_travel(&self, drag: &CardDrag) -> f32 {
        f32::from(drag.pointer_x - drag.start_x)
            + f32::from(drag.start_scroll - self.strip.offset().x)
    }

    fn update_card_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_ref().filter(|drag| !drag.dropped) else {
            return;
        };
        let slot = f32::from(LIBRARY_SPACES.card_width + LIBRARY_SPACES.card_gap);
        let last = self.cards.len().saturating_sub(1) as f32;
        // The card takes a neighbour's place once their centres cross.
        let center = drag.from as f32 + self.card_travel(drag) / slot;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the card count, which is far below the limits"
        )]
        let to = center.round().clamp(0.0, last) as usize;
        if to != drag.to {
            self.retarget_shifts(to, cx);
        }
        cx.notify();
    }

    fn retarget_shifts(&mut self, to: usize, cx: &Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let Some((from, carried)) = self.drag.as_mut().map(|drag| {
            drag.to = to;
            (drag.from, drag.space)
        }) else {
            return;
        };
        let slot = f32::from(LIBRARY_SPACES.card_width + LIBRARY_SPACES.card_gap);
        let now = Instant::now();
        for (index, space) in session
            .read(cx)
            .store()
            .workspaces()
            .spaces()
            .iter()
            .enumerate()
        {
            let Some(id) = space.id.filter(|&id| id != carried) else {
                continue;
            };
            let target = if from < index && index <= to {
                -slot
            } else if to <= index && index < from {
                slot
            } else {
                0.0
            };
            let current = self.shift(id, now, cx).0;
            let settled = self.shifts.get(&id).map_or(0.0, |shift| shift.to);
            if settled.to_bits() != target.to_bits() {
                self.shifts.insert(
                    id,
                    Shift {
                        from: current,
                        to: target,
                        started: now,
                    },
                );
            }
        }
    }

    /// A neighbour's offset now, and whether it is still moving.
    fn shift(&self, id: SpaceId, now: Instant, cx: &Context<Self>) -> (f32, bool) {
        let Some(shift) = self.shifts.get(&id) else {
            return (0.0, false);
        };
        let duration = cx.theme().duration(LIBRARY_SPACES.drag_duration_ms);
        let elapsed = now.saturating_duration_since(shift.started);
        if !cx.theme().animations_enabled(cx) || elapsed >= duration {
            return (shift.to, false);
        }
        let progress = PANEL_EASE.evaluate(elapsed.as_secs_f32() / duration.as_secs_f32());
        (shift.from + (shift.to - shift.from) * progress, true)
    }

    fn finish_card_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if drag.to == drag.from {
            self.drag = None;
            self.shifts.clear();
            cx.notify();
            return;
        }
        drag.dropped = true;
        let (space, to) = (drag.space, drag.to);
        self.update_session(cx, move |session, cx| {
            session.move_library_space(space, to, cx);
        });
        // The cards stay as dropped until the new order arrives, or go back
        // if the browser refused it.
        self.drop_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROP_WAIT).await;
            let _closed = this.update(cx, |this, cx| {
                this.drag = None;
                this.shifts.clear();
                this.drop_wait = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Scrolls the strip while a card or tab is held at one of its ends.
    fn edge_scroll(&mut self, cx: &mut Context<Self>) {
        let pointer = match (&self.drag, &self.tab_drag) {
            (Some(drag), _) if !drag.dropped => drag.pointer_x,
            (None, Some(drag)) if drag.moving => drag.pointer.x,
            _ => return,
        };
        let bounds = self.strip_bounds.get();
        let step = if pointer < bounds.left() + LIBRARY_SPACES.drag_edge {
            LIBRARY_SPACES.drag_step
        } else if pointer > bounds.right() - LIBRARY_SPACES.drag_edge {
            -LIBRARY_SPACES.drag_step
        } else {
            return;
        };
        let offset = self.strip.offset();
        let limit = -self.strip.max_offset().x;
        let next = (offset.x + step).clamp(limit.min(px(0.0)), px(0.0));
        if next != offset.x {
            self.strip.set_offset(point(next, offset.y));
            self.update_card_drag(cx);
            cx.notify();
        }
    }

    // Tabs between cards

    pub(super) fn press_tab(&mut self, tab: TabId, source: SpaceId, position: Point<Pixels>) {
        self.tab_drag = Some(TabDrag {
            tab,
            source,
            start: position,
            pointer: position,
            moving: false,
            over: None,
        });
    }

    /// Whether the press that is ending carried a tab, so it isn't a click.
    pub(super) fn carried_tab(&self) -> bool {
        self.tab_drag.is_some_and(|drag| drag.moving)
    }

    fn drop_target(&self, drag: &TabDrag, slot: Pixels, cx: &Context<Self>) -> Option<TabDrop> {
        let session = self.session.upgrade()?;
        let store = session.read(cx).store();
        let (&space, card) = self
            .cards
            .iter()
            .find(|(_, card)| card.list_bounds.get().contains(&drag.pointer))?;
        if space == drag.source {
            return None;
        }
        let bounds = card.list_bounds.get();
        let scrolled = card.scroll.0.borrow().base_handle.offset().y;
        let at = f32::from(drag.pointer.y - bounds.top() - scrolled) / f32::from(slot);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the card's row count"
        )]
        let mut row = at.round().clamp(0.0, card.rows.len() as f32) as usize;
        // Loose tabs only go among other loose tabs, below folders and pins.
        let mut index = None;
        while row < card.rows.len() {
            let position = *card.rows.get(row)?;
            let value =
                self.spaces
                    .row_at(position, store.folders(), store.tabs(), store.multi_page())?;
            if let SpaceRowKind::Tab {
                index: place,
                movable: true,
                ..
            } = value.kind
            {
                index = Some(place);
                break;
            }
            row += 1;
        }
        let index = match index {
            Some(index) => index,
            None => {
                self.spaces
                    .cards(
                        store.workspaces(),
                        store.themes(),
                        session.read(cx).onboarding(),
                    )
                    .find(|card| card.id == Some(space))?
                    .tab_count
            }
        };
        store.library_tab_drop(drag.tab, space, index)?;
        Some(TabDrop { space, row, index })
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // The release happened outside every window that reports it.
            if self.tab_drag.take().is_some() {
                cx.notify();
            }
            if self.drag.as_ref().is_some_and(|drag| !drag.dropped) {
                self.finish_card_drag(cx);
            }
            return;
        }
        if let Some(drag) = self.drag.as_mut().filter(|drag| !drag.dropped) {
            drag.pointer_x = event.position.x;
            self.update_card_drag(cx);
            return;
        }
        let Some(mut drag) = self.tab_drag else {
            return;
        };
        drag.pointer = event.position;
        let travel = drag.pointer - drag.start;
        drag.moving |= f32::from(travel.x).hypot(f32::from(travel.y)) > TAB_DRAG_THRESHOLD;
        if drag.moving {
            let slot = super::space_card::row_slot(cx);
            drag.over = self.drop_target(&drag, slot, cx);
            cx.notify();
        }
        self.tab_drag = Some(drag);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.release(cx);
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|drag| !drag.dropped) {
            self.finish_card_drag(cx);
        }
        let Some(drag) = self.tab_drag else {
            return;
        };
        if let Some(over) = drag.over.filter(|_| drag.moving) {
            self.update_session(cx, move |session, cx| {
                session.move_library_tab(drag.tab, over.space, over.index, cx);
            });
        }
        // The row's click arrives after this release and still has to see
        // that the press carried it.
        let section = cx.weak_entity();
        cx.defer(move |cx| {
            let _closed = section.update(cx, |this, cx| {
                this.tab_drag = None;
                cx.notify();
            });
        });
    }

    fn render_add(&self, left: f32, colors: LibraryColors, cx: &Context<Self>) -> gpui::AnyElement {
        let size = LIBRARY_SPACES.add_size;
        div()
            .id("library-space-add")
            .role(Role::Button)
            .aria_label(t!("library-space-create"))
            .absolute()
            .left(px(left))
            .top_0()
            .h_full()
            .w(size)
            .flex()
            .items_center()
            .child(
                div()
                    .id("library-space-add-badge")
                    .relative()
                    .size(size)
                    .rounded_full()
                    .bg(colors.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.add_hovered = *hovered;
                        cx.notify();
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_session(cx, ShellSession::create_library_space);
                    }))
                    .when(self.add_hovered, |el| {
                        el.child(div().absolute().inset_0().child(ProgressRing {
                            size,
                            stroke: super::space_card::ADD_RING_STROKE,
                            track: colors.accent,
                            fill: colors.text,
                            progress: 1.0,
                            turn: 0.0,
                        }))
                    })
                    .child(
                        IconView::new(Icon::Role(IconRole::Add))
                            .size(LIBRARY_SPACES.icon_size)
                            .color(LIBRARY_SPACES.add_ink),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SpacesSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let session = entity.read(cx);
        let colors = LibraryColors::resolve(session, cx);
        let block = LIBRARY_SPACES.card_block_padding;
        let height = (session.library_layout().bounds.height - f32::from(block) * 2.0).max(0.0);
        self.sync(&entity, height, window.scale_factor(), cx);

        self.edge_scroll(cx);
        let session = entity.read(cx);
        let store = session.store();
        let slot = f32::from(LIBRARY_SPACES.card_width + LIBRARY_SPACES.card_gap);
        let start = f32::from(LIBRARY_SPACES.card_padding);
        let now = Instant::now();
        let mut moving = self.drag.as_ref().is_some_and(|drag| !drag.dropped) || self.carried_tab();
        let mut carried = None;
        let mut children = Vec::with_capacity(self.cards.len() + 1);
        let mut count = 0;
        for (index, card) in self
            .spaces
            .cards(store.workspaces(), store.themes(), session.onboarding())
            .enumerate()
        {
            count += 1;
            let Some(id) = card.id else {
                continue;
            };
            let base = start + slot * index as f32;
            let drag = self.drag.as_ref().filter(|drag| drag.space == id);
            let left = if let Some(drag) = drag {
                if drag.dropped {
                    start + slot * drag.to as f32
                } else {
                    base + self.card_travel(drag)
                }
            } else {
                let (offset, shifting) = self.shift(id, now, cx);
                moving |= shifting;
                base + offset
            };
            let element = self.render_card(&card, id, left, height, drag.is_some(), session, cx);
            // The carried card is painted last, above its neighbours.
            if drag.is_some() {
                carried = Some(element);
            } else {
                children.push(element);
            }
        }
        children.extend(carried);
        let add = store
            .library()
            .capabilities
            .edit_spaces
            .then(|| self.render_add(start + slot * count as f32, colors, cx));
        let width = self.spaces.width();
        let ghost = self.render_ghost(session, cx);
        if moving {
            window.request_animation_frame();
        }
        let bounds = Rc::clone(&self.strip_bounds);
        div()
            .id("library-spaces")
            .role(Role::List)
            .aria_label(kr_i18n::text(LibraryText::LibrarySpaces.fluent_id()))
            .relative()
            .size_full()
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(
                canvas(
                    move |area, window, _| bounds.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .id("library-spaces-strip")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.strip)
                    .child(
                        div().relative().flex_none().w(px(width)).h_full().child(
                            div()
                                .absolute()
                                .top(block)
                                .left_0()
                                .w_full()
                                .h(px(height))
                                .children(children)
                                .children(add),
                        ),
                    ),
            )
            .children(ghost)
            .into_any_element()
    }
}
