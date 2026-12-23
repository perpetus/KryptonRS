use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ElementId, Entity, FontWeight, IntoElement, MouseButton, ObjectFit,
    Pixels, RenderImage, Rgba, Role, SharedString, WeakEntity, Window, canvas, deferred, div, img,
    px,
};
use kr_core::{
    core::{color::Color, ids::ActionId},
    model::{actions::ActionKind, menu::MenuKind, window::AnchorTarget},
    presentation::{
        actions::{ActionGlyph, ActionItem},
        menus::icons::host_menu_glyph_role,
    },
};
use kr_ui::{
    ActiveTheme as _, FocusStop, Icon, IconRole, IconView, Sprite, SpriteIcon, Theme,
    tokens::{
        chrome::{ACTION_BADGE, ADDRESS_CONTROLS},
        menus::TRANSLATION,
        tabs::TAB_DRAG,
        workspace::BOOST_TOOLS,
    },
};

use crate::{
    ShellSession,
    chrome::{
        backdrop::core_color_to_rgba,
        caption_controls::{
            CaptionControlsCollector, sidebar_control_probe, toolbar_control_probe,
        },
        host_anchors::host_anchor_probe,
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
    header::ToolbarColors,
};

use super::{
    ExtensionReorder,
    bookmark_feedback::{BookmarkContext, BookmarkFeedback, is_bookmark},
};

#[derive(IntoElement)]
pub(super) struct ActionTile {
    id: ActionId,
    kind: ActionKind,
    label: SharedString,
    tooltip: SharedString,
    glyph: SharedString,
    role: Option<IconRole>,
    badge: SharedString,
    badge_color: Color,
    badge_text_color: Color,
    enabled: bool,
    active: bool,
    colors: ToolbarColors,
    image: Option<Arc<RenderImage>>,
    session: WeakEntity<ShellSession>,
    collector: Option<Rc<RefCell<CaptionControlsCollector>>>,
    reorder: Option<Rc<ExtensionReorder>>,
    tools_visible: bool,
    field: bool,
    sidebar: bool,
}

impl ActionTile {
    pub(super) fn new(
        item: ActionItem<'_>,
        session: WeakEntity<ShellSession>,
        colors: ToolbarColors,
        field: bool,
        sidebar: bool,
    ) -> Self {
        let label: SharedString = item.label.to_owned().into();
        let tooltip = if item.tooltip.is_empty() {
            label.clone()
        } else {
            item.tooltip.to_owned().into()
        };
        let (glyph, role) = match item.glyph {
            ActionGlyph::Translate => (SharedString::default(), Some(IconRole::LocalLanguage)),
            ActionGlyph::Dictation => (SharedString::default(), Some(IconRole::Microphone)),
            ActionGlyph::Browser("") => (
                SharedString::default(),
                Some(if item.kind == ActionKind::Extension {
                    IconRole::PlugPuzzle
                } else {
                    IconRole::Settings
                }),
            ),
            ActionGlyph::Browser(glyph) => (
                glyph.to_owned().into(),
                host_menu_glyph_role(glyph).and_then(|icon| IconRole::from_name(icon.role.0)),
            ),
        };
        Self {
            id: item.id,
            kind: item.kind,
            label,
            tooltip,
            glyph,
            role,
            badge: item.badge.to_owned().into(),
            badge_color: item.badge_color,
            badge_text_color: item.badge_text_color,
            enabled: item.enabled,
            active: item.active,
            colors,
            image: None,
            session,
            collector: None,
            reorder: None,
            tools_visible: false,
            field,
            sidebar,
        }
    }

    pub(super) fn image(mut self, image: Option<Arc<RenderImage>>) -> Self {
        self.image = image;
        self
    }

    pub(super) fn collector(mut self, collector: Rc<RefCell<CaptionControlsCollector>>) -> Self {
        self.collector = Some(collector);
        self
    }

    /// Makes this extension tile draggable within its strip.
    pub(super) fn reorder(mut self, reorder: Option<Rc<ExtensionReorder>>) -> Self {
        self.reorder = reorder;
        self
    }

    /// Whether the Site Tools tile sits in an active, visible header.
    pub(super) const fn tools_visible(mut self, visible: bool) -> Self {
        self.tools_visible = visible;
        self
    }

    /// The looping Site Tools indicator over the active icon, in the bar's
    /// text ink (`ChromeHeader::RefreshToolsVisuals`,
    /// `chrome_header.cpp:1658-1683`). It exists only while it runs, so an
    /// inactive tile keeps no animation task.
    fn tools_indicator(&self, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let running = self.kind == ActionKind::SiteTools
            && self.active
            && self.tools_visible
            && cx.theme().animations_enabled(cx);
        if !running {
            return None;
        }
        let key = ("site-tools-indicator", self.id.get());
        let state = window.use_keyed_state(key, cx, |_, cx| ToolsIndicator {
            sprite: cx.new(|_| SpriteIcon::new(Sprite::BoostIndicator, BOOST_TOOLS.indicator_size)),
            ink: Cell::new(None),
        });
        let indicator = state.read(cx);
        let sprite = indicator.sprite.clone();
        let ink = self.colors.text;
        if indicator.ink.replace(Some(ink)) != Some(ink) {
            // The sprite notifies itself, so it updates after this render.
            let sprite = sprite.clone();
            cx.defer(move |cx| {
                sprite.update(cx, |sprite, cx| {
                    sprite.set_colors(ink, ink, false, cx);
                    sprite.set_loop(true, BOOST_TOOLS.animation_ms, cx);
                });
            });
        }
        // The 24 DIP sprite is centred on the icon cell, which clips it.
        let inset = (cx.theme().spacing.action_icon_size - BOOST_TOOLS.indicator_size) / 2.0;
        Some(
            div()
                .absolute()
                .left(inset)
                .top(inset)
                .size(BOOST_TOOLS.indicator_size)
                .child(sprite)
                .into_any_element(),
        )
    }

    fn content(&self, theme: &Theme, indicator: Option<AnyElement>) -> AnyElement {
        if self.kind == ActionKind::ZoomReset {
            return div()
                .text_size(theme.scale_font(theme.typography.size_small))
                .child(self.label.clone())
                .into_any_element();
        }
        let image_size = theme.spacing.action_icon_size;
        let icon = if self.kind == ActionKind::SiteTools {
            let name = if self.active {
                "site-tools-active"
            } else {
                "site-tools"
            };
            div()
                .relative()
                .size(image_size)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    IconView::new(Icon::Standalone(name))
                        .size(theme.spacing.icon_size)
                        .color(self.colors.icon),
                )
                .children(indicator)
                .into_any_element()
        } else if let Some(image) = &self.image {
            img(image.clone())
                .size(image_size)
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        } else if let Some(role) = self.role {
            IconView::new(role)
                .size(image_size)
                .color(self.colors.icon)
                .surface(self.colors.surface)
                .enabled(self.enabled)
                .into_any_element()
        } else {
            div()
                .font_family(theme.typography.icon_family.clone())
                .text_size(image_size)
                .child(self.glyph.clone())
                .into_any_element()
        };
        if self.badge.is_empty() {
            return icon;
        }
        let translate = self.kind == ActionKind::Translate;
        let tokens = ACTION_BADGE;
        let (foreground, background) = if translate || theme.system.high_contrast {
            (theme.palette.overlay, theme.palette.text)
        } else {
            (
                badge_color(self.badge_text_color, tokens.foreground),
                badge_color(self.badge_color, tokens.background),
            )
        };
        let badge = div()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.resolve_radius(tokens.radius))
            .bg(background)
            .text_color(foreground)
            .font_weight(FontWeight::BOLD)
            .child(self.badge.clone());
        if translate {
            return div()
                .flex()
                .items_center()
                .gap(TRANSLATION.chip_gap)
                .child(icon)
                .child(
                    badge
                        .min_w(TRANSLATION.chip_min_width)
                        .h(TRANSLATION.chip_height)
                        .px(TRANSLATION.chip_padding)
                        .text_size(theme.scale_font(theme.typography.size_small)),
                )
                .into_any_element();
        }
        let inset = (image_size - theme.spacing.icon_size) / 2.0;
        div()
            .relative()
            .size(image_size)
            .child(icon)
            .child(
                badge
                    .absolute()
                    .top(tokens.offset_top + inset)
                    .right(tokens.offset_end + inset)
                    .min_w(tokens.min_width)
                    .max_w(tokens.max_width)
                    .px(tokens.padding_inline)
                    .pb(tokens.padding_bottom)
                    .line_height(tokens.font_size)
                    .text_size(tokens.font_size),
            )
            .into_any_element()
    }
}

impl RenderOnce for ActionTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ("browser-action", self.id.get());
        let state = window.use_keyed_state(key, cx, |_, _| TileInput::default());
        let indicator = self.tools_indicator(window, cx);
        let theme = cx.theme();
        let bookmark = is_bookmark(self.kind, &self.glyph);
        let content = self.content(theme, indicator);
        let content = if bookmark {
            let context = self
                .session
                .upgrade()
                .and_then(|session| BookmarkContext::read(session.read(cx)));
            state
                .read(cx)
                .bookmark
                .paint(content, context, self.active, window, cx)
        } else {
            content
        };
        let tooltip = self.tooltip;
        let id = self.id;
        let sidebar = self.sidebar;
        let zoom = self.kind == ActionKind::ZoomReset;
        let translation_chip = self.kind == ActionKind::Translate && !self.badge.is_empty();
        let size = theme.spacing.button_size;
        let margin = theme.spacing.button_margin;
        let radius = theme.resolve_radius(theme.radii.button);
        let color = self.colors;
        let pressed = theme.palette.button_pressed;
        let active = theme.palette.tab_active;
        let anchor = self.collector.as_ref().map(|collector| {
            host_anchor_probe(Rc::clone(collector), sidebar, AnchorTarget::Action(id))
        });
        let probe = self.collector.map(|collector| {
            if sidebar {
                sidebar_control_probe(collector)
            } else {
                toolbar_control_probe(collector)
            }
        });
        let click_state = state.clone();
        let click_session = self.session.clone();
        let menu_state = state.clone();
        let right_down_state = state.clone();
        let right_up_out_state = state.clone();
        let reorder = self.reorder;
        let visual = reorder
            .as_ref()
            .map_or_else(Default::default, |reorder| reorder.visual(id));
        if visual.animating {
            window.request_animation_frame();
        }
        let click_reorder = reorder.clone();
        let paint_session = self.session.clone();
        let hover_session = self.session.clone();
        let menu_session = self.session;
        let enabled = self.enabled;
        let bookmark_unchecked = bookmark && !self.active;
        // A drag owns the pointer: siblings show no hover or press state, as
        // the strip's pointer capture keeps them from seeing it.
        let interactive = enabled && !visual.dragging;
        let (offset_x, offset_y) = visual.offset;
        let tile = div()
            .id(key)
            .role(Role::Button)
            .aria_label(if zoom { tooltip.clone() } else { self.label })
            .aria_disabled(!self.enabled)
            .relative()
            .flex_none()
            .h(size)
            .when(!self.field, |el| el.mx(margin).my(margin))
            .when(zoom, |el| {
                el.px(ADDRESS_CONTROLS.zoom_chip_padding).bg(color.field)
            })
            .when(translation_chip, |el| el.px(margin))
            .when(!zoom && !translation_chip, |el| el.w(size))
            .flex()
            .items_center()
            .justify_center()
            .text_color(color.icon)
            .rounded(radius)
            .when(
                self.active
                    && !matches!(
                        self.kind,
                        ActionKind::SiteTools | ActionKind::Translate | ActionKind::ZoomReset
                    ),
                |el| el.bg(active),
            )
            .when(offset_x != 0.0 || offset_y != 0.0, |el| {
                el.left(px(offset_x)).top(px(offset_y))
            })
            .when(visual.lifted, |el| el.opacity(TAB_DRAG.ghost_opacity))
            .when(interactive, |el| {
                el.hover(move |style| style.bg(color.hover))
                    .active(move |style| style.bg(pressed))
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if click_reorder
                    .as_ref()
                    .is_some_and(|reorder| reorder.suppresses_click())
                {
                    return;
                }
                if enabled
                    && let Some((session, rect)) =
                        anchor_rect(&click_session, &click_state, sidebar, cx)
                {
                    let owner = session.read(cx);
                    let browser = Rc::clone(owner.browser());
                    let pending = bookmark_unchecked
                        .then(|| BookmarkContext::read(owner))
                        .flatten();
                    let feedback = click_state.downgrade();
                    let session = session.downgrade();
                    cx.defer(move |cx| {
                        if let Some(pending) = pending
                            && let Some(session) = session.upgrade()
                            && BookmarkContext::read(session.read(cx)) == Some(pending)
                            && let Some(feedback) = feedback.upgrade()
                        {
                            feedback.read(cx).bookmark.arm(pending);
                        }
                        browser.invoke_action(id, rect, cx);
                    });
                }
            })
            .when(enabled && !zoom, |el| {
                el.on_mouse_down(MouseButton::Right, move |_, _, cx| {
                    right_down_state.read(cx).right_pressed.set(true);
                })
                .on_mouse_up_out(MouseButton::Right, move |_, _, cx| {
                    right_up_out_state.read(cx).right_pressed.set(false);
                })
                .on_mouse_up(MouseButton::Right, move |event, _, cx| {
                    if !menu_state.read(cx).right_pressed.replace(false) {
                        return;
                    }
                    cx.stop_propagation();
                    if let Some((session, rect)) =
                        anchor_rect(&menu_session, &menu_state, sidebar, cx)
                    {
                        let full_context = event.modifiers.shift;
                        cx.defer(move |cx| {
                            session.update(cx, |session, cx| {
                                let _requested = session.request_menu(
                                    MenuKind::Action,
                                    id.get(),
                                    rect,
                                    full_context,
                                    cx,
                                );
                            });
                        });
                    }
                })
            })
            .when(!tooltip.is_empty(), |el| {
                let owner = ElementId::from(key);
                el.on_hover(move |&hovered, window, cx| {
                    if !hovered {
                        tooltip_leave(&owner, cx);
                    } else if let Some(session) = hover_session.upgrade() {
                        let host = Rc::clone(session.read(cx).host());
                        tooltip_hover(owner.clone(), tooltip.clone(), host, window, cx);
                    }
                })
                .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
            })
            .children(probe)
            .children(anchor)
            .child(
                canvas(
                    {
                        let reorder = reorder.clone();
                        move |bounds, _, cx| {
                            state.read(cx).bounds.set(bounds);
                            if let Some(reorder) = &reorder {
                                reorder.note_bounds(id, bounds, visual.offset);
                            }
                        }
                    },
                    move |_, (), window, _| {
                        if let Some(reorder) = &reorder
                            && reorder.is_first(id)
                        {
                            reorder.paint(&paint_session, window);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(content);
        let tile = if enabled {
            FocusStop::new(tile, radius).into_any_element()
        } else {
            tile.into_any_element()
        };
        // The lifted tile paints above its siblings (`Canvas.ZIndex + 1`).
        if visual.lifted {
            deferred(tile).with_priority(1).into_any_element()
        } else {
            tile
        }
    }
}

struct ToolsIndicator {
    sprite: Entity<SpriteIcon>,
    /// The ink last sent to the sprite.
    ink: Cell<Option<Rgba>>,
}

#[derive(Default)]
struct TileInput {
    bounds: Cell<Bounds<Pixels>>,
    right_pressed: Cell<bool>,
    bookmark: BookmarkFeedback,
}

fn badge_color(host: Color, fallback: Rgba) -> Rgba {
    let host = core_color_to_rgba(host);
    if host.a > 0.0 { host } else { fallback }
}

fn anchor_rect(
    session: &WeakEntity<ShellSession>,
    input: &Entity<TileInput>,
    sidebar: bool,
    cx: &App,
) -> Option<(Entity<ShellSession>, kr_core::core::geometry::Rect)> {
    let session = session.upgrade()?;
    let rect = session
        .read(cx)
        .surface_bounds_to_frame(sidebar, input.read(cx).bounds.get());
    (!rect.is_empty()).then_some((session, rect))
}
