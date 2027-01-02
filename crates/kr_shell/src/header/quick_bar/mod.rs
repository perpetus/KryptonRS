//! The quick window's bar: "Open in", Back, the address and the caption
//! buttons (`ChromeHeader::EnsureQuickBar`, `chrome_header.cpp:628-1004`).

mod address;
mod captions;
mod loading;
mod promote;
mod window_drag;

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FontWeight, MouseButton, Pixels, Rgba, Role,
    SharedString, Stateful, Subscription, WeakEntity, Window, canvas, div, px,
};
use kr_core::{
    core::color::Color,
    model::{
        menu::MenuKind,
        navigation::{NavCommand, SecurityLevel},
        window::{Element, WindowFlag},
    },
    presentation::{
        address::{AddressDisplayText, present_address},
        loading_progress::{LoadingProgressTheme, present_loading_progress},
        quick_window::present_quick_window,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconArtwork, IconButton, IconRole, Theme,
    tokens::settings::{QUICK_WINDOW, QuickWindowPalette},
};

use self::{
    address::FieldContent,
    loading::LoadingLift,
    promote::{Anchor, PromoteLabel, anchor_probe},
    window_drag::WindowDrag,
};
use super::{ToolbarColors, address_pill::security_icon_role};
use crate::{
    Browser, ShellSession,
    chrome::{
        caption_controls::{
            CaptionControlsCollector, schedule_caption_publish, security_anchor_probe,
            toolbar_control_probe,
        },
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
    toolbar::ActionStrip,
};

/// What the bar's controls call.
struct QuickHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
}

/// The bar's colours (`SetQuickBarPalette`, `chrome_header.cpp:859-907`).
struct QuickPalette {
    surface: Rgba,
    ink: Rgba,
    muted: Rgba,
    space: Rgba,
    chip: Rgba,
    chip_ink: Rgba,
    line: Rgba,
    hover: Rgba,
    pressed: Rgba,
    chevron_opacity: f32,
}

impl QuickPalette {
    /// Tinted chrome text decides the side: its Space may differ from the
    /// theme's own light or dark mode.
    fn resolve(chrome_text: Rgba, theme: &Theme) -> Self {
        if theme.system.high_contrast {
            let palette = &theme.palette;
            return Self {
                surface: theme.menu.background,
                ink: palette.text,
                muted: palette.text,
                space: palette.text,
                chip: palette.pill,
                chip_ink: palette.text,
                line: palette.separator,
                hover: palette.button_hover,
                pressed: palette.button_pressed,
                chevron_opacity: 1.0,
            };
        }
        let light_text = 2.0 * (chrome_text.r + chrome_text.g + chrome_text.b) > 3.0;
        let palette = if light_text {
            QuickWindowPalette::DARK
        } else {
            QuickWindowPalette::LIGHT
        };
        Self {
            surface: palette.surface,
            ink: palette.ink,
            muted: palette.muted,
            space: palette.space,
            chip: palette.shortcut_surface,
            chip_ink: palette.shortcut_ink,
            line: palette.line,
            hover: palette.hover,
            pressed: palette.pressed,
            chevron_opacity: QUICK_WINDOW.chevron_opacity,
        }
    }
}

/// What one render reads from the session.
struct BarContent {
    launcher: bool,
    promote: Option<PromoteLabel>,
    can_go_back: bool,
    maximized: bool,
    address: SharedString,
    placeholder: bool,
    /// The site button's level, when the field shows one.
    security: Option<SecurityLevel>,
    profile: Option<(SharedString, SharedString)>,
    /// How far the page has loaded, while the field shows it.
    loading: Option<f32>,
}

impl BarContent {
    fn read(session: &ShellSession) -> Self {
        let layout = session.layout();
        let store = session.store();
        let launcher = layout.address_only;
        let chrome = store.window();
        let nav = session.nav_state();
        let display = present_address(
            store.navigation(),
            store.command_bar(),
            &layout,
            chrome.prefs().flags,
            session.toolbar_actions().rows(),
        );
        let (address, placeholder) = match display.text {
            AddressDisplayText::Browser(text) => (SharedString::from(text.to_owned()), false),
            AddressDisplayText::Placeholder(_) => (t!("address-address"), true),
        };
        let quick = present_quick_window(&layout, chrome, store.workspaces(), store.library());
        let promote = (!launcher && session.browser().can_promote_quick_window()).then(|| {
            let (name, short_name, shortcut) = quick.as_ref().map_or(("", "", ""), |quick| {
                let short_name = quick.info.space_short_name.as_str();
                let name = if quick.workspace_name.is_empty() {
                    short_name
                } else {
                    quick.workspace_name
                };
                (name, short_name, quick.info.promote_shortcut.as_str())
            });
            PromoteLabel {
                name: name.to_owned().into(),
                short_name: short_name.to_owned().into(),
                shortcut: shortcut.to_owned().into(),
                chooser: quick.is_some(),
            }
        });
        let profile = quick
            .as_ref()
            .map(|quick| quick.info)
            .filter(|info| !launcher && !info.profile_name.is_empty())
            .map(|info| {
                (
                    info.profile_name.clone().into(),
                    info.profile_glyph.clone().into(),
                )
            });
        let flags = chrome.window.flags;
        // Only the phase and the amount are read, so the colours don't matter.
        let progress = present_loading_progress(
            store.navigation(),
            store.command_bar(),
            &layout,
            LoadingProgressTheme {
                accent: Color(0),
                text: Color(0),
                dark: false,
                workspace: None,
            },
        );
        let loading =
            (!launcher && progress.visible && nav.is_loading && !flags.has(WindowFlag::Fullscreen))
                .then_some(progress.state.progress);
        Self {
            launcher,
            promote,
            can_go_back: !launcher && nav.can_go_back,
            maximized: flags.has(WindowFlag::Maximized),
            address,
            placeholder,
            security: (!launcher && profile.is_none() && display.security.visible)
                .then_some(display.security.level),
            profile,
            loading,
        }
    }
}

/// The field's ends and height, and how far its text is lifted (0 to 1).
struct FieldParts {
    leading: Option<AnyElement>,
    actions: Option<AnyElement>,
    height: Pixels,
    lift: f32,
}

/// The bar, kept apart from the full toolbar so load progress repaints only it.
pub(crate) struct QuickBar {
    session: WeakEntity<ShellSession>,
    collector: Rc<RefCell<CaptionControlsCollector>>,
    lift: LoadingLift,
    drag: WindowDrag,
    _subscriptions: [Subscription; 2],
}

impl QuickBar {
    pub(crate) fn new(session: &Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let (toolbar, loading, collector) = {
            let session = session.read(cx);
            (
                session.toolbar_signal(),
                session.loading_signal(),
                session
                    .horizontal_strip_entity()
                    .read(cx)
                    .caption_controls(),
            )
        };
        Self {
            session: session.downgrade(),
            collector,
            lift: LoadingLift::default(),
            drag: WindowDrag::default(),
            _subscriptions: [
                cx.observe(&toolbar, |_, _, cx| cx.notify()),
                cx.observe(&loading, |_, _, cx| cx.notify()),
            ],
        }
    }

    /// Starts the bar's measuring pass for the window's drag regions.
    fn pass_probe(&self) -> impl IntoElement + use<> {
        let collector = Rc::clone(&self.collector);
        let session = self.session.clone();
        canvas(
            move |bounds, window, cx| {
                {
                    let mut collector = collector.borrow_mut();
                    collector.begin_toolbar_pass(
                        window.window_handle().window_id(),
                        bounds.origin,
                        true,
                        true,
                    );
                    collector.queue_reveal_root_if_needed(window, cx);
                }
                schedule_caption_publish(&collector, &session, window);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn leading(
        &self,
        host: &QuickHost,
        content: &BarContent,
        colors: ToolbarColors,
        palette: &QuickPalette,
        theme: &Theme,
    ) -> Option<AnyElement> {
        if let Some((name, glyph)) = &content.profile {
            return Some(profile_button(host, name, glyph, palette, theme));
        }
        let level = content.security?;
        let session = host.session.clone();
        let size = QUICK_WINDOW.field_height.min(theme.spacing.button_size);
        let button = IconButton::new(
            "address-security",
            Icon::Role(security_icon_role(level)),
            t!("navigation-site-security"),
        )
        .tab_stop()
        .artwork(IconArtwork::FixedFluent)
        .size(size)
        .icon_size(theme.spacing.icon_size)
        .color(colors.icon)
        .surface(colors.surface)
        .on_click(move |event, _, cx| {
            cx.stop_propagation();
            let Some(session) = session.upgrade() else {
                return;
            };
            let full_context = event.modifiers().shift;
            cx.defer(move |cx| {
                session.update(cx, |session, cx| {
                    let anchor = session.element_anchor(Element::SecurityChip);
                    let _ = session.request_menu(MenuKind::Security, 0, anchor, full_context, cx);
                });
            });
        });
        Some(
            div()
                .relative()
                .size(size)
                .child(security_anchor_probe(Rc::clone(&self.collector), false))
                .child(button)
                .into_any_element(),
        )
    }

    fn address(
        &self,
        host: &QuickHost,
        content: &BarContent,
        parts: FieldParts,
        colors: ToolbarColors,
        theme: &Theme,
    ) -> impl IntoElement + use<> {
        const ID: &str = "address-pill";
        let FieldParts {
            leading,
            actions,
            height,
            lift,
        } = parts;
        let ink = if content.placeholder {
            colors.muted
        } else {
            colors.text
        };
        let font_size = theme.scale_font(theme.typography.size);
        let label = content.address.clone();
        let text = {
            let label = label.clone();
            let drag = self.drag.area(host.session.clone());
            move |width: Pixels| {
                div()
                    .relative()
                    .top(-QUICK_WINDOW.loading_lift * lift)
                    .w(width)
                    .h(height)
                    .line_height(height)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_center()
                    .text_size(font_size)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(label)
                    .child(drag)
                    .into_any_element()
            }
        };
        let collector = Rc::clone(&self.collector);
        // The gutters are empty bar space the system drags the window by. Only
        // what the field shows takes input.
        let content_element =
            FieldContent::new(QUICK_WINDOW.address_inset, text, move |placement, _| {
                let mut collector = collector.borrow_mut();
                collector.set_toolbar_address_field(placement.field);
                collector.push_toolbar_control(placement.leading);
                collector.push_toolbar_control(placement.actions);
                collector.push_toolbar_control(placement.text);
            })
            .leading(leading)
            .actions(actions);

        let browser = Rc::clone(&host.browser);
        let edit_browser = Rc::clone(&host.browser);
        let edit_session = host.session.clone();
        let radius = theme.corner(|corners| corners.address, QUICK_WINDOW.radius);
        let field = div()
            .id(ID)
            .role(Role::Button)
            .aria_label(label.clone())
            .relative()
            .flex_1()
            .min_w_0()
            .h(height)
            .mx(QUICK_WINDOW.field_margin)
            .rounded(radius)
            .bg(colors.field)
            .on_click(move |_, _, cx| {
                let browser = Rc::clone(&browser);
                cx.defer(move |cx| browser.request_address(cx));
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                if let Some(session) = edit_session.upgrade() {
                    let position = session
                        .read(cx)
                        .surface_point_to_frame(false, event.position);
                    let browser = Rc::clone(&edit_browser);
                    cx.defer(move |cx| browser.request_address_edit_menu(position, cx));
                }
            })
            .child(content_element)
            .children(
                content
                    .loading
                    .map(|progress| loading::progress_bar(progress, theme)),
            );
        FocusStop::new(with_tooltip(field, ID, label, &host.session), radius)
    }
}

impl Render for QuickBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let duration = if theme.animations_enabled(cx) && entity.read(cx).presented() {
            theme.duration(QUICK_WINDOW.loading_motion_ms)
        } else {
            Duration::ZERO
        };
        let session = entity.read(cx);
        let layout = session.layout();
        let content = BarContent::read(session);
        let (lift, lifting) = self.lift.sample(content.loading.is_some(), duration);
        let (ink, changing_ink) = session.control_ink(cx);
        if lifting || changing_ink {
            window.request_animation_frame();
        }
        let colors = ToolbarColors::resolve(theme, None, false).blend_ink(ink);
        let palette = QuickPalette::resolve(ink.text, theme);
        let host = QuickHost {
            session: self.session.clone(),
            browser: Rc::clone(session.browser()),
        };

        let actions = (!content.launcher)
            .then(|| {
                ActionStrip::new(session, &self.session, &self.collector, colors, false)
                    .every_page()
            })
            .filter(|tiles| !tiles.is_empty())
            .map(|tiles| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing.button_margin * 2.0)
                    .children(tiles)
                    .into_any_element()
            });
        let leading = self.leading(&host, &content, colors, &palette, theme);
        let field_height = if content.launcher {
            QUICK_WINDOW.launcher_field_height
        } else {
            QUICK_WINDOW.field_height
        }
        .min(px(layout.chrome_row_height));

        let back_width = if content.can_go_back {
            theme.spacing.button_size + QUICK_WINDOW.gap
        } else {
            px(0.0)
        };
        let promote_width = (px(layout.toolbar.width)
            - captions::width()
            - QUICK_WINDOW.gap
            - back_width
            - QUICK_WINDOW.address_minimum_width)
            .max(QUICK_WINDOW.open_minimum_width);
        let address = self.address(
            &host,
            &content,
            FieldParts {
                leading,
                actions,
                height: field_height,
                lift,
            },
            colors,
            theme,
        );
        let navigation = (content.promote.is_some() || content.can_go_back).then(|| {
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(QUICK_WINDOW.gap)
                .mr(QUICK_WINDOW.gap)
                .child(toolbar_control_probe(Rc::clone(&self.collector)))
                .children(
                    content
                        .promote
                        .map(|label| promote::render(&host, label, promote_width, &palette, theme)),
                )
                .when(content.can_go_back, |el| {
                    el.child(back_button(&host, colors, theme))
                })
        });
        let captions = (!content.launcher).then(|| {
            div()
                .relative()
                .flex_none()
                .child(toolbar_control_probe(Rc::clone(&self.collector)))
                .child(captions::render(
                    &host,
                    content.maximized,
                    window.is_window_active(),
                    colors.icon,
                    theme,
                ))
        });
        let (first, last) = if captions::leading() {
            (captions, None)
        } else {
            (None, captions)
        };
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .child(self.pass_probe())
            .children(first)
            .children(navigation)
            .child(address)
            .children(last)
            .into_any_element()
    }
}

fn back_button(host: &QuickHost, colors: ToolbarColors, theme: &Theme) -> impl IntoElement {
    let session = host.session.clone();
    IconButton::new(
        "nav-back",
        Icon::Role(IconRole::Back),
        t!("navigation-back"),
    )
    .tab_stop()
    .size(theme.spacing.button_size)
    .icon_size(theme.spacing.icon_size)
    .color(colors.icon)
    .surface(colors.surface)
    .on_click(move |event, _, cx| {
        crate::session::commands::request(
            &session,
            kr_core::command::UiCommand::Navigation(
                kr_core::command::navigation::NavigationAction::Step(NavCommand::Back),
            ),
            crate::session::commands::click_origin(event.modifiers()),
            cx,
        );
    })
}

/// The profile that owns the page, shown when there is more than one.
fn profile_button(
    host: &QuickHost,
    name: &SharedString,
    glyph: &SharedString,
    palette: &QuickPalette,
    theme: &Theme,
) -> AnyElement {
    const ID: &str = "quick-profile";
    let (hover, pressed) = (palette.hover, palette.pressed);
    let anchor = Anchor::default();
    let probe = anchor_probe(&anchor);
    let session = host.session.clone();
    let radius = theme.corner(
        |corners| corners.toolbar_button,
        QUICK_WINDOW.profile_radius,
    );
    let button = div()
        .id(ID)
        .role(Role::Button)
        .aria_label(name.clone())
        .relative()
        .flex()
        .items_center()
        .h(QUICK_WINDOW.field_height - QUICK_WINDOW.profile_inset * 2.0)
        .max_w(QUICK_WINDOW.profile_maximum_width)
        .px(QUICK_WINDOW.profile_padding_inline)
        .gap(QUICK_WINDOW.profile_gap)
        .rounded(radius)
        .text_color(palette.ink)
        .child(
            HoverFill::button(hover, radius)
                .base(palette.chip)
                .pressed(pressed),
        )
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            open_menu(&session, MenuKind::QuickWindowProfiles, &anchor, cx);
        })
        .child(probe)
        .when(!glyph.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .font_family(theme.typography.icon_family.clone())
                    .text_size(QUICK_WINDOW.profile_glyph_size)
                    .line_height(QUICK_WINDOW.profile_glyph_size)
                    .child(glyph.clone()),
            )
        })
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(
                    theme.scale_font(theme.typography.size) * QUICK_WINDOW.profile_text_scale,
                )
                .child(name.clone()),
        );
    let button = with_tooltip(button, ID, name.clone(), &host.session);
    FocusStop::new(button, radius).into_any_element()
}

/// Asks for a menu below the button whose bounds `anchor` holds.
fn open_menu(session: &WeakEntity<ShellSession>, kind: MenuKind, anchor: &Anchor, cx: &mut App) {
    let session = session.clone();
    let bounds = anchor.get();
    cx.defer(move |cx| {
        let _opened = session.update(cx, |session, cx| {
            let anchor = session.surface_bounds_to_frame(false, bounds);
            let _ = session.request_menu(kind, 0, anchor, false, cx);
        });
    });
}

/// Shows `text` over `button` after the hover delay.
fn with_tooltip(
    button: Stateful<Div>,
    owner: &'static str,
    text: SharedString,
    session: &WeakEntity<ShellSession>,
) -> Stateful<Div> {
    let session = session.clone();
    let owner = ElementId::from(owner);
    button
        .on_hover(move |&hovered, window, cx| {
            if !hovered {
                tooltip_leave(&owner, cx);
            } else if let Some(session) = session.upgrade() {
                let host = Rc::clone(session.read(cx).host());
                tooltip_hover(owner.clone(), text.clone(), host, window, cx);
            }
        })
        .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
}
