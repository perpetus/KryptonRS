//! Standalone preview shell mounting `kr_shell`'s [`ChromeRoot`] views and a
//! simulated web page card from the shared [`kr_core::layout::ShellLayout`].

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, Div, Entity, FontWeight, IntoElement, Render, Role,
    SharedString, Subscription, Task, Window, div, px,
};
use kr_core::{
    core::{color::Color, flags::Flags, geometry::Rect},
    layout::shell_layout::{frameless, page_margins_of},
    model::{
        layout::{
            CompactMode, LayoutFlag, PageMargins, TabLayout, ToolbarLayout, browser_layout_of,
            tab_layout_of,
        },
        look::InterfaceLook,
        settings::LayoutEdit,
        window::{
            CaptionSource, NativeTitleBarMetrics, Theme as CoreTheme, WindowFlag, WindowState,
        },
    },
};
use kr_i18n::t;
use kr_shell::{
    Browser, ChatPart, ChromeRoot, ChromeSurface, EdgeHoverState, PopupAnchorCallback, ShellHost,
    ShellSession, ToolWindowKind, create_session, mount_chrome,
};
use kr_ui::{
    ActiveTheme as _, Appearance,
    tokens::chrome::{CAPTION, COMPACT},
};

type ChipAction = Box<dyn Fn(&mut PreviewShell, &mut Window, &mut Context<PreviewShell>)>;

use crate::{
    fake_assistant::FakeTranscript,
    fake_browser::{FakeBrowser, WorkspacePreset},
    options::PreviewOptions,
    sample_views::SampleView,
};

/// Preview implementation of [`ShellHost`], forwarding popup anchor requests to
/// the standalone preview window handle.
pub(crate) struct PreviewHost {
    window: AnyWindowHandle,
}

impl PreviewHost {
    pub(crate) const fn new(window: AnyWindowHandle) -> Self {
        Self { window }
    }
}

impl ShellHost for PreviewHost {
    fn plugin_directory(&self) -> Option<std::path::PathBuf> {
        Some(std::env::var_os("KRYPTON_PREVIEW_PLUGINS").map_or_else(
            || std::env::temp_dir().join("krypton-preview").join("plugins"),
            std::path::PathBuf::from,
        ))
    }

    fn open_plugin_folder(&self, folder: &std::path::Path, cx: &mut App) {
        cx.open_with_system(folder);
    }

    fn open_tool_window(&self, kind: ToolWindowKind, _cx: &mut App) {
        log::info!("preview: open tool window {kind:?} (lands in Phase 8)");
    }

    fn close_tool_window(&self, kind: ToolWindowKind, _cx: &mut App) {
        log::info!("preview: close tool window {kind:?}");
    }

    fn with_popup_anchor(&self, open: PopupAnchorCallback, cx: &mut App) {
        let handle = self.window;
        cx.defer(move |cx| open(handle, cx));
    }

    fn set_caption_controls(&self, _controls: Option<&[Rect]>) {}
}

/// Top-level preview view laying out `kr_shell`'s [`ChromeRoot`] surfaces and
/// simulated page card strictly from `ShellSession::layout()`.
pub(crate) struct PreviewShell {
    browser: Rc<FakeBrowser>,
    session: Entity<ShellSession>,
    sidebar: Entity<ChromeRoot>,
    toolbar: Entity<ChromeRoot>,
    sidebar_reveal: Entity<ChromeRoot>,
    toolbar_reveal: Entity<ChromeRoot>,
    library: Entity<ChromeRoot>,
    onboarding: Entity<ChromeRoot>,
    start_page: Entity<ChromeRoot>,
    chat_top: Entity<ChromeRoot>,
    chat_bottom: Entity<ChromeRoot>,
    transcript: Entity<FakeTranscript>,
    caption_hover_serial: Cell<u64>,
    caption_reveal_task: RefCell<Option<Task<()>>>,
    _subscriptions: Vec<Subscription>,
}

impl PreviewShell {
    pub(crate) fn new(
        options: PreviewOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let browser = Rc::new(FakeBrowser::default());
        let host = Rc::new(PreviewHost::new(window.window_handle()));
        let browser_trait: Rc<dyn Browser> = browser.clone();
        let session = create_session(browser_trait, host, cx);
        window.set_context_entity(session.entity_id(), cx);

        let quick = matches!(options.open, Some(SampleView::QuickWindow));
        let initial_state = window_state_from_gpui(window, quick);
        let native_titlebar = NativeTitleBarMetrics {
            enabled: true,
            source: if cfg!(target_os = "windows") {
                CaptionSource::ByLook
            } else {
                CaptionSource::Interface
            },
            height: f32::from(COMPACT.caption_height),
            left_inset: 0.0,
            right_inset: 3.0 * f32::from(CAPTION.button_width),
        };
        session.update(cx, |s, cx| {
            let _ = s.set_presented(true, cx);
            let _ = s.set_native_titlebar(native_titlebar, cx);
            let _ = s.set_window_state(initial_state, cx);
            s.set_look_choice(options.look, cx);
            if let Some(dark) = options.dark {
                let theme = CoreTheme {
                    dark,
                    incognito: false,
                    high_contrast: cx.theme().system.high_contrast,
                    accent: Color(0),
                };
                let _ = s.set_theme(theme, cx);
            }
        });
        browser.attach(&session, cx);
        browser.add_layout(options.layout, cx);
        if let Some(page) = options.settings {
            session.update(cx, |s, cx| {
                if let Err(error) = s.open_settings(Some(page), cx) {
                    log::warn!("preview: Settings didn't open: {error}");
                }
            });
        }

        let sidebar = mount_chrome(&session, ChromeSurface::Sidebar, window, cx);
        let toolbar = mount_chrome(&session, ChromeSurface::Toolbar, window, cx);
        let sidebar_reveal = mount_chrome(&session, ChromeSurface::SidebarReveal, window, cx);
        let toolbar_reveal = mount_chrome(&session, ChromeSurface::ToolbarReveal, window, cx);
        let library = mount_chrome(&session, ChromeSurface::Library, window, cx);
        let onboarding = mount_chrome(&session, ChromeSurface::Onboarding, window, cx);
        let start_page = mount_chrome(&session, ChromeSurface::StartPage, window, cx);
        let chat_top = mount_chrome(&session, ChromeSurface::Chat(ChatPart::Top), window, cx);
        let chat_bottom = mount_chrome(&session, ChromeSurface::Chat(ChatPart::Bottom), window, cx);
        let transcript = cx.new(|_| FakeTranscript::default());
        browser.assistant.show_answers_in(transcript.clone());
        if let Some(view) = options.open {
            view.open_when_laid_out(Rc::clone(&browser), window);
        }
        session.update(cx, |s, cx| {
            s.observe_reveal(&sidebar_reveal, cx);
            s.observe_reveal(&toolbar_reveal, cx);
        });

        let mut subscriptions = Vec::with_capacity(4);
        subscriptions.push(cx.observe(&session, |_, _, cx| cx.notify()));
        let toolbar_signal = session.read(cx).toolbar_signal();
        subscriptions.push(cx.observe(&toolbar_signal, |_, _, cx| cx.notify()));
        let start_page_signal = session.read(cx).start_page_signal();
        subscriptions.push(cx.observe(&start_page_signal, |_, _, cx| cx.notify()));
        let chat_signal = session.read(cx).chat_signal();
        subscriptions.push(cx.observe(&chat_signal, |_, _, cx| cx.notify()));

        let session_bounds = session.clone();
        subscriptions.push(cx.observe_window_bounds(window, move |_, window, cx| {
            let next = window_state_from_gpui(window, quick);
            session_bounds.update(cx, |s, cx| {
                let _ = s.set_window_state(next, cx);
            });
        }));

        let session_app = session.clone();
        subscriptions.push(cx.observe_window_appearance(window, move |_, window, cx| {
            let appearance: Appearance = window.appearance().into();
            let core_theme = CoreTheme {
                dark: options
                    .dark
                    .unwrap_or(matches!(appearance, Appearance::Dark)),
                incognito: false,
                high_contrast: cx.theme().system.high_contrast,
                accent: Color(0),
            };
            session_app.update(cx, |s, cx| {
                let _ = s.set_theme(core_theme, cx);
            });
        }));

        Self {
            browser,
            session,
            sidebar,
            toolbar,
            sidebar_reveal,
            toolbar_reveal,
            library,
            onboarding,
            start_page,
            chat_top,
            chat_bottom,
            transcript,
            caption_hover_serial: Cell::new(0),
            caption_reveal_task: RefCell::new(None),
            _subscriptions: subscriptions,
        }
    }

    fn render_page_card(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let layout = session.layout();
        let card = layout.card;
        let radius = px(layout.card_radius);
        let top_radius = if layout.seamless_toolbar {
            px(0.0)
        } else {
            radius
        };
        let tabs_state = session.store().tabs();
        let active_tab = tabs_state.active().and_then(|id| tabs_state.find(id));
        let prefs = self.browser.layout_prefs();
        let tab_layout = tab_layout_of(prefs.flags);
        let toolbar_layout = browser_layout_of(prefs.flags);
        let preset = self.browser.workspace_preset();
        let dark = matches!(theme.appearance, Appearance::Dark);
        let show_shadows = theme.customization.show_shadows;
        let compact_mode = layout.compact_mode;
        let is_frameless = frameless(prefs.flags);
        let pin_sidebar = !prefs.flags.has(LayoutFlag::CompactHideSidebar);
        let pin_top = !prefs.flags.has(LayoutFlag::CompactHideToolbar);
        let narrow_rail = prefs.flags.has(LayoutFlag::NarrowSidebarRail);
        let margins = page_margins_of(prefs.flags);

        let page_title: SharedString = active_tab.map_or_else(
            || t!("preview-page-heading"),
            |tab| SharedString::from(tab.title.clone()),
        );
        let page_url: SharedString = active_tab.filter(|tab| !tab.url.is_empty()).map_or_else(
            || t!("preview-page-subtitle"),
            |tab| SharedString::from(tab.url.clone()),
        );

        let top_banner = layout.seamless_toolbar.then(|| {
            let color = session
                .seamless_page_color()
                .map_or(theme.palette.page_background, |c| gpui::Rgba {
                    r: f32::from(c.r()) / 255.0,
                    g: f32::from(c.g()) / 255.0,
                    b: f32::from(c.b()) / 255.0,
                    a: 1.0,
                });
            div().w_full().h(px(6.0)).bg(color)
        });

        let chip = |id: &'static str,
                    label: SharedString,
                    active: bool,
                    on_click: ChipAction|
         -> AnyElement {
            let bg = if active {
                theme.palette.tab_active
            } else {
                theme.palette.pill
            };
            let fg = theme.palette.text;
            let hover = if active {
                theme.palette.tab_active
            } else {
                theme.palette.tab_hover
            };
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_selected(active)
                .px(px(10.0))
                .py(px(5.0))
                .rounded(theme.resolve_radius(theme.radii.button))
                .bg(bg)
                .hover(move |s| s.bg(hover))
                .text_color(fg)
                .text_size(theme.scale_font(theme.typography.size_small))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    on_click(this, window, cx);
                }))
                .child(label)
                .into_any_element()
        };

        let section = |title: SharedString, chips: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(theme.scale_font(theme.typography.size_small))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.palette.text_muted)
                        .child(title),
                )
                .child(div().flex().flex_wrap().gap(px(6.0)).children(chips))
        };

        let layout_chips = vec![
            chip(
                "mode-sidebar-toolbar",
                t!("layout-sidebar-toolbar"),
                tab_layout == TabLayout::Vertical && toolbar_layout == ToolbarLayout::Multiple,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_vertical_layout(ToolbarLayout::Multiple, cx);
                }),
            ),
            chip(
                "mode-only-sidebar",
                t!("layout-sidebar"),
                tab_layout == TabLayout::Vertical && toolbar_layout == ToolbarLayout::Single,
                Box::new(|this, _, cx| {
                    this.browser.set_vertical_layout(ToolbarLayout::Single, cx);
                }),
            ),
            chip(
                "mode-collapsed-sidebar",
                t!("layout-collapsed"),
                tab_layout == TabLayout::Vertical && toolbar_layout == ToolbarLayout::Collapsed,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_vertical_layout(ToolbarLayout::Collapsed, cx);
                }),
            ),
            chip(
                "mode-classic",
                t!("layout-classic"),
                tab_layout == TabLayout::Classic,
                Box::new(|this, _, cx| this.browser.set_tab_layout(TabLayout::Classic, cx)),
            ),
            chip(
                "mode-compact-tabs",
                t!("layout-compact"),
                tab_layout == TabLayout::Compact,
                Box::new(|this, _, cx| this.browser.set_tab_layout(TabLayout::Compact, cx)),
            ),
            chip(
                "mode-dynamic-tabs",
                t!("layout-dynamic"),
                tab_layout == TabLayout::Dynamic,
                Box::new(|this, _, cx| this.browser.set_tab_layout(TabLayout::Dynamic, cx)),
            ),
        ];

        let disabled_chip = |id: &'static str, label: SharedString, active: bool| -> AnyElement {
            let bg = if active {
                theme.palette.tab_active
            } else {
                theme.palette.pill
            };
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_selected(active)
                .px(px(10.0))
                .py(px(5.0))
                .rounded(theme.resolve_radius(theme.radii.button))
                .bg(bg)
                .opacity(0.45)
                .text_color(theme.palette.text_muted)
                .text_size(theme.scale_font(theme.typography.size_small))
                .child(label)
                .into_any_element()
        };

        let margin_chip = |id: &'static str, label: SharedString, target: PageMargins| {
            let active = !prefs.flags.has(LayoutFlag::SquareFrame) && margins == target;
            if is_frameless {
                disabled_chip(id, label, active)
            } else {
                chip(
                    id,
                    label,
                    active,
                    Box::new(move |this, _, cx| this.browser.set_margins(target, cx)),
                )
            }
        };

        let compact_chips = vec![
            chip(
                "toggle-frameless",
                t!("settings-frameless"),
                is_frameless,
                Box::new(move |this, _, cx| {
                    this.browser
                        .edit_layout(LayoutEdit::CompactMode(!is_frameless), cx);
                }),
            ),
            chip(
                "compact-off",
                t!("preview-compact-off"),
                compact_mode == CompactMode::Off,
                Box::new(|this, _, cx| this.browser.set_compact_mode(CompactMode::Off, cx)),
            ),
            chip(
                "compact-sidebar",
                t!("preview-compact-sidebar"),
                compact_mode == CompactMode::HideSidebar,
                Box::new(|this, _, cx| {
                    this.browser.set_compact_mode(CompactMode::HideSidebar, cx);
                }),
            ),
            chip(
                "compact-toolbar",
                t!("preview-compact-toolbar"),
                compact_mode == CompactMode::HideToolbar,
                Box::new(|this, _, cx| {
                    this.browser.set_compact_mode(CompactMode::HideToolbar, cx);
                }),
            ),
            chip(
                "compact-both",
                t!("preview-compact-both"),
                compact_mode == CompactMode::HideBoth,
                Box::new(|this, _, cx| this.browser.set_compact_mode(CompactMode::HideBoth, cx)),
            ),
            chip(
                "toggle-narrow-rail",
                t!("settings-narrow-rail"),
                narrow_rail,
                Box::new(move |this, _, cx| {
                    this.browser
                        .edit_layout(LayoutEdit::NarrowSidebarRail(!narrow_rail), cx);
                }),
            ),
            chip(
                "toggle-sidebar-right",
                t!("preview-sidebar-side"),
                prefs.flags.has(LayoutFlag::SidebarRight),
                Box::new(|this, _, cx| this.browser.toggle_flag(LayoutFlag::SidebarRight, cx)),
            ),
            chip(
                "toggle-centered-address",
                t!("preview-centered-address"),
                prefs.flags.has(LayoutFlag::CenteredAddress),
                Box::new(|this, _, cx| {
                    this.browser.toggle_flag(LayoutFlag::CenteredAddress, cx);
                }),
            ),
            chip(
                "toggle-seamless-toolbar",
                t!("preview-seamless-toolbar"),
                prefs.flags.has(LayoutFlag::SeamlessToolbar),
                Box::new(|this, _, cx| {
                    this.browser.toggle_flag(LayoutFlag::SeamlessToolbar, cx);
                }),
            ),
            margin_chip(
                "margins-minimal",
                t!("preview-margins-minimal"),
                PageMargins::Minimal,
            ),
            margin_chip(
                "margins-compact",
                t!("preview-margins-compact"),
                PageMargins::Compact,
            ),
            margin_chip(
                "margins-standard",
                t!("preview-margins-standard"),
                PageMargins::Standard,
            ),
            chip(
                "toggle-square-frame",
                t!("preview-square-frame"),
                prefs.flags.has(LayoutFlag::SquareFrame),
                Box::new(|this, _, cx| this.browser.toggle_flag(LayoutFlag::SquareFrame, cx)),
            ),
            chip(
                "toggle-shadows",
                t!("preview-shadows"),
                show_shadows,
                Box::new(|this, _, cx| {
                    let mut custom = cx.theme().customization;
                    custom.show_shadows = !custom.show_shadows;
                    let next = cx.theme().clone().with_customization(custom);
                    cx.set_global(next);
                    this.session.update(cx, ShellSession::refresh_theme);
                    cx.refresh_windows();
                }),
            ),
            chip(
                "toggle-workspace-swipe",
                t!("preview-workspace-swipe"),
                prefs.flags.has(LayoutFlag::WorkspaceSwipe),
                Box::new(|this, _, cx| {
                    this.browser.toggle_flag(LayoutFlag::WorkspaceSwipe, cx);
                }),
            ),
        ];

        // Dependent Frameless pin rows directly below Frameless for vertical
        // layouts (`frameless-appearance.md:18, 25-26, 100-103, 207-210`).
        let frameless_pins_section =
            (is_frameless && tab_layout == TabLayout::Vertical).then(|| {
                let mut pin_chips = vec![chip(
                    "pin-sidebar",
                    t!("settings-frameless-pin-sidebar"),
                    pin_sidebar,
                    Box::new(move |this, _, cx| {
                        this.browser
                            .edit_layout(LayoutEdit::PinSidebar(!pin_sidebar), cx);
                    }),
                )];
                if toolbar_layout == ToolbarLayout::Single {
                    pin_chips.push(disabled_chip(
                        "pin-top-disabled",
                        t!("settings-frameless-pin-top-only-sidebar"),
                        pin_top,
                    ));
                } else {
                    pin_chips.push(chip(
                        "pin-top",
                        t!("settings-frameless-pin-top"),
                        pin_top,
                        Box::new(move |this, _, cx| {
                            this.browser.edit_layout(LayoutEdit::PinTop(!pin_top), cx);
                        }),
                    ));
                }
                pin_chips
            });

        let margins_note = is_frameless.then(|| {
            div()
                .text_size(theme.scale_font(theme.typography.size_small))
                .text_color(theme.palette.text_muted)
                .child(t!("settings-page-margins-frameless"))
        });

        let look = session.store().settings().look_choice();
        let look_chips = [
            (
                "look-windows",
                t!("preview-look-windows"),
                InterfaceLook::Windows,
            ),
            ("look-macos", t!("preview-look-macos"), InterfaceLook::MacOs),
            ("look-gnome", t!("preview-look-gnome"), InterfaceLook::Gnome),
            (
                "look-plasma",
                t!("preview-look-plasma"),
                InterfaceLook::Plasma,
            ),
        ]
        .into_iter()
        .map(|(id, label, choice)| {
            chip(
                id,
                label,
                look == choice,
                Box::new(move |this, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.set_look_choice(choice, cx));
                }),
            )
        })
        .collect();

        let theme_chips = vec![
            chip(
                "appearance-dark",
                t!("preview-appearance-dark"),
                dark,
                Box::new(|this, _, cx| {
                    let core_theme = CoreTheme {
                        dark: true,
                        incognito: false,
                        high_contrast: cx.theme().system.high_contrast,
                        accent: Color(0),
                    };
                    this.session.update(cx, |s, cx| {
                        let _ = s.set_theme(core_theme, cx);
                    });
                }),
            ),
            chip(
                "appearance-light",
                t!("preview-appearance-light"),
                !dark,
                Box::new(|this, _, cx| {
                    let core_theme = CoreTheme {
                        dark: false,
                        incognito: false,
                        high_contrast: cx.theme().system.high_contrast,
                        accent: Color(0),
                    };
                    this.session.update(cx, |s, cx| {
                        let _ = s.set_theme(core_theme, cx);
                    });
                }),
            ),
            chip(
                "preset-default",
                t!("preview-preset-default"),
                preset == WorkspacePreset::Default,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_workspace_preset(WorkspacePreset::Default, cx);
                }),
            ),
            chip(
                "preset-plum",
                t!("preview-preset-plum"),
                preset == WorkspacePreset::Plum,
                Box::new(|this, _, cx| {
                    this.browser.set_workspace_preset(WorkspacePreset::Plum, cx);
                }),
            ),
            chip(
                "preset-ocean",
                t!("preview-preset-ocean"),
                preset == WorkspacePreset::Ocean,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_workspace_preset(WorkspacePreset::Ocean, cx);
                }),
            ),
            chip(
                "preset-sunset",
                t!("preview-preset-sunset"),
                preset == WorkspacePreset::SunsetTwoColor,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_workspace_preset(WorkspacePreset::SunsetTwoColor, cx);
                }),
            ),
            chip(
                "preset-aurora",
                t!("preview-preset-aurora"),
                preset == WorkspacePreset::AuroraThreeColor,
                Box::new(|this, _, cx| {
                    this.browser
                        .set_workspace_preset(WorkspacePreset::AuroraThreeColor, cx);
                }),
            ),
        ];

        div()
            .id("preview-page-card")
            .absolute()
            .left(px(card.x))
            .top(px(card.y))
            .w(px(card.width.max(0.0)))
            .h(px(card.height.max(0.0)))
            .overflow_hidden()
            .rounded_tl(top_radius)
            .rounded_tr(top_radius)
            .rounded_bl(radius)
            .rounded_br(radius)
            .bg(theme.palette.page_background)
            .border_1()
            .border_color(theme.palette.card_border)
            .flex()
            .flex_col()
            .children(top_banner)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(28.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(theme.scale_font(theme.typography.size_large))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.palette.text)
                                    .child(page_title),
                            )
                            .child(
                                div()
                                    .text_size(theme.scale_font(theme.typography.size_small))
                                    .text_color(theme.palette.text_muted)
                                    .child(page_url),
                            ),
                    )
                    .child(section(t!("preview-section-layout"), layout_chips))
                    .child(section(t!("preview-section-compact"), compact_chips))
                    .when_some(frameless_pins_section, |el, pins| {
                        el.child(section(t!("settings-frameless"), pins))
                    })
                    .children(margins_note)
                    .child(section(t!("preview-section-look"), look_chips))
                    .child(section(t!("preview-section-theme"), theme_chips))
                    .child(
                        div()
                            .text_size(theme.scale_font(theme.typography.size_small))
                            .text_color(theme.palette.text_muted)
                            .child(t!("preview-status-hint")),
                    ),
            )
            .into_any_element()
    }

    fn render_edge_triggers(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let layout = self.session.read(cx).layout();
        let mut triggers = Vec::new();
        let edge_distance = f32::from(COMPACT.edge_distance);

        // Compact sidebar edge trigger when sidebar is hidden in compact mode
        // (`shell_view.cpp:3496-3513`).
        let hide_sidebar = matches!(
            layout.compact_mode,
            CompactMode::HideSidebar | CompactMode::HideBoth
        );
        if hide_sidebar && !layout.sidebar_hover.is_empty() {
            let mut rect = layout.sidebar_hover;
            if !layout.sidebar_visible {
                let w = rect.width.max(edge_distance);
                if layout.sidebar_on_right {
                    rect.x -= (w - rect.width).max(0.0);
                }
                rect.width = w;
            }
            let session = self.session.clone();
            triggers.push(
                div()
                    .id("compact-sidebar-edge-trigger")
                    .absolute()
                    .left(px(rect.x))
                    .top(px(rect.y))
                    .w(px(rect.width.max(0.0)))
                    .h(px(rect.height.max(0.0)))
                    .on_hover(move |hovered, _, cx| {
                        session.update(cx, |s, cx| {
                            let prev = s.toolbar_revealed();
                            s.set_edge_hover(
                                EdgeHoverState {
                                    sidebar_edge: *hovered,
                                    toolbar_edge: prev,
                                },
                                cx,
                            );
                        });
                    })
                    .into_any_element(),
            );
        }

        // Compact toolbar edge trigger when toolbar is hidden in compact mode.
        let hide_toolbar = matches!(
            layout.compact_mode,
            CompactMode::HideToolbar | CompactMode::HideBoth
        );
        if hide_toolbar && !layout.toolbar_hover.is_empty() {
            let rect = layout.toolbar_hover;
            let trigger_h = if layout.toolbar_visible {
                rect.height
            } else {
                rect.height.max(edge_distance)
            };
            let session = self.session.clone();
            triggers.push(
                div()
                    .id("compact-toolbar-edge-trigger")
                    .absolute()
                    .left(px(rect.x))
                    .top(px(rect.y))
                    .w(px(rect.width.max(0.0)))
                    .h(px(trigger_h.max(0.0)))
                    .on_hover(move |hovered, _, cx| {
                        session.update(cx, |s, cx| {
                            let prev = s.sidebar_revealed();
                            s.set_edge_hover(
                                EdgeHoverState {
                                    sidebar_edge: prev,
                                    toolbar_edge: *hovered,
                                },
                                cx,
                            );
                        });
                    })
                    .into_any_element(),
            );
        }

        // Single-sidebar caption reveal edge trigger (`200 ms` delay and sidebar
        // yield in `shell_view.cpp:3514-3565`).
        if layout.toolbar_layout == ToolbarLayout::Single
            && layout.caption_overlay
            && !layout.caption_reveal.is_empty()
        {
            let rect = layout.caption_reveal;
            let trigger_h = if layout.caption_visible {
                rect.height
            } else {
                rect.height.max(edge_distance)
            };
            triggers.push(
                div()
                    .id("single-caption-edge-trigger")
                    .absolute()
                    .left(px(rect.x))
                    .top(px(rect.y))
                    .w(px(rect.width.max(0.0)))
                    .h(px(trigger_h.max(0.0)))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let serial = this.caption_hover_serial.get().wrapping_add(1);
                        this.caption_hover_serial.set(serial);
                        *this.caption_reveal_task.borrow_mut() = None;

                        if *hovered {
                            let already_visible = this.session.read(cx).layout().caption_visible;
                            // Top edge wins over floating sidebar in Only Sidebar
                            // (`shell_view.cpp:3515-3519`).
                            if this.session.read(cx).sidebar_revealed() {
                                this.session.update(cx, |s, cx| {
                                    let prev_tb = s.toolbar_revealed();
                                    s.set_edge_hover(
                                        EdgeHoverState {
                                            sidebar_edge: false,
                                            toolbar_edge: prev_tb,
                                        },
                                        cx,
                                    );
                                });
                            }
                            if already_visible {
                                return;
                            }
                            let delay = if cx.theme().animations_enabled(cx) {
                                Duration::from_secs_f32(
                                    COMPACT.single_caption_keep_hover_ms / 1000.0,
                                )
                            } else {
                                Duration::ZERO
                            };
                            let session = this.session.clone();
                            let weak = cx.entity().downgrade();
                            let task = cx.spawn(async move |_, cx| {
                                if !delay.is_zero() {
                                    cx.background_executor().timer(delay).await;
                                }
                                drop(weak.update(cx, |shell, cx| {
                                    if shell.caption_hover_serial.get() != serial {
                                        return;
                                    }
                                    session.update(cx, |s, cx| {
                                        s.set_edge_hover(
                                            EdgeHoverState {
                                                sidebar_edge: false,
                                                toolbar_edge: true,
                                            },
                                            cx,
                                        );
                                    });
                                }));
                            });
                            *this.caption_reveal_task.borrow_mut() = Some(task);
                        } else {
                            this.session.update(cx, |s, cx| {
                                let prev_sb = s.sidebar_revealed();
                                s.set_edge_hover(
                                    EdgeHoverState {
                                        sidebar_edge: prev_sb,
                                        toolbar_edge: false,
                                    },
                                    cx,
                                );
                            });
                        }
                    }))
                    .into_any_element(),
            );
        }

        triggers
    }

    fn render_caption_strip(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let layout = self.session.read(cx).layout();
        if !layout.caption_visible || layout.caption_strip.is_empty() || layout.captions.shown() {
            return None;
        }
        let strip = layout.caption_strip;
        let theme = cx.theme();
        let icon_family = theme.typography.icon_family.clone();
        let ink = theme.chrome_ink.text;
        let hover_bg = theme.chrome_ink.pill;
        let maximized = window.is_maximized();
        let btn_w = CAPTION.button_width;
        let btn_h = px(strip.height.max(0.0));
        let glyph_size = CAPTION.glyph_size;

        let cap_btn = |id: &'static str, glyph: &'static str, is_close: bool| {
            let fg = ink;
            let close_fg = CAPTION.close_glyph_hover;
            div()
                .id(id)
                .role(Role::Button)
                .flex_none()
                .w(btn_w)
                .h(btn_h)
                .flex()
                .items_center()
                .justify_center()
                .font_family(icon_family.clone())
                .text_size(glyph_size)
                .text_color(fg)
                .when(is_close, |el| {
                    el.hover(move |s| s.bg(CAPTION.close_hover).text_color(close_fg))
                        .active(move |s| s.bg(CAPTION.close_pressed).text_color(close_fg))
                })
                .when(!is_close, |el| el.hover(move |s| s.bg(hover_bg)))
                .child(glyph)
        };

        Some(
            div()
                .id("preview-caption-strip")
                .absolute()
                .left(px(strip.x))
                .top(px(strip.y))
                .w(px(strip.width.max(0.0)))
                .h(btn_h)
                .flex()
                .items_center()
                .justify_end()
                .child(
                    cap_btn("caption-minimize", "\u{E921}", false).on_click(|_, window, _| {
                        window.minimize_window();
                    }),
                )
                .child(
                    cap_btn(
                        "caption-maximize",
                        if maximized { "\u{E923}" } else { "\u{E922}" },
                        false,
                    )
                    .on_click(|_, window, _| {
                        window.zoom_window();
                    }),
                )
                .child(
                    cap_btn("caption-close", "\u{E8BB}", true).on_click(|_, window, _| {
                        window.remove_window();
                    }),
                )
                .into_any_element(),
        )
    }
}

fn at(rect: Rect) -> Div {
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width.max(0.0)))
        .h(px(rect.height.max(0.0)))
}

impl PreviewShell {
    /// The chat's two parts, and the answers between them, which the browser
    /// draws.
    fn render_chat(&self, cx: &App) -> Vec<AnyElement> {
        let session = self.session.read(cx);
        let layout = session.layout();
        let answers = session.chat_transcript();
        let bottom = session.chat_region(ChatPart::Bottom);
        let radius = px(layout.card_radius);
        let parts = [
            (session.chat_region(ChatPart::Top), self.chat_top.clone()),
            (bottom, self.chat_bottom.clone()),
        ];
        let mut chat: Vec<_> = parts
            .into_iter()
            .filter(|(region, _)| !region.is_empty())
            .map(|(region, part)| at(region).occlude().child(part).into_any_element())
            .collect();
        if !answers.is_empty() {
            chat.push(
                at(answers)
                    .occlude()
                    .when(bottom.is_empty(), |el| el.rounded_b(radius))
                    .overflow_hidden()
                    .child(self.transcript.clone())
                    .into_any_element(),
            );
        }
        chat
    }
}

impl Render for PreviewShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let layout = self.session.read(cx).layout();

        let place = |rect: Rect, child: Entity<ChromeRoot>| at(rect).child(child);

        let show_steady_sidebar =
            layout.sidebar_visible && !layout.sidebar_overlays && !layout.sidebar.is_empty();
        let show_steady_toolbar =
            layout.toolbar_visible && !layout.toolbar_overlays && !layout.toolbar.is_empty();
        let library_region = self.session.read(cx).library_region();
        let start_page = self.session.read(cx).start_page_region();
        let show_sidebar_reveal = layout.sidebar_overlays && !layout.sidebar_island.is_empty();
        let caption_bar_rect = (layout.toolbar_layout == ToolbarLayout::Single
            && !layout.caption_strip.is_empty()
            && !layout.quick)
            .then_some(layout.caption_strip);
        let toolbar_reveal_rect = caption_bar_rect.or_else(|| {
            (layout.toolbar_overlays && !layout.toolbar_island.is_empty())
                .then_some(layout.toolbar_island)
        });
        let caption_strip = self.render_caption_strip(window, cx);

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme.palette.window_background)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.palette.text)
            .when(show_steady_sidebar, |el| {
                el.child(place(layout.sidebar, self.sidebar.clone()))
            })
            .when(show_steady_toolbar, |el| {
                el.child(place(layout.toolbar, self.toolbar.clone()))
            })
            .child(self.render_page_card(cx))
            .when(!start_page.is_empty(), |el| {
                el.child(place(start_page, self.start_page.clone()).occlude())
            })
            .children(self.render_chat(cx))
            .children(self.render_edge_triggers(cx))
            .when(show_sidebar_reveal, |el| {
                el.child(place(layout.sidebar_island, self.sidebar_reveal.clone()))
            })
            .when_some(toolbar_reveal_rect, |el, rect| {
                el.child(place(rect, self.toolbar_reveal.clone()))
            })
            .when(!library_region.is_empty(), |el| {
                // In the browser the panel is a window of its own, so the
                // sidebar under it gets no input.
                el.child(place(library_region, self.library.clone()).occlude())
            })
            .children(caption_strip)
            .when(self.session.read(cx).onboarding().open, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .child(self.onboarding.clone()),
                )
            })
    }
}

fn window_state_from_gpui(window: &Window, quick: bool) -> WindowState {
    let vp = window.viewport_size();
    let mut flags: Flags<WindowFlag> = Flags::EMPTY;
    flags.set(WindowFlag::Active, window.is_window_active());
    flags.set(WindowFlag::Maximized, window.is_maximized());
    flags.set(WindowFlag::Fullscreen, window.is_fullscreen());
    flags.set(WindowFlag::Quick, quick);
    WindowState {
        flags,
        scale_factor: window.scale_factor(),
        client: Rect {
            x: 0.0,
            y: 0.0,
            width: f32::from(vp.width).max(0.0),
            height: f32::from(vp.height).max(0.0),
        },
    }
}
