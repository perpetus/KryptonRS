//! Mountable per-surface chrome root view shared between `kr_preview` and
//! `kr_embed`.
//!
//! Each surface separates its steady content subtree ([`ChromeSurfaceContent`],
//! mounted as a `.cached(...)` definite-size entity) from the lightweight
//! animated reveal wrapper ([`ChromeRoot`]). During compact-mode reveal
//! transitions, `on_next_frame` notifies only the outer wrapper so the inner
//! backdrop, sidebar, tab list, and toolbar are never re-rendered or re-laid-out
//! per animation frame.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, IntoElement, KeyDownEvent, Render,
    StyleRefinement, Subscription, Window, div, px,
};
use kr_core::{
    core::geometry::Rect, layout::shell_layout::ShellLayout, model::layout::ToolbarLayout,
};
use kr_ui::{ActiveTheme as _, FadeTextCache};

use crate::{
    ChromeSurface, ShellSession,
    chrome::{
        backdrop::{ThemeBackdropView, core_color_to_rgba},
        floating::FloatingChrome,
        reveal::{ChromeRevealState, RevealMotion, RevealSample},
    },
    header::{seamless_motion::SeamlessBandMotion, top_chrome::render_top_chrome},
    host::forward_unhandled_root_key,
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
    window: &Window,
    cx: &mut App,
) -> Entity<ChromeRoot> {
    crate::chrome::text_menu::install(window, session.downgrade(), cx);
    if kr_ui::composition_layer::system_composition_probe_enabled() {
        static LOGGED: std::sync::Once = std::sync::Once::new();
        let result = window.enable_system_composition();
        LOGGED.call_once(|| match result {
            Ok(_) => log::warn!("chrome: steady-window compositor probe: system target active"),
            Err(error) => {
                log::warn!("chrome: steady-window compositor probe: legacy fallback ({error})");
            }
        });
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
                ChromeSurface::Onboarding => guard.onboarding_signal(),
            };
            (guard.backdrop_entity(surface), signal)
        };
        subscriptions.push(cx.observe(&surface_signal, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&backdrop, |_, _, cx| cx.notify()));

        Self {
            session,
            surface,
            address_fade: FadeTextCache::with_capacity(2),
            seamless_band: SeamlessBandMotion::default(),
            _subscriptions: subscriptions,
        }
    }

    fn render_sidebar_contents(&self, cx: &Context<Self>) -> AnyElement {
        let (layout, sidebar_entity, splitter_entity) = {
            let s = self.session.read(cx);
            (s.layout(), s.sidebar_entity(), s.splitter_entity())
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

    fn render_toolbar_contents(&mut self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let (browser, layout, nav, seamless_color, horizontal_strip, library_sprite, animate) = {
            let session = self.session.read(cx);
            (
                Rc::clone(session.browser()),
                session.layout(),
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
            std::time::Duration::ZERO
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
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .font_family(font_family)
                    .text_size(font_size)
                    .text_color(text_color)
                    .children(backdrop)
                    .child(contents)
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
                    .when(!caption_only, |el| {
                        el.child(self.render_toolbar_contents(window, cx))
                    })
                    .into_any_element()
            }
            ChromeSurface::Onboarding => div().size_full().into_any_element(),
        }
    }
}

/// Events emitted by [`ChromeRoot`] after a compact reveal transition settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeRootEvent {
    /// Emitted once after a reveal surface settles at `visible` (no animation active).
    RevealSettled {
        /// Whether the reveal surface is visible after settling.
        visible: bool,
    },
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
    settled_visible: Option<bool>,
    /// Retained geometry of the last active `ToolbarReveal` bar so its retract
    /// animation keeps the outgoing surface dimensions after the layout clears
    /// (`shell_view.cpp:748-750`).
    last_toolbar_bar: Rect,
    last_toolbar_island: Rect,
    last_toolbar_flush: bool,
    _session_subscription: Subscription,
}

impl EventEmitter<ChromeRootEvent> for ChromeRoot {}

impl ChromeRoot {
    fn new(session: Entity<ShellSession>, surface: ChromeSurface, cx: &mut Context<Self>) -> Self {
        let initial_motion = match surface {
            ChromeSurface::ToolbarReveal => RevealMotion::Clip,
            ChromeSurface::Sidebar
            | ChromeSurface::Toolbar
            | ChromeSurface::SidebarReveal
            | ChromeSurface::Onboarding => RevealMotion::SidebarSlide,
        };
        let content = cx.new(|cx| ChromeSurfaceContent::new(session.clone(), surface, cx));
        let session_subscription = cx.observe(&session, |this, _, cx| {
            this.sync_reveal(cx);
            cx.notify();
        });

        let mut root = Self {
            session,
            surface,
            content,
            reveal: ChromeRevealState::new(initial_motion),
            settled_visible: None,
            last_toolbar_bar: Rect::default(),
            last_toolbar_island: Rect::default(),
            last_toolbar_flush: false,
            _session_subscription: session_subscription,
        };
        root.sync_reveal(cx);
        root
    }

    /// Which chrome surface this root renders.
    #[must_use]
    pub const fn surface(&self) -> ChromeSurface {
        self.surface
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
            ChromeSurface::SidebarReveal | ChromeSurface::ToolbarReveal
        ) {
            return;
        }
        let session = self.session.read(cx);
        let layout = session.layout();
        let (revealed, motion) = match self.surface {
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
            ChromeSurface::Sidebar | ChromeSurface::Toolbar | ChromeSurface::Onboarding => return,
        };
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        let scale = theme.customization.motion_speed.scale();
        if self.reveal.set_revealed(revealed, motion, animate, scale) {
            self.settled_visible = None;
        }
    }

    fn step_reveal(&mut self, sample: RevealSample, window: &Window, cx: &Context<Self>) {
        let weak = cx.entity().downgrade();
        if sample.animating {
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
                    }
                }));
            });
        }
    }

    fn cached_content(&self, width: f32, height: f32) -> impl IntoElement {
        self.content.clone().cached(
            StyleRefinement::default()
                .w(px(width.max(0.0)))
                .h(px(height.max(0.0))),
        )
    }

    fn on_unhandled_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (host, text_input_focused) = {
            let session = self.session.read(cx);
            (Rc::clone(session.host()), session.text_input_focused())
        };
        forward_unhandled_root_key(&*host, event, text_input_focused, false, cx);
    }
}

impl Render for ChromeRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_shadows = cx.theme().customization.show_shadows;
        let layout = self.session.read(cx).layout();

        match self.surface {
            ChromeSurface::Sidebar => {
                if !layout.sidebar_visible || layout.sidebar_overlays {
                    return div().into_any_element();
                }
                div()
                    .size_full()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .child(self.cached_content(layout.sidebar.width, layout.sidebar.height))
                    .into_any_element()
            }
            ChromeSurface::Toolbar => {
                if !layout.toolbar_visible || layout.toolbar_overlays {
                    return div().into_any_element();
                }
                div()
                    .size_full()
                    .on_key_down(cx.listener(Self::on_unhandled_key_down))
                    .child(self.cached_content(layout.toolbar.width, layout.toolbar.height))
                    .into_any_element()
            }
            ChromeSurface::SidebarReveal => {
                let sample = self.reveal.sample();
                self.step_reveal(sample, window, cx);
                if !sample.visible {
                    return div().into_any_element();
                }
                let hidden_dx = if layout.sidebar_on_right {
                    layout.sidebar_island.width
                } else {
                    -layout.sidebar_island.width
                };
                let offset_x = hidden_dx * (1.0 - sample.progress);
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
                                cached,
                            )),
                    )
                    .into_any_element()
            }
            ChromeSurface::ToolbarReveal => {
                let sample = self.reveal.sample();
                self.step_reveal(sample, window, cx);
                if !sample.visible {
                    return div().into_any_element();
                }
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
                let offset_y = if top_slide {
                    -island.height * (1.0 - sample.progress)
                } else {
                    0.0
                };
                let clip_height = if top_slide {
                    island.height
                } else {
                    (island.height * sample.progress.clamp(0.0, 1.0)).max(0.0)
                };
                let session = self.session.clone();
                let cached = self.cached_content(bar.width, bar.height);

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
                                cached,
                            )),
                    )
                    .into_any_element()
            }
            ChromeSurface::Onboarding => div()
                .size_full()
                .on_key_down(cx.listener(Self::on_unhandled_key_down))
                .into_any_element(),
        }
    }
}
