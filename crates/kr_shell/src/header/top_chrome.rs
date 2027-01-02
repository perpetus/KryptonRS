//! Top chrome container: hosts the navigation/address toolbar row and
//! horizontal tab strip for `Vertical`, `Classic`, `Compact`, and `Dynamic`
//! layouts (ported from `top_chrome.cpp:22-182`).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Entity, IntoElement, MouseButton, Rgba, Role, StyleRefinement,
    WeakEntity, Window, canvas, div, px,
};
use kr_core::{
    core::color::Color,
    layout::{drawn_captions::CaptionHome, shell_layout::ShellLayout},
    model::{
        layout::TabLayout,
        menu::MenuKind,
        navigation::NavState,
        window::{AnchorTarget, Element},
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FadeTextCache, FocusStop, HoverFill, Icon, IconButton, IconRole, SpriteIcon,
    tokens::library::LIBRARY,
};

use crate::{
    Browser, ShellSession,
    chrome::{
        caption_controls::{
            CaptionControlsCollector, address_anchor_probe, schedule_caption_publish,
            toolbar_control_probe, top_chrome_new_tab_probe,
        },
        host_anchors::host_anchor_probe,
    },
    header::{
        ToolbarColors, build_address_pill,
        chat_button::chat_button,
        compact_tab_strip_width, drawn_captions, render_app_menu_button, render_navigation_buttons,
        render_sidebar_toggle,
        tab_strip::HorizontalTabStrip,
        toolbar_address_width,
        window_buttons::{joined_buttons, joined_width},
    },
    toolbar::ActionStrip,
};

/// Renders the complete top chrome surface (navigation bar + optional
/// horizontal tab strip + seamless page-matched band).
#[expect(
    clippy::too_many_arguments,
    reason = "Top chrome combines browser handle, layout, nav state, horizontal strip entity, seamless colour, and retained ellipsis cache"
)]
pub(crate) fn render_top_chrome(
    browser: &Rc<dyn Browser>,
    layout: &ShellLayout,
    nav: &NavState,
    horizontal_strip: &Entity<HorizontalTabStrip>,
    library_sprite: Entity<SpriteIcon>,
    seamless_page_color: Option<Color>,
    seamless_fill: Option<Rgba>,
    address_fade: &mut FadeTextCache,
    workspace_ink: kr_ui::ChromeInk,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let horizontal = layout.tabs != TabLayout::Vertical;
    let classic = layout.tabs == TabLayout::Classic;
    let compact_tabs = layout.tabs == TabLayout::Compact;

    let nav_colors =
        ToolbarColors::resolve(cx.theme(), seamless_page_color, layout.seamless_toolbar)
            .blend_ink(workspace_ink);
    // What a joined toolbar shows beside the page, over a docked sidebar.
    let neutral_colors = ToolbarColors::resolve(cx.theme(), None, false).blend_ink(workspace_ink);

    let nav_rect = if horizontal {
        layout.navigation
    } else if layout.seamless_toolbar || layout.captions.home == CaptionHome::Toolbar {
        layout.toolbar_controls
    } else {
        layout.toolbar
    };
    let nav_height = px(nav_rect.height.max(0.0));
    let strip_height = if horizontal && !compact_tabs && layout.tab_strip_visible {
        px(layout.tab_strip.height.max(0.0))
    } else {
        px(0.0)
    };
    let upper_inset = if horizontal && layout.seamless_toolbar && !classic {
        px((layout.navigation.y - layout.toolbar.y).max(0.0))
    } else {
        px(0.0)
    };

    let nav_left = px((nav_rect.x - layout.toolbar.x).max(0.0));
    let nav_right = px((layout.toolbar.right() - nav_rect.right()).max(0.0));

    let theme = cx.theme();
    let strip_inline = compact_tabs.then(|| {
        let session = horizontal_strip.read(cx).session().upgrade();
        let chat = session.is_some_and(|session| session.read(cx).chat_toggle().is_some());
        let avail_w = compact_tab_strip_width(layout, chat, theme);
        horizontal_strip
            .clone()
            .cached(StyleRefinement::default().w(px(avail_w)).h(nav_height))
            .into_any_element()
    });

    let strip_box = (horizontal && !compact_tabs && layout.tab_strip_visible).then(|| {
        let strip_left = px((layout.tab_strip.x - layout.toolbar.x).max(0.0));
        let strip_right = px((layout.toolbar.right() - layout.tab_strip.right()).max(0.0));
        let rendered = horizontal_strip.clone().cached(
            StyleRefinement::default()
                .w(px(layout.tab_strip.width.max(0.0)))
                .h(strip_height),
        );
        div()
            .flex_none()
            .h(strip_height)
            .w_full()
            .pl(strip_left)
            .pr(strip_right)
            .child(rendered)
    });

    let (session, collector) = {
        let strip = horizontal_strip.read(cx);
        (strip.session(), strip.caption_controls())
    };
    let strip_inactive = !horizontal || (!compact_tabs && !layout.tab_strip_visible);
    let weak_session = session.clone();
    let session_entity = session.upgrade();
    let probe_collector = Rc::clone(&collector);
    let probe_session = session;
    let top_surface_probe = canvas(
        move |bounds, window, cx| {
            {
                let mut guard = probe_collector.borrow_mut();
                guard.begin_toolbar_pass(
                    window.window_handle().window_id(),
                    bounds.origin,
                    strip_inactive,
                    strip_inactive,
                );
                guard.queue_reveal_root_if_needed(window, cx);
            }
            schedule_caption_publish(&probe_collector, &probe_session, window);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();

    let dynamic_new_tab = (layout.tabs == TabLayout::Dynamic && !layout.tab_strip_visible)
        .then(|| render_new_tab_button(&weak_session, nav_colors, theme, &collector));

    let toolbar_row = render_toolbar_row(
        browser,
        &weak_session,
        session_entity.as_ref().map(|s| s.read(cx)),
        layout,
        nav,
        nav_rect.width,
        nav_colors,
        neutral_colors,
        library_sprite,
        strip_inline,
        dynamic_new_tab,
        address_fade,
        &collector,
        window,
        theme,
        cx,
    );

    let toolbar_box = div()
        .flex_none()
        .h(nav_height + upper_inset)
        .w_full()
        .pt(upper_inset)
        .pl(nav_left)
        .pr(nav_right)
        .child(toolbar_row);

    // Seamless toolbar fills `layout.seamless_band` with the active page's top
    // colour (`join_toolbar_to_page`).
    let seamless_band = seamless_fill.map(|page_bg| {
        let band = layout.seamless_band;
        // On the device pixels the page's own edges round to.
        let scale = window.scale_factor();
        let edge = |from: f32, to: f32| {
            px((((to * scale).round() - (from * scale).round()) / scale).max(0.0))
        };
        let radius = px(layout.card_radius.min(band.width / 2.0).min(band.height));
        div()
            .absolute()
            .left(edge(layout.toolbar.x, band.x))
            .top(edge(layout.toolbar.y, band.y))
            .w(edge(band.x, band.right()))
            .h(edge(band.y, band.bottom()))
            .rounded_tl(radius)
            .rounded_tr(radius)
            .bg(page_bg)
    });

    // Beside the page-coloured band, the buttons are on the window's own backdrop.
    let beside_band = if horizontal {
        classic
    } else {
        layout.sidebar_visible
            && !layout.sidebar_overlays
            && layout.captions.set.leading != layout.sidebar_on_right
    };
    let captions = session_entity.as_ref().and_then(|session| {
        drawn_captions::render(
            CaptionHome::Toolbar,
            layout.toolbar,
            session.read(cx),
            &weak_session,
            if beside_band {
                neutral_colors
            } else {
                nav_colors
            },
            theme,
        )
    });

    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(top_surface_probe)
        .children(seamless_band)
        .map(|el| {
            if classic {
                el.children(strip_box).child(toolbar_box)
            } else {
                el.child(toolbar_box).children(strip_box)
            }
        })
        .children(captions)
        .into_any_element()
}

#[expect(
    clippy::too_many_arguments,
    reason = "Toolbar row combines layout, nav state, palette, library sprite, optional inline tab strip, and retained ellipsis cache"
)]
fn render_toolbar_row(
    browser: &Rc<dyn Browser>,
    session_weak: &WeakEntity<ShellSession>,
    session: Option<&ShellSession>,
    layout: &ShellLayout,
    nav: &NavState,
    toolbar_width: f32,
    colors: ToolbarColors,
    neutral: ToolbarColors,
    library_sprite: Entity<SpriteIcon>,
    compact_tab_strip: Option<AnyElement>,
    dynamic_new_tab: Option<AnyElement>,
    address_fade: &mut FadeTextCache,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    window: &Window,
    theme: &kr_ui::Theme,
    cx: &App,
) -> AnyElement {
    let toggle_in_toolbar = layout.vertical_top_toolbar();
    let docked_sidebar = layout.sidebar_visible && !layout.sidebar_overlays;
    let toggle_colors = if layout.seamless_toolbar && docked_sidebar {
        neutral
    } else {
        colors
    };

    let show_left_toggle = toggle_in_toolbar && !layout.sidebar_on_right;
    let show_right_toggle = toggle_in_toolbar && layout.sidebar_on_right;
    let slot_w = layout.toolbar_sidebar_slot_width;

    let leading_toggle = show_left_toggle.then(|| {
        let toggle = render_sidebar_toggle(
            session_weak,
            layout,
            toggle_colors,
            theme,
            Some(toolbar_control_probe(Rc::clone(collector))),
        );
        let center_slot = layout.sidebar_icon_only && slot_w > 0.0;
        div()
            .flex_none()
            .when(slot_w > 0.0, |el| el.w(px(slot_w)))
            .flex()
            .items_center()
            .when(center_slot, Styled::justify_center)
            .when(!center_slot, |el| el.pl(theme.spacing.sidebar_padding))
            .child(toggle)
    });

    let nav_cluster = render_navigation_buttons(session_weak, nav, colors, theme, collector, false);
    use crate::plugins::slots::SlotSide::{After, Before};
    use kr_core::plugin::slots::SlotId::{ToolbarLeading, ToolbarTrailing};
    let plugin_slot = |id, side| {
        session
            .filter(|_| toolbar_width >= f32::from(theme.spacing.spring_width) * 8.0)
            .and_then(|session| session.plugin_slot(id, side, cx))
    };

    let horizontal = layout.tabs != TabLayout::Vertical;
    let library_in_toolbar = horizontal.then(|| {
        let owner = session_weak.clone();
        let hover = colors.hover;
        let library_chrome = session.map(|session| {
            crate::downloads::library_button_chrome(session, library_sprite.clone(), false, cx)
        });
        // The sidebar owns the shared Library sprite and its hover playback.
        let sidebar = session.map(|session| session.sidebar_entity().downgrade());
        let sprite_hover = move |hovered: bool, cx: &mut App| {
            if let Some(sidebar) = sidebar.as_ref() {
                let _played = sidebar.update(cx, |sidebar, cx| sidebar.hover_library(hovered, cx));
            }
        };
        let radius = theme.resolve_radius(theme.radii.button);
        let button = div()
            .id("toolbar-library")
            .role(Role::Button)
            .aria_label(t!("library-library"))
            .relative()
            .flex_none()
            .mx(theme.spacing.button_margin)
            .size(theme.spacing.button_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(HoverFill::button(hover, radius))
            .on_click(move |event, _, cx| {
                crate::session::commands::request(
                    &owner,
                    kr_core::command::UiCommand::Library(
                        kr_core::command::library::LibraryAction::Toggle,
                    ),
                    crate::session::commands::click_origin(event.modifiers()),
                    cx,
                );
            })
            .child(toolbar_control_probe(Rc::clone(collector)))
            .child(host_anchor_probe(
                Rc::clone(collector),
                false,
                AnchorTarget::Element(Element::Library),
            ))
            .map(|el| match library_chrome {
                Some((visual, hover)) => el.child(visual).on_hover(move |hovered, window, cx| {
                    sprite_hover(*hovered, cx);
                    hover(hovered, window, cx);
                }),
                None => el
                    .child(SpriteIcon::placed(
                        library_sprite,
                        LIBRARY.button_sprite_tile,
                    ))
                    .on_hover(move |hovered, _, cx| sprite_hover(*hovered, cx)),
            });
        FocusStop::new(button, radius)
    });

    let chat = session.and_then(|session| {
        let probe = toolbar_control_probe(Rc::clone(collector));
        chat_button(session, session_weak, colors, theme, Some(probe))
    });
    let app_menu = render_app_menu_button(session_weak, collector, false, colors, theme);
    let trailing_toggle = show_right_toggle.then(|| {
        render_sidebar_toggle(
            session_weak,
            layout,
            toggle_colors,
            theme,
            Some(toolbar_control_probe(Rc::clone(collector))),
        )
    });

    let btn_extent =
        f32::from(theme.spacing.button_size) + 2.0 * f32::from(theme.spacing.button_margin);
    let leading_est = if show_left_toggle {
        slot_w.max(btn_extent)
    } else {
        0.0
    } + 3.0 * btn_extent;
    let media_button = horizontal
        .then(|| session.and_then(|s| crate::media::toolbar_button(s, cx)))
        .flatten();
    let trailing_est = btn_extent
        + if horizontal { btn_extent } else { 0.0 }
        + if media_button.is_some() {
            btn_extent
        } else {
            0.0
        }
        + if chat.is_some() { btn_extent } else { 0.0 }
        + if show_right_toggle { btn_extent } else { 0.0 }
        + joined_width(layout);
    let (toolbar_actions, action_width) = session.map_or_else(
        || (Vec::new(), 0.0),
        |session| {
            ActionStrip::new(session, session_weak, collector, colors, false).toolbar(
                toolbar_width,
                leading_est + trailing_est,
                theme,
            )
        },
    );
    let trailing_est = trailing_est + action_width;

    let fixed_address_w =
        toolbar_address_width(layout, toolbar_width, leading_est, trailing_est, theme);
    let url_margin: f32 = theme.spacing.urlbar_margin.into();
    let pill_avail_w = fixed_address_w.map_or_else(
        || (toolbar_width - leading_est - trailing_est - 2.0 * url_margin).max(0.0),
        |w| {
            if layout.tabs == TabLayout::Compact {
                (w - 2.0 * url_margin).max(0.0)
            } else {
                w
            }
        },
    );

    let pill = build_address_pill(
        browser,
        layout,
        nav,
        colors,
        pill_avail_w,
        address_fade,
        session_weak,
        session,
        collector,
        window,
        theme,
    )
    .caption_probe(address_anchor_probe(Rc::clone(collector), false));

    let address_slot = if let Some(w) = fixed_address_w {
        if layout.tabs == TabLayout::Compact {
            div()
                .flex_none()
                .w(px(w))
                .px(theme.spacing.urlbar_margin)
                .flex()
                .items_center()
                .child(pill)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .px(theme.spacing.urlbar_margin)
                .flex()
                .items_center()
                .justify_center()
                .child(div().w(px(w)).child(pill))
        }
    } else {
        div()
            .flex_1()
            .min_w_0()
            .px(theme.spacing.urlbar_margin)
            .flex()
            .items_center()
            .child(pill)
    };

    div()
        .size_full()
        .flex()
        .items_center()
        .children(plugin_slot(ToolbarLeading, Before))
        .children(leading_toggle)
        .children(plugin_slot(ToolbarLeading, After))
        .child(nav_cluster)
        .child(address_slot)
        .when_some(compact_tab_strip, |el, strip| {
            el.child(div().flex_1().min_w_0().h_full().child(strip))
        })
        .children(dynamic_new_tab)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .children(toolbar_actions)
                .children(media_button)
                .children(library_in_toolbar)
                .children(
                    session.filter(|_| !docked_sidebar).and_then(|session| {
                        crate::plugins::mount::recovery(session, session_weak, cx)
                    }),
                )
                .children(plugin_slot(ToolbarTrailing, Before))
                .children(chat)
                .child(app_menu)
                .children(trailing_toggle)
                .children(plugin_slot(ToolbarTrailing, After))
                .when(layout.joined_captions, |el| {
                    el.child(joined_buttons(
                        session_weak,
                        session,
                        layout,
                        colors,
                        neutral,
                        collector,
                        theme,
                    ))
                }),
        )
        .into_any_element()
}

pub(super) fn render_new_tab_button(
    session: &WeakEntity<ShellSession>,
    colors: ToolbarColors,
    theme: &kr_ui::Theme,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
) -> AnyElement {
    let containers = session.clone();
    let session = session.clone();
    let measured = Rc::new(Cell::new(Bounds::default()));
    let measure = Rc::clone(&measured);
    let btn = IconButton::new(
        "top-chrome-new-tab",
        Icon::Role(IconRole::Add),
        t!("sidebar-new-tab"),
    )
    .tab_stop()
    .size(theme.spacing.button_size)
    .icon_size(theme.spacing.icon_size)
    .color(colors.icon)
    .surface(colors.surface)
    // New tab buttons follow the "New tab opens" setting (`shell.cpp:522-546`).
    .on_click(move |_, _, cx| {
        if let Some(session) = session.upgrade() {
            cx.defer(move |cx| session.update(cx, ShellSession::open_launcher));
        }
    });
    div()
        .flex_none()
        .mx(theme.spacing.button_margin)
        .child(
            div()
                .relative()
                .size(theme.spacing.button_size)
                .child(top_chrome_new_tab_probe(Rc::clone(collector)))
                .child(
                    canvas(
                        move |bounds, window, _| measure.set(window.visual_bounds(bounds)),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                    cx.stop_propagation();
                    let bounds = measured.get();
                    drop(containers.update(cx, |session, cx| {
                        let anchor = session.surface_bounds_to_frame(false, bounds);
                        let _ =
                            session.request_menu(MenuKind::NewTabContainers, 0, anchor, false, cx);
                    }));
                })
                .child(btn),
        )
        .into_any_element()
}
