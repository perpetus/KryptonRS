//! Mountable per-surface chrome root view shared between `kr_preview` and
//! `kr_embed`.
//!
//! Each surface separates its steady content subtree ([`ChromeSurfaceContent`],
//! mounted as a `.cached(...)` definite-size entity) from the lightweight
//! animated reveal wrapper ([`ChromeRoot`]). The compositor runs compact-mode
//! slides on a window of their own. Where it can't, `on_next_frame` notifies only
//! the outer wrapper so the inner backdrop, sidebar, tab list, and toolbar are
//! never re-rendered or re-laid-out per animation frame.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, DispatchPhase, Div, Entity, EventEmitter, IntoElement, KeyDownEvent,
    Pixels, Point, Render, ScrollEvent, StyleRefinement, Subscription, SubtreeTransform, Task,
    Window, canvas, div, point, px, transformed,
};
use kr_core::{
    core::geometry::Rect,
    layout::{drawn_captions::CaptionHome, shell_layout::ShellLayout},
    model::{
        layout::{TabLayout, ToolbarLayout},
        window::{AnchorTarget, Element},
    },
};
use kr_ui::{
    ActiveTheme as _, FadeTextCache, focus_stop,
    tokens::{
        chrome::COMPACT,
        library_panel::{PANEL_IDLE_SECS, SIDEBAR_FADE_SCALE},
    },
};

use crate::{
    ChromeSurface, ShellSession,
    assistant::{
        StartPageView,
        page_under::{floats_over_cover, page_under},
    },
    chat_panel::ChatView,
    chrome::{
        backdrop::{ThemeBackdropView, core_color_to_rgba},
        floating::{FloatingChrome, bar_in_island, bar_radius},
        keyboard::{self, SurfaceEdges},
        reveal::{ChromeRevealState, RevealMotion, RevealSample},
        reveal_material::{BarFill, BarPlace},
        reveal_slide::{RevealSlide, SlidingReveal},
        window_corners::{browser_window_radius, surface_corners},
    },
    header::{
        ToolbarColors, drawn_captions, quick_bar::QuickBar, seamless_motion::SeamlessBandMotion,
        top_chrome::render_top_chrome,
    },
    host::forward_unhandled_root_key,
    library::LibraryPanel,
    onboarding::OnboardingView,
};

/// Whether Only Sidebar's revealed top caption strip borrows `ToolbarReveal`
/// (`shell_view.cpp:623-628`).
fn is_caption_bar(layout: &ShellLayout) -> bool {
    layout.toolbar_layout == ToolbarLayout::Single
        && !layout.caption_strip.is_empty()
        && !layout.quick
}

/// Mounts one [`ChromeSurface`] backed by a shared [`ShellSession`].
///
/// Both `kr_preview` (in one top-level window) and `kr_embed` (in hosted child
/// HWNDs) mount the exact same [`ChromeRoot`] views.
pub fn mount_chrome(
    session: &Entity<ShellSession>,
    surface: ChromeSurface,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ChromeRoot> {
    window.set_context_entity(session.entity_id(), cx);
    crate::chrome::text_menu::install(window, session.downgrade(), cx);
    if kr_ui::composition_layer::system_composition_enabled() {
        drop(window.enable_system_composition());
    }
    cx.new(|cx| ChromeRoot::new(session.clone(), surface, cx))
}

/// Steady inner content entity for one [`ChromeSurface`].
///
/// Notified strictly on real session, backdrop, or tab/space changes — never on
/// compact reveal animation frames. Mounted via `.cached(...)` with definite
/// pixel dimensions from `ShellLayout` so `gpui-fast` retains its layout and
/// paint across every frame of a reveal slide.
struct ChromeSurfaceContent {
    session: Entity<ShellSession>,
    surface: ChromeSurface,
    address_fade: FadeTextCache,
    seamless_band: SeamlessBandMotion,
    /// Created on first open and dropped once the Library has idled.
    library: Option<Entity<LibraryPanel>>,
    /// The quick window's bar, which stands in for the toolbar.
    quick_bar: Option<Entity<QuickBar>>,
    /// The layout of the floating toolbar while it was last open.
    open_toolbar: Option<ShellLayout>,
    _subscriptions: Vec<Subscription>,
}

impl ChromeSurfaceContent {
    fn new(session: Entity<ShellSession>, surface: ChromeSurface, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::with_capacity(2);
        let (backdrop, surface_signal) = {
            let guard = session.read(cx);
            let signal = match surface {
                ChromeSurface::Sidebar | ChromeSurface::SidebarReveal => guard.sidebar_signal(),
                ChromeSurface::Toolbar | ChromeSurface::ToolbarReveal => guard.toolbar_signal(),
                ChromeSurface::Library => guard.library_signal(),
                ChromeSurface::Onboarding => guard.onboarding_signal(),
                ChromeSurface::StartPage => guard.start_page_signal(),
                ChromeSurface::Chat(_) => guard.chat_signal(),
            };
            (guard.backdrop_entity(surface), signal)
        };
        subscriptions.push(cx.observe(&surface_signal, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&backdrop, |_, _, cx| cx.notify()));
        if surface == ChromeSurface::Sidebar {
            let motion = session.read(cx).library_motion();
            subscriptions.push(cx.observe(&motion, |_, _, cx| cx.notify()));
        }

        Self {
            session,
            surface,
            address_fade: FadeTextCache::with_capacity(2),
            seamless_band: SeamlessBandMotion::default(),
            library: None,
            quick_bar: None,
            open_toolbar: None,
            _subscriptions: subscriptions,
        }
    }

    fn library_panel(&mut self, cx: &mut Context<Self>) -> Entity<LibraryPanel> {
        let session = &self.session;
        self.library
            .get_or_insert_with(|| cx.new(|cx| LibraryPanel::new(session, cx)))
            .clone()
    }

    /// The panel over its own backdrop, which fills the whole window. The root
    /// clips both to the width it shows.
    fn render_library(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.session.read(cx).library_layout();
        let backdrop = self.render_backdrop(cx);
        let panel = self.library_panel(cx).cached(
            StyleRefinement::default()
                .w(px(layout.bounds.width.max(0.0)))
                .h(px(layout.bounds.height.max(0.0))),
        );
        let theme = cx.theme();
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.chrome_ink.text)
            .children(backdrop)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .map(|el| {
                        if layout.on_right {
                            el.right_0()
                        } else {
                            el.left_0()
                        }
                    })
                    .child(panel),
            )
            .into_any_element()
    }

    fn render_sidebar_contents(&self, cx: &Context<Self>) -> AnyElement {
        let (layout, sidebar_entity, splitter_entity) = {
            let s = self.session.read(cx);
            (s.sidebar_layout(), s.sidebar_entity(), s.splitter_entity())
        };

        let sidebar_view = sidebar_entity.cached(
            StyleRefinement::default()
                .w(px(layout.sidebar.width.max(0.0)))
                .h(px(layout.sidebar.height.max(0.0))),
        );

        div()
            .relative()
            .size_full()
            .child(sidebar_view)
            .child(splitter_entity)
            .into_any_element()
    }

    /// The window buttons in the sidebar's top row or over the page's top edge.
    fn render_captions(&self, home: CaptionHome, cx: &Context<Self>) -> Option<Div> {
        let session = self.session.read(cx);
        let layout = session.layout();
        let surface = if home == CaptionHome::Sidebar {
            session.sidebar_layout().sidebar
        } else {
            layout.caption_strip
        };
        let theme = cx.theme();
        let colors =
            ToolbarColors::resolve(theme, None, false).blend_ink(session.control_ink(cx).0);
        drawn_captions::render(
            home,
            surface,
            session,
            &self.session.downgrade(),
            colors,
            theme,
        )
    }

    fn render_quick_bar(&mut self, layout: &ShellLayout, cx: &mut Context<Self>) -> AnyElement {
        let session = &self.session;
        self.quick_bar
            .get_or_insert_with(|| cx.new(|cx| QuickBar::new(session, cx)))
            .clone()
            .cached(
                StyleRefinement::default()
                    .w(px(layout.toolbar.width.max(0.0)))
                    .h(px(layout.toolbar.height.max(0.0))),
            )
            .into_any_element()
    }

    /// The layout to draw the toolbar with. A floating bar beside vertical tabs
    /// keeps its open one until it is gone: the hidden layout only has the strip
    /// that brings it back, which its controls don't fit into.
    fn toolbar_layout(&mut self, layout: &ShellLayout) -> ShellLayout {
        if self.surface != ChromeSurface::ToolbarReveal || layout.tabs != TabLayout::Vertical {
            return *layout;
        }
        if layout.toolbar_visible && layout.toolbar_overlays {
            self.open_toolbar = Some(*layout);
        }
        self.open_toolbar.unwrap_or(*layout)
    }

    fn render_toolbar_contents(
        &mut self,
        layout: &ShellLayout,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let layout = self.toolbar_layout(layout);
        let (browser, nav, seamless_color, horizontal_strip, library_sprite, animate) = {
            let session = self.session.read(cx);
            (
                Rc::clone(session.browser()),
                session.nav_state().clone(),
                session.seamless_page_color(),
                session.horizontal_strip_entity(),
                session.sidebar_entity().read(cx).library_sprite(),
                session.presented()
                    && session
                        .store()
                        .window()
                        .window
                        .flags
                        .has(kr_core::model::window::WindowFlag::Active),
            )
        };

        let theme = cx.theme();
        let requested = (layout.seamless_toolbar
            && !theme.system.high_contrast
            && !layout.seamless_band.is_empty())
        .then(|| seamless_color.map_or(theme.palette.page_background, core_color_to_rgba));
        let duration = if animate && theme.animations_enabled(cx) {
            theme.duration(theme.motion.seamless_toolbar_ms)
        } else {
            Duration::ZERO
        };
        let seamless_fill = self.seamless_band.sample(requested, duration, window);
        let (workspace_ink, changing_ink) = self.session.read(cx).control_ink(cx);
        if changing_ink {
            window.request_animation_frame();
        }
        render_top_chrome(
            &browser,
            &layout,
            &nav,
            &horizontal_strip,
            library_sprite,
            seamless_color,
            seamless_fill,
            &mut self.address_fade,
            workspace_ink,
            window,
            cx,
        )
    }

    fn render_backdrop(&self, cx: &App) -> Option<ThemeBackdropView> {
        let session = self.session.read(cx);
        if session.backdrop_unpainted(self.surface) {
            return None;
        }
        let gradient = session.active_gradient(cx);
        let base = core_color_to_rgba(gradient.base);
        let client = session.window_state().client;
        let region = session.region_for(self.surface);
        let texture = session.workspace_texture();
        let entity = session.backdrop_entity(self.surface);
        let swipe = session.swipe_layer(self.surface, cx);
        Some(
            ThemeBackdropView::new(
                entity,
                base,
                client,
                region,
                texture,
                matches!(
                    self.surface,
                    ChromeSurface::Sidebar | ChromeSurface::Toolbar
                ),
            )
            .with_swipe(swipe, self.session.downgrade()),
        )
    }
}

impl Render for ChromeSurfaceContent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let font_family = theme.typography.family.clone();
        let font_size = theme.scale_font(theme.typography.size);
        let text_color = theme.chrome_ink.text;

        match self.surface {
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal => {
                let backdrop = self.render_backdrop(cx);
                let contents = self.render_sidebar_contents(cx);
                // The open Library fades the docked sidebar over its backdrop.
                let fade = if self.surface == ChromeSurface::Sidebar {
                    let motion = self.session.read(cx).library_motion();
                    motion.read(cx).sidebar_fade()
                } else {
                    0.0
                };
                let contents = if fade > 0.0 {
                    transformed(
                        contents,
                        SubtreeTransform {
                            scale: 1.0 - SIDEBAR_FADE_SCALE * fade,
                            opacity: 1.0 - fade,
                            ..SubtreeTransform::default()
                        },
                    )
                    .into_any_element()
                } else {
                    contents
                };
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .font_family(font_family)
                    .text_size(font_size)
                    .text_color(text_color)
                    .children(backdrop)
                    .child(contents)
                    // The Library opens below them, so they don't fade with the sidebar.
                    .children(self.render_captions(CaptionHome::Sidebar, cx))
                    .into_any_element()
            }
            ChromeSurface::Toolbar | ChromeSurface::ToolbarReveal => {
                let layout = self.session.read(cx).layout();
                let backdrop = self.render_backdrop(cx);
                let caption_only = self.surface == ChromeSurface::ToolbarReveal
                    && layout.toolbar_layout == ToolbarLayout::Single;
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .font_family(font_family)
                    .text_size(font_size)
                    .text_color(text_color)
                    .children(backdrop)
                    .when(caption_only, |el| {
                        el.children(self.render_captions(CaptionHome::Strip, cx))
                    })
                    .when(!caption_only, |el| {
                        el.child(if layout.quick {
                            self.render_quick_bar(&layout, cx)
                        } else {
                            if layout.tabs != TabLayout::Vertical {
                                let sidebar = self.session.read(cx).sidebar_entity();
                                sidebar.update(cx, |sidebar, cx| {
                                    sidebar.sync_library_sprite_colors(window, cx);
                                });
                            }
                            self.render_toolbar_contents(&layout, window, cx)
                        })
                    })
                    .into_any_element()
            }
            ChromeSurface::Library => self.render_library(cx),
            // Their roots draw a view of their own.
            ChromeSurface::Onboarding | ChromeSurface::StartPage | ChromeSurface::Chat(_) => {
                div().into_any_element()
            }
        }
    }
}

/// Keeps the pointer off chrome that is on its way out.
fn input_shield() -> Div {
    div().absolute().inset_0().occlude()
}

/// Events emitted by [`ChromeRoot`] after a compact reveal transition settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeRootEvent {
    /// Emitted once after a reveal surface settles at `visible` (no animation active).
    RevealSettled {
        /// Whether the reveal surface is visible after settling.
        visible: bool,
    },
    /// The closed Library has gone unused long enough to give its window back.
    LibraryIdle,
}

/// View rendering one [`ChromeSurface`] over its own client rectangle.
///
/// For reveal surfaces (`SidebarReveal`, `ToolbarReveal`), this view only owns
/// the lightweight slide/opacity/clip animation wrapper around a `.cached(...)`
/// [`ChromeSurfaceContent`] entity so animation frames never rebuild the inner
/// chrome subtree.
pub struct ChromeRoot {
    session: Entity<ShellSession>,
    surface: ChromeSurface,
    content: Entity<ChromeSurfaceContent>,
    reveal: ChromeRevealState,
    slide: RevealSlide,
    settled_visible: Option<bool>,
    /// Retained geometry of the last active `ToolbarReveal` bar so its retract
    /// animation keeps the outgoing surface dimensions after the layout clears
    /// (`shell_view.cpp:748-750`).
    last_toolbar_bar: Rect,
    last_toolbar_island: Rect,
    last_toolbar_flush: bool,
    edges: SurfaceEdges,
    library_open: bool,
    library_wants_focus: bool,
    library_idle: Option<Task<()>>,
    /// First-run setup, on its own surface only.
    onboarding: Option<Entity<OnboardingView>>,
    /// The new tab page, on its own surface only.
    start_page: Option<Entity<StartPageView>>,
    /// A part of the chat, on its own surface only.
    chat: Option<ChatView>,
    _library_motion: Option<Subscription>,
    _session_subscription: Subscription,
    _cover: Option<Subscription>,
}

impl EventEmitter<ChromeRootEvent> for ChromeRoot {}

impl SlidingReveal for ChromeRoot {
    fn reveal(&self) -> &ChromeRevealState {
        &self.reveal
    }
}

impl ChromeRoot {
    fn new(session: Entity<ShellSession>, surface: ChromeSurface, cx: &mut Context<Self>) -> Self {
        let initial_motion = match surface {
            ChromeSurface::ToolbarReveal => RevealMotion::Clip,
            ChromeSurface::Sidebar => RevealMotion::DockSlide,
            ChromeSurface::Toolbar
            | ChromeSurface::SidebarReveal
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => RevealMotion::SidebarSlide,
        };
        let content = cx.new(|cx| ChromeSurfaceContent::new(session.clone(), surface, cx));
        let session_subscription = cx.observe(&session, |this, _, cx| {
            this.sync_reveal(cx);
            cx.notify();
        });

        let library_motion = matches!(
            surface,
            ChromeSurface::Library | ChromeSurface::SidebarReveal
        )
        .then(|| {
            let motion = session.read(cx).library_motion();
            cx.observe(&motion, |this, _, cx| {
                this.sync_library(cx);
                cx.notify();
            })
        });

        let onboarding = (surface == ChromeSurface::Onboarding)
            .then(|| cx.new(|cx| OnboardingView::new(session.clone(), cx)));
        let start_page = (surface == ChromeSurface::StartPage)
            .then(|| cx.new(|cx| StartPageView::new(session.clone(), cx)));
        let chat = if let ChromeSurface::Chat(part) = surface {
            Some(ChatView::new(part, &session, cx))
        } else {
            None
        };

        // A floating bar draws the page that lies under it.
        let cover = matches!(
            surface,
            ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal
        )
        .then(|| {
            let ground = session.read(cx).backdrop_entity(ChromeSurface::StartPage);
            cx.observe(&ground, |_, _, cx| cx.notify())
        });

        let mut root = Self {
            session,
            surface,
            content,
            reveal: ChromeRevealState::new(initial_motion),
            slide: RevealSlide::default(),
            settled_visible: None,
            last_toolbar_bar: Rect::default(),
            last_toolbar_island: Rect::default(),
            last_toolbar_flush: false,
            edges: SurfaceEdges::new(cx),
            library_open: false,
            library_wants_focus: false,
            library_idle: None,
            onboarding,
            start_page,
            chat,
            _library_motion: library_motion,
            _session_subscription: session_subscription,
            _cover: cover,
        };
        root.sync_reveal(cx);
        root.sync_library(cx);
        root
    }

    /// Which chrome surface this root renders.
    #[must_use]
    pub const fn surface(&self) -> ChromeSurface {
        self.surface
    }

    /// Puts the window's material behind a slide-out bar and says what the
    /// bar paints itself. `hidden` is where its slide starts or ends.
    fn place_material(
        &mut self,
        bar: BarPlace,
        hidden: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> BarFill {
        let material = self.session.read(cx).reveal_material();
        let overlay = cx.theme().palette.overlay;
        let showed = self.slide.material.shows();
        let fill = self
            .slide
            .material
            .place(material, overlay, bar, window, cx);
        if !showed && self.slide.material.shows() {
            self.slide.carry_material(&self.reveal, hidden);
        }
        fill
    }

    /// Tells a reveal root that its window holds no other surface, which lets
    /// the compositor slide the whole window.
    pub const fn set_owns_window(&mut self) {
        self.slide.owns_window = true;
    }

    /// Whether this reveal root has finished sliding in and stays shown. The
    /// native caption buttons wait for it (`shell_view.cpp:4048-4061`).
    #[must_use]
    pub const fn reveal_settled_shown(&self) -> bool {
        matches!(self.settled_visible, Some(true))
    }

    fn sync_reveal(&mut self, cx: &Context<Self>) {
        if !matches!(
            self.surface,
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal
        ) {
            return;
        }
        let session = self.session.read(cx);
        let layout = session.layout();
        let (revealed, motion) = match self.surface {
            ChromeSurface::Sidebar => (
                layout.sidebar_visible && !layout.sidebar_overlays,
                RevealMotion::DockSlide,
            ),
            ChromeSurface::SidebarReveal => (
                layout.sidebar_visible && layout.sidebar_overlays,
                RevealMotion::SidebarSlide,
            ),
            ChromeSurface::ToolbarReveal => {
                let caption_bar = is_caption_bar(&layout);
                let revealed = (layout.toolbar_visible && layout.toolbar_overlays) || caption_bar;
                let motion = if layout.horizontal_compact() {
                    RevealMotion::TopSlide
                } else {
                    RevealMotion::Clip
                };
                (revealed, motion)
            }
            ChromeSurface::Toolbar
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => return,
        };
        // The docked sidebar only slides after a click, and one that the
        // layout doesn't keep for a slide out is gone at once.
        let slides = match self.surface {
            ChromeSurface::Sidebar if revealed => session.sidebar_docks(),
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal if !revealed => {
                session.sidebar_leaving() == Some(self.surface)
            }
            ChromeSurface::Sidebar
            | ChromeSurface::SidebarReveal
            | ChromeSurface::Toolbar
            | ChromeSurface::ToolbarReveal
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => true,
        };
        let covered = if self.surface == ChromeSurface::SidebarReveal {
            session.library_motion().read(cx).sidebar_fade()
        } else {
            0.0
        };
        let theme = cx.theme();
        let animate = slides && theme.animations_enabled(cx);
        let scale = theme.customization.motion_speed.scale();
        if self
            .reveal
            .set_revealed(revealed, motion, covered, animate, scale)
        {
            self.settled_visible = None;
            self.slide.restart();
        }
    }

    fn step_reveal(&mut self, sample: RevealSample, window: &Window, cx: &Context<Self>) {
        let weak = cx.entity().downgrade();
        if self.slide.running() {
            self.settled_visible = None;
        } else if sample.animating {
            self.settled_visible = None;
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            });
        } else if Some(sample.visible) != self.settled_visible {
            let visible = sample.visible;
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |this, cx| {
                    let current = this.reveal.sample();
                    if !current.animating
                        && current.visible == visible
                        && this.settled_visible != Some(visible)
                    {
                        this.settled_visible = Some(visible);
                        cx.emit(ChromeRootEvent::RevealSettled { visible });
                        this.put_sidebar_away(cx);
                    }
                }));
            });
        }
    }

    /// Lets the layout go that a sidebar kept for its way out.
    fn put_sidebar_away(&self, cx: &mut Context<Self>) {
        let surface = Some(self.surface);
        if self.reveal.is_revealed() || self.session.read(cx).sidebar_leaving() != surface {
            return;
        }
        self.session.update(cx, ShellSession::put_sidebar_away);
    }

    /// Follows the Library opening and closing.
    fn sync_library(&mut self, cx: &mut Context<Self>) {
        if self.surface != ChromeSurface::Library {
            return;
        }
        let motion = self.session.read(cx).library_motion();
        let open = motion.read(cx).is_open();
        if open == self.library_open {
            return;
        }
        self.library_open = open;
        self.library_wants_focus = open;
        self.settled_visible = None;
        if open {
            self.library_idle = None;
            return;
        }
        if let Some(panel) = self.content.read(cx).library.clone() {
            panel.update(cx, LibraryPanel::closing);
        }
        self.library_idle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(PANEL_IDLE_SECS))
                .await;
            let _dropped = this.update(cx, |this, cx| {
                this.library_idle = None;
                this.content.update(cx, |content, _| content.library = None);
                this.session
                    .update(cx, ShellSession::release_library_backdrop);
                cx.emit(ChromeRootEvent::LibraryIdle);
            });
        }));
    }

    /// Drives the slide from this window's frames, then reports its end.
    fn step_library(&self, window: &Window, cx: &Context<Self>) {
        let motion = self.session.read(cx).library_motion();
        let now = *motion.read(cx);
        if now.moving() {
            window.on_next_frame(move |_, cx| {
                let scale = cx.theme().customization.motion_speed.scale();
                motion.update(cx, |motion, cx| {
                    cx.notify();
                    motion.advance(Instant::now(), scale);
                });
            });
            return;
        }
        let visible = now.visible();
        if self.settled_visible == Some(visible) {
            return;
        }
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let current = *motion.read(cx);
            if current.moving() || current.visible() != visible {
                return;
            }
            let _settled = weak.update(cx, |this, cx| {
                if this.settled_visible != Some(visible) {
                    this.settled_visible = Some(visible);
                    cx.emit(ChromeRootEvent::RevealSettled { visible });
                }
            });
        });
    }

    fn render_library(&mut self, window: &Window, cx: &Context<Self>) -> AnyElement {
        self.step_library(window, cx);
        let (motion, region, on_right) = {
            let session = self.session.read(cx);
            (
                *session.library_motion().read(cx),
                session.library_region(),
                session.library_layout().on_right,
            )
        };
        if !motion.visible() || region.is_empty() {
            return div().into_any_element();
        }
        if std::mem::take(&mut self.library_wants_focus) {
            let content = self.content.clone();
            window.on_next_frame(move |window, cx| {
                let panel = content.update(cx, ChromeSurfaceContent::library_panel);
                panel.update(cx, |panel, cx| panel.focus(window, cx));
            });
        }
        let width = motion.shown_width();
        let travel = width * (1.0 - motion.progress());
        let session = self.session.clone();
        let place = |el: Div| {
            if on_right { el.right_0() } else { el.left_0() }
        };
        div()
            .id("chrome-library")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_hover(move |hovered, _, cx| {
                session.update(cx, |s, cx| {
                    s.set_surface_hover(ChromeSurface::Library, *hovered, cx);
                });
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(width))
                    .overflow_hidden()
                    .map(|el| {
                        if on_right {
                            el.right(px(-travel))
                        } else {
                            el.left(px(-travel))
                        }
                    })
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .map(place)
                            .child(self.cached_content(region.width, region.height)),
                    ),
            )
            .into_any_element()
    }

    fn cached_content(&self, width: f32, height: f32) -> impl IntoElement {
        self.content.clone().cached(
            StyleRefinement::default()
                .w(px(width.max(0.0)))
                .h(px(height.max(0.0))),
        )
    }

    /// Keeps the sidebar listening to a swipe that pulls the Library in.
    ///
    /// The panel pushes the sidebar out from under the pointer, and a scroll
    /// only reaches what is there. Without this the sidebar would miss the lift
    /// and leave the panel halfway.
    fn library_swipe_capture(&self) -> impl IntoElement + use<> {
        let session = self.session.downgrade();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let sidebar = session.upgrade().and_then(|session| {
                        let session = session.read(cx);
                        session.library_swiping().then(|| session.sidebar_entity())
                    });
                    if let Some(sidebar) = sidebar {
                        sidebar.update(cx, |sidebar, cx| {
                            sidebar.on_scroll_wheel(event, window, cx);
                        });
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The surfaces whose controls Tab walks through and out of to the page.
    const fn is_steady_chrome(&self) -> bool {
        matches!(
            self.surface,
            ChromeSurface::Sidebar
                | ChromeSurface::Toolbar
                | ChromeSurface::SidebarReveal
                | ChromeSurface::ToolbarReveal
                | ChromeSurface::Chat(_)
        )
    }

    /// Gives the keyboard to the control the host names
    /// (`ShellView::TryNativeFocus`, `shell_view.cpp:1672-1690`).
    pub fn focus_target(&self, target: AnchorTarget, window: &mut Window, cx: &mut Context<Self>) {
        focus_stop::note_focus_arrived(window, cx);
        let sidebar = matches!(
            self.surface,
            ChromeSurface::Sidebar | ChromeSurface::SidebarReveal
        );
        if let Some(control) = keyboard::control_id(target, sidebar) {
            focus_stop::request_focus(control, window, cx);
            return;
        }
        let tab = match target {
            AnchorTarget::Tab(id) => Some(id),
            AnchorTarget::Element(Element::Toolbar) => {
                self.edges.enter(window, cx);
                return;
            }
            AnchorTarget::Element(_) | AnchorTarget::Action(_) => None,
        };
        let session = self.session.read(cx);
        if session.layout().tabs == TabLayout::Vertical {
            let sidebar = session.sidebar_entity();
            sidebar.update(cx, |sidebar, cx| sidebar.focus_tab(tab, window, cx));
        } else {
            let strip = session.horizontal_strip_entity();
            strip.update(cx, |strip, cx| strip.focus_tab(tab, window, cx));
        }
    }

    /// Takes the focus rectangle away once the page has the keyboard.
    pub fn release_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.read(cx).text_input_focused() {
            focus_stop::release_focus(window, cx);
        }
    }

    fn on_unhandled_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_steady_chrome() && self.edges.on_key_down(event, &self.session, window, cx) {
            cx.stop_propagation();
            return;
        }
        let (host, text_input_focused) = {
            let session = self.session.read(cx);
            (Rc::clone(session.host()), session.text_input_focused())
        };
        forward_unhandled_root_key(&*host, event, text_input_focused, false, cx);
    }
}

impl Render for ChromeRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surface = self.render_surface(window, cx);
        self.inside_window_corners(surface, cx)
    }
}

impl ChromeRoot {
    /// Keeps a surface with a window of its own inside the browser window's
    /// corners, where Krypton draws those.
    fn inside_window_corners(&self, surface: AnyElement, cx: &App) -> AnyElement {
        if !self.slide.owns_window {
            return surface;
        }
        let session = self.session.read(cx);
        let region = match self.surface {
            ChromeSurface::SidebarReveal => session.sidebar_layout().sidebar_island,
            // Kept while the bar slides out.
            ChromeSurface::ToolbarReveal => self.last_toolbar_island,
            ChromeSurface::Sidebar
            | ChromeSurface::Toolbar
            | ChromeSurface::Library
            | ChromeSurface::Onboarding
            | ChromeSurface::StartPage
            | ChromeSurface::Chat(_) => session.region_for(self.surface),
        };
        let radius = browser_window_radius(session.resolved_theme(cx));
        let Some(corners) = surface_corners(&session.window_state(), region, radius) else {
            return surface;
        };
        div()
            .size_full()
            .overflow_hidden()
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_br(corners.bottom_right)
            .rounded_bl(corners.bottom_left)
            .child(surface)
            .into_any_element()
    }

    fn render_surface(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let show_shadows = cx.theme().customization.show_shadows;
        let layout = self.session.read(cx).layout();

        match self.surface {
            ChromeSurface::Sidebar => {
                // Only a window that moves as a whole slides in: its controls
                // are measured where they end up.
                if self.reveal.is_revealed() && !self.slide.has_compositor(window) {
                    self.reveal.finish();
                }
                let sample = self.reveal.sample();
                let session = self.session.read(cx);
                let layout = session.sidebar_layout();
                let hidden_dx = if layout.sidebar_on_right {
                    layout.sidebar.width
                } else {
                    -layout.sidebar.width
                };
                let leaving = !self.reveal.is_revealed();
                // Over the page, the window's own backdrop isn't behind it.
                let floor = (leaving && session.backdrop_unpainted(self.surface))
                    .then(|| core_color_to_rgba(session.active_gradient(cx).base));
                let away = self.slide.draw(
                    &self.reveal,
                    sample,
                    0.0,
                    point(px(hidden_dx), px(0.0)),
                    window,
                    cx,
                );
                self.step_reveal(sample, window, cx);
                if !sample.visible {
                    return div().into_any_element();
                }
                div()
                    .size_full()
                    .overflow_hidden()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .child(self.edges.start())
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .left(px(hidden_dx * away))
                            .when_some(floor, Styled::bg)
                            .child(
                                self.cached_content(layout.sidebar.width, layout.sidebar.height),
                            ),
                    )
                    .child(self.library_swipe_capture())
                    .child(self.edges.end())
                    .when(leaving, |el| el.child(input_shield()))
                    .into_any_element()
            }
            ChromeSurface::Toolbar => {
                if !layout.toolbar_visible || layout.toolbar_overlays {
                    return div().into_any_element();
                }
                div()
                    .size_full()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .child(self.edges.start())
                    .child(self.cached_content(layout.toolbar.width, layout.toolbar.height))
                    .child(self.edges.end())
                    .into_any_element()
            }
            ChromeSurface::SidebarReveal => {
                let layout = self.session.read(cx).sidebar_layout();
                let sample = self.reveal.sample();
                let hidden_dx = if layout.sidebar_on_right {
                    layout.sidebar_island.width
                } else {
                    -layout.sidebar_island.width
                };
                let over_cover = floats_over_cover(self.session.read(cx), layout.sidebar_island);
                self.slide.in_place = over_cover;
                // An open Library pushes the sidebar back out. One that is
                // leaving already started from there.
                let covered = if self.reveal.is_revealed() {
                    let motion = self.session.read(cx).library_motion();
                    motion.read(cx).sidebar_fade()
                } else {
                    0.0
                };
                let hidden = point(px(hidden_dx), px(0.0));
                let away = self
                    .slide
                    .draw(&self.reveal, sample, covered, hidden, window, cx);
                self.step_reveal(sample, window, cx);
                if !sample.visible {
                    return div().into_any_element();
                }
                let offset_x = hidden_dx * away;
                let bar = BarPlace {
                    bounds: bar_in_island(layout.sidebar, layout.sidebar_island)
                        .offset(offset_x, 0.0),
                    radius: bar_radius(false, cx.theme()),
                    opacity: sample.opacity,
                };
                let fill = self.place_material(bar, hidden, window, cx);
                let under = over_cover.then(|| {
                    page_under(self.session.read(cx), layout.sidebar_island, bar, fill, cx)
                });
                let session = self.session.clone();
                let cached = self.cached_content(layout.sidebar.width, layout.sidebar.height);

                div()
                    .id("chrome-sidebar-reveal")
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .on_hover(move |hovered, _, cx| {
                        session.update(cx, |s, cx| {
                            s.set_surface_hover(ChromeSurface::SidebarReveal, *hovered, cx);
                        });
                    })
                    .children(under)
                    .child(self.edges.start())
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .left(px(offset_x))
                            .opacity(sample.opacity)
                            .child(FloatingChrome::new(
                                layout.sidebar,
                                layout.sidebar_island,
                                false,
                                show_shadows,
                                fill,
                                cached,
                            )),
                    )
                    .child(self.library_swipe_capture())
                    .child(self.edges.end())
                    .when(!self.reveal.is_revealed(), |el| el.child(input_shield()))
                    .into_any_element()
            }
            ChromeSurface::ToolbarReveal => {
                let sample = self.reveal.sample();
                let caption_bar = is_caption_bar(&layout);
                let (bar, island, flush) = if caption_bar {
                    (layout.caption_strip, layout.caption_strip, true)
                } else if layout.toolbar_visible
                    && layout.toolbar_overlays
                    && !layout.toolbar_island.is_empty()
                {
                    (
                        layout.toolbar,
                        layout.toolbar_island,
                        layout.horizontal_compact(),
                    )
                } else {
                    (
                        self.last_toolbar_bar,
                        self.last_toolbar_island,
                        self.last_toolbar_flush,
                    )
                };
                if !bar.is_empty() && !island.is_empty() {
                    self.last_toolbar_bar = bar;
                    self.last_toolbar_island = island;
                    self.last_toolbar_flush = flush;
                }
                let top_slide = layout.horizontal_compact();
                let over_cover = !flush && floats_over_cover(self.session.read(cx), island);
                self.slide.in_place = over_cover;
                let hidden_dy = -island.height;
                let hidden = point(px(0.0), px(hidden_dy));
                let offset_y = if top_slide {
                    hidden_dy
                        * self
                            .slide
                            .draw(&self.reveal, sample, 0.0, hidden, window, cx)
                } else {
                    self.slide.stop(window);
                    0.0
                };
                self.step_reveal(sample, window, cx);
                if !sample.visible {
                    return div().into_any_element();
                }
                let clip_height = if top_slide {
                    island.height
                } else {
                    (island.height * sample.progress.clamp(0.0, 1.0)).max(0.0)
                };
                let mut bounds = bar_in_island(bar, island);
                bounds.height = bounds.height.min((clip_height - bounds.y).max(0.0));
                let place = BarPlace {
                    bounds: bounds.offset(0.0, offset_y),
                    radius: bar_radius(flush, cx.theme()),
                    opacity: sample.opacity,
                };
                let fill = self.place_material(place, hidden, window, cx);
                let under =
                    over_cover.then(|| page_under(self.session.read(cx), island, place, fill, cx));
                let session = self.session.clone();
                let cached = self.cached_content(bar.width, bar.height);
                // The content covers the whole bar. The panel's border would
                // push it in on one side and cut it off on the other.
                let border = if flush { px(0.0) } else { COMPACT.border_width };
                let cached = div().absolute().left(-border).top(-border).child(cached);

                div()
                    .id("chrome-toolbar-reveal")
                    .relative()
                    .w_full()
                    .h(px(clip_height))
                    .overflow_hidden()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .on_hover(move |hovered, _, cx| {
                        session.update(cx, |s, cx| {
                            s.set_surface_hover(ChromeSurface::ToolbarReveal, *hovered, cx);
                        });
                    })
                    .children(under)
                    .child(self.edges.start())
                    .child(
                        div()
                            .relative()
                            .top(px(offset_y))
                            .opacity(sample.opacity)
                            .w(px(island.width.max(0.0)))
                            .h(px(island.height.max(0.0)))
                            .child(FloatingChrome::new(
                                bar,
                                island,
                                flush,
                                show_shadows && !flush,
                                fill,
                                cached,
                            )),
                    )
                    .child(self.edges.end())
                    .into_any_element()
            }
            ChromeSurface::Library => self.render_library(window, cx),
            ChromeSurface::Onboarding => div()
                .size_full()
                .on_key_down(cx.listener(Self::on_unhandled_key_down))
                .children(self.onboarding.clone())
                .into_any_element(),
            ChromeSurface::StartPage => div()
                .relative()
                .size_full()
                .on_key_down(cx.listener(Self::on_unhandled_key_down))
                .children(
                    self.start_page
                        .clone()
                        .map(|page| page.cached(StyleRefinement::default().size_full())),
                )
                .children(crate::plugins::mount::start_page(self.session.read(cx), cx))
                .into_any_element(),
            ChromeSurface::Chat(_) => div()
                .size_full()
                .on_key_down(cx.listener(Self::on_unhandled_key_down))
                .child(self.edges.start())
                .children(self.chat.as_ref().map(ChatView::render))
                .child(self.edges.end())
                .into_any_element(),
        }
    }
}
