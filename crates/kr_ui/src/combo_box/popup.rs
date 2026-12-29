//! Owned dropdown windows. Their parent retains the ComboBox selection.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, FocusHandle, Font, Global, KeyDownEvent, Pixels, Render,
    Role, ScrollHandle, Subscription, TextRun, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowId, WindowKind, WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, relative, size, transformed,
};

use super::{ComboBoxItem, SelectHandler, ToggleOpenHandler};
use crate::{
    ActiveTheme as _, Appearance, IconRole, IconView, Look, MenuDensity, PopupShadowCache,
    PopupShadowDepth, PopupShadowInsets, PopupShadowSpec, Theme,
    color::argb,
    layout_rounding::round_layout,
    popup_entrance::AnchoredEntrance,
    tokens::{menus::MENU_LINE_HEIGHT, motion::PopupEntranceMotion, settings::SETTINGS},
};

// ComboBoxItem and ItemsPresenter stock templates.
const ITEM_MARGIN_X: Pixels = px(5.0);
const ITEM_MARGIN_Y: Pixels = px(2.0);
const ITEM_PADDING_X: Pixels = px(11.0);
const ITEM_PADDING_TOP: Pixels = px(5.0);
const ITEM_PADDING_BOTTOM: Pixels = px(7.0);
const ITEM_CORNER: Pixels = px(3.0);
const POPUP_PADDING_Y: Pixels = px(4.0);
const ACCENT_BAR_W: Pixels = px(3.0);
const ACCENT_BAR_H: Pixels = px(16.0);
const ACCENT_BAR_RADIUS: Pixels = px(1.5);
const ACCENT_BAR_INSET: Pixels = px(1.0);
const ACCENT_PRESS_SCALE: f32 = 0.625;
const COMBO_ITEM_GROUP: &str = "combo-box-item-state";
/// The check mark that other looks draw after the current choice.
const MARK_SIZE: Pixels = px(14.0);
const MARK_GAP: Pixels = px(12.0);

/// Spacing of the list and its rows.
struct RowSizes {
    popup_block: Pixels,
    margin_inline: Pixels,
    margin_block: Pixels,
    padding_inline: Pixels,
    padding_top: Pixels,
    padding_bottom: Pixels,
    mark: Pixels,
}

impl RowSizes {
    fn of(theme: &Theme) -> Self {
        if theme.look == Look::Windows {
            return Self {
                popup_block: POPUP_PADDING_Y,
                margin_inline: ITEM_MARGIN_X,
                margin_block: ITEM_MARGIN_Y,
                padding_inline: ITEM_PADDING_X,
                padding_top: ITEM_PADDING_TOP,
                padding_bottom: ITEM_PADDING_BOTTOM,
                mark: Pixels::ZERO,
            };
        }
        let row = theme.menu_metrics_at(MenuDensity::Compact);
        let text = (theme.settings_font(SETTINGS.body_size) * MENU_LINE_HEIGHT).round();
        let block = ((row.row_min_height - text) * 0.5).max(px(2.0));
        Self {
            popup_block: theme.sizes.menu.padding,
            margin_inline: theme.sizes.menu.padding,
            margin_block: Pixels::ZERO,
            padding_inline: row.row_padding_inline,
            padding_top: block,
            padding_bottom: block,
            mark: MARK_SIZE + MARK_GAP,
        }
    }
}

/// Native material behind a popup card.
pub trait PopupMaterial {
    /// Whether the system material is active or expected to attach.
    fn expected(&self, cx: &App) -> bool;

    /// Moves the material on the card's clock, or tells that it cannot.
    fn play_entrance(&self, motion: PopupEntranceMotion) -> bool;
}

/// The material one popup window owns.
pub type DropdownMaterial = Box<dyn PopupMaterial>;
/// Attaches native material to the popup card on supported platforms.
pub type DropdownMaterialFactory =
    Rc<dyn Fn(&Window, Bounds<Pixels>, &mut App) -> Option<DropdownMaterial>>;

#[derive(Default)]
struct Dropdowns {
    material: HashMap<WindowId, DropdownMaterialFactory>,
    open: HashMap<WindowId, Active>,
}

impl Global for Dropdowns {}

struct Active {
    valid: Rc<Cell<bool>>,
    anchor: Bounds<Pixels>,
    popup: Option<WindowHandle<Dropdown>>,
}

/// Dismisses the dropdown on an owner click outside its own faceplate.
pub fn dismiss_on_owner_press(owner: &Window, point: gpui::Point<Pixels>, cx: &mut App) -> bool {
    let id = owner.window_handle().window_id();
    let outside = cx
        .try_global::<Dropdowns>()
        .and_then(|popups| popups.open.get(&id))
        .is_some_and(|active| !active.anchor.contains(&point));
    if outside {
        close(id, cx);
    }
    outside
}

/// Sets the material factory for ComboBoxes in the owner window.
pub fn set_dropdown_material(owner: &Window, factory: DropdownMaterialFactory, cx: &mut App) {
    if !cx.has_global::<Dropdowns>() {
        cx.set_global(Dropdowns::default());
    }
    cx.global_mut::<Dropdowns>()
        .material
        .insert(owner.window_handle().window_id(), factory);
}

/// Hides the ComboBox popup before hiding its owner.
pub fn close_owned_dropdown(owner: &Window, cx: &mut App) {
    close(owner.window_handle().window_id(), cx);
}

/// Removes the factory when the ComboBox owner is destroyed.
pub fn release_dropdown_owner(owner: &Window, cx: &mut App) {
    let id = owner.window_handle().window_id();
    close(id, cx);
    if cx.has_global::<Dropdowns>() {
        cx.global_mut::<Dropdowns>().material.remove(&id);
    }
}

fn close(id: WindowId, cx: &mut App) {
    if !cx.has_global::<Dropdowns>() {
        return;
    }
    if let Some(active) = cx.global_mut::<Dropdowns>().open.remove(&id) {
        active.valid.set(false);
        if let Some(popup) = active.popup {
            let _closed = popup.update(cx, |_, window, _| {
                window.hide_anchored_popup();
                window.remove_window();
            });
        }
    }
}

pub(super) struct Request {
    pub items: Vec<ComboBoxItem>,
    pub selected: Option<usize>,
    pub maximum_height: Pixels,
    pub on_select: Option<SelectHandler>,
    pub on_toggle: Option<ToggleOpenHandler>,
}

pub(super) fn open(owner: &mut Window, anchor: Bounds<Pixels>, request: Request, cx: &mut App) {
    if !owner.is_window_active() {
        if let Some(toggle) = &request.on_toggle {
            toggle(false, owner, cx);
        }
        return;
    }
    let parent = owner.window_handle();
    let id = parent.window_id();
    if !cx.has_global::<Dropdowns>() {
        cx.set_global(Dropdowns::default());
    }
    close(id, cx);
    let valid = Rc::new(Cell::new(true));
    cx.global_mut::<Dropdowns>().open.insert(
        id,
        Active {
            valid: valid.clone(),
            anchor,
            popup: None,
        },
    );
    let theme = cx.theme();
    let scale = owner.scale_factor();
    let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
    let depth = PopupShadowDepth::Medium { tier: 0 };
    let insets = if show_shadows {
        PopupShadowInsets::for_depth(depth, scale)
    } else {
        PopupShadowInsets {
            left_px: 0,
            top_px: 0,
            right_px: 0,
            bottom_px: 0,
            scale_factor: scale,
        }
    };
    let radius = theme.resolve_radius(theme.radii.overlay_resource);
    let shadow = show_shadows.then_some(PopupShadowSpec {
        depth,
        scale_factor: scale,
        corner_radius_dip: f32::from(radius),
        appearance: theme.appearance,
    });
    let border = round_layout(theme.sizes.menu.border_width, owner);
    let rows = RowSizes::of(theme);
    let inner_top = rows.popup_block + border;
    let (natural_width, rows_height, selected_center) = measure(&request, owner, cx);
    let work = owner.display(cx).map_or_else(
        || owner.viewport_size(),
        |display| display.visible_bounds().size,
    );
    let width =
        (natural_width + 2.0 * (rows.padding_inline + rows.margin_inline + border) + rows.mark)
            .max(anchor.size.width)
            .min((work.width - insets.horizontal_dip()).max(px(1.0)));
    let height = (rows_height + 2.0 * inner_top)
        .max(anchor.size.height)
        .min(request.maximum_height)
        .min((work.height - insets.vertical_dip()).max(px(1.0)));
    let list_height = (height - 2.0 * inner_top).max(px(0.0));
    let scroll = ScrollHandle::new();
    let offset = (selected_center - list_height / 2.0)
        .max(px(0.0))
        .min((rows_height - list_height).max(px(0.0)));
    scroll.set_offset(point(px(0.0), -offset));
    let bounds = Bounds::new(
        point(insets.left_dip(), insets.top_dip()),
        size(width, height),
    );
    let extent = size(
        width + insets.horizontal_dip(),
        height + insets.vertical_dip(),
    );
    let popup_options = PopupOptions {
        parent,
        anchor_rect: anchor,
        anchor: PopupAnchor::TopLeft,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::SLIDE_Y,
        // The selected item's centre opens over the faceplate. Clamp the
        // popup at screen edges, as WinUI's non-pannable layout does.
        offset: point(
            -insets.left_dip(),
            anchor.size.height / 2.0 - selected_center + offset - inner_top - insets.top_dip(),
        ),
        grab: true,
    };
    let factory = cx.global::<Dropdowns>().material.get(&id).cloned();
    let open_valid = valid.clone();
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                extent,
            ))),
            titlebar: None,
            kind: WindowKind::AnchoredPopup(popup_options.clone()),
            focus: false,
            show: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..WindowOptions::default()
        },
        move |window, cx| {
            cx.new(|cx| {
                let material = factory.and_then(|factory| factory(window, bounds, cx));
                let entrance = enter(material.as_ref(), bounds, window, cx);
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                let toggle = request.on_toggle.clone();
                let should_close = open_valid.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    if !should_close.get() {
                        return true;
                    }
                    let toggle = toggle.clone();
                    let valid = should_close.clone();
                    cx.defer(move |cx| {
                        if valid.get() {
                            finish(parent, toggle.as_ref(), None, cx);
                        }
                    });
                    false
                });
                let activation =
                    cx.observe_window_activation(window, |this: &mut Dropdown, window, cx| {
                        if window.is_window_active() {
                            this.was_active = true;
                        } else if this.was_active && this.valid.get() {
                            this.commit(None, cx);
                        }
                    });
                window.set_anchored_popup_hit_bounds(Some(bounds));
                Dropdown {
                    parent,
                    request,
                    focus,
                    bounds,
                    material,
                    entrance,
                    shadow,
                    radius,
                    border,
                    scroll,
                    valid: open_valid,
                    was_active: false,
                    hovered: None,
                    _activation: activation,
                }
            })
        },
    );
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let Ok(popup) = opened else {
                if valid.get() {
                    close(id, cx);
                }
                return;
            };
            if !valid.get() {
                let _closed = popup.update(cx, |_, window, _| window.remove_window());
                return;
            }
            if let Some(active) = cx.global_mut::<Dropdowns>().open.get_mut(&id) {
                active.popup = Some(popup);
            }
            let _shown = popup.update(cx, |_, window, _| {
                window.show_anchored_popup(&popup_options, extent, true);
            });
        });
    })
    .detach();
}

/// The list grows out of the field it covers, together with its material.
fn enter(
    material: Option<&DropdownMaterial>,
    card: Bounds<Pixels>,
    window: &Window,
    cx: &App,
) -> AnchoredEntrance {
    let mut entrance = AnchoredEntrance::on_new_window(window);
    let motion = entrance.start_over(window.anchored_popup_anchor_bounds(), card, cx);
    if motion.is_some_and(|motion| {
        material.is_some_and(|material| material.expected(cx) && !material.play_entrance(motion))
    }) {
        entrance.stop();
    }
    entrance
}

fn measure(request: &Request, window: &Window, cx: &App) -> (Pixels, Pixels, Pixels) {
    let theme = cx.theme();
    let rows = RowSizes::of(theme);
    let center_index = request.selected.unwrap_or(request.items.len() / 2);
    let mut width = px(0.0);
    let mut height = px(0.0);
    let mut center = px(0.0);
    for (index, item) in request.items.iter().enumerate() {
        let font_size = theme.settings_font(if item.selectable {
            SETTINGS.body_size
        } else {
            SETTINGS.description_size
        });
        let run = TextRun {
            len: item.label.len(),
            font: Font {
                family: item
                    .font_family
                    .clone()
                    .unwrap_or_else(|| theme.typography.family.clone()),
                ..Font::default()
            },
            color: theme.palette.text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(item.label.clone(), font_size, &[run], None);
        let item_height = (font_size * MENU_LINE_HEIGHT).round()
            + rows.padding_top
            + rows.padding_bottom
            + 2.0 * rows.margin_block;
        width = width.max(line.width);
        if index == center_index {
            center = height + item_height / 2.0;
        }
        height += item_height;
    }
    (width, height, center)
}

fn finish(
    owner: AnyWindowHandle,
    toggle: Option<&ToggleOpenHandler>,
    select: Option<(&SelectHandler, usize)>,
    cx: &mut App,
) {
    close(owner.window_id(), cx);
    let _updated = cx.update_window(owner, |_, window, cx| {
        if let Some(toggle) = toggle {
            toggle(false, window, cx);
        }
        if let Some((handler, index)) = select {
            handler(index, window, cx);
        }
    });
}

struct Dropdown {
    parent: AnyWindowHandle,
    request: Request,
    focus: FocusHandle,
    bounds: Bounds<Pixels>,
    material: Option<DropdownMaterial>,
    entrance: AnchoredEntrance,
    shadow: Option<PopupShadowSpec>,
    radius: Pixels,
    border: Pixels,
    scroll: ScrollHandle,
    valid: Rc<Cell<bool>>,
    was_active: bool,
    /// The row under the pointer, in looks that draw it themselves.
    hovered: Option<usize>,
    _activation: Subscription,
}

impl Dropdown {
    fn commit(&self, index: Option<usize>, cx: &mut Context<Self>) {
        let owner = self.parent;
        let select = self.request.on_select.clone();
        let toggle = self.request.on_toggle.clone();
        let valid = self.valid.clone();
        cx.defer(move |cx| {
            if valid.get() {
                finish(owner, toggle.as_ref(), select.as_ref().zip(index), cx);
            }
        });
    }

    fn hover(&mut self, index: usize, over: bool, cx: &mut Context<Self>) {
        let hovered = if over {
            Some(index)
        } else {
            self.hovered.filter(|row| *row != index)
        };
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => self.commit(None, cx),
            "enter" | "space" => self.commit(self.request.selected, cx),
            "up" | "down" | "home" | "end" => {
                let selected = self.request.selected;
                let mut selectable = self
                    .request
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.selectable)
                    .map(|(i, _)| i);
                self.request.selected = match key {
                    "up" => selectable
                        .rev()
                        .find(|&index| selected.is_none_or(|i| index < i)),
                    "down" => selectable.find(|&index| selected.is_none_or(|i| index > i)),
                    "home" => selectable.next(),
                    _ => selectable.next_back(),
                }
                .or(selected);
                self.hovered = None;
                if let Some(index) = self.request.selected {
                    self.scroll.scroll_to_item(index);
                }
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Dropdown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let shadow = self.shadow.and_then(|spec| {
            PopupShadowCache::get_or_request(spec, cx, move |cx| {
                let _updated = weak.update(cx, |_, cx| cx.notify());
            })
        });
        let theme = cx.theme();
        let background = if self
            .material
            .as_ref()
            .is_some_and(|material| material.expected(cx))
        {
            gpui::transparent_black().into()
        } else {
            theme.menu.background
        };
        let rows = RowSizes::of(theme);
        let highlight = theme.look_colors().map(|_| theme.menu_highlight());
        let (selected_bg, pressed) = if let Some(highlight) = highlight {
            (highlight.hover, highlight.pressed)
        } else if theme.system.high_contrast {
            (theme.palette.tab_active, theme.palette.button_pressed)
        } else {
            match theme.appearance {
                Appearance::Dark => (argb(0x0fff_ffff), argb(0x0aff_ffff)),
                Appearance::Light => (argb(0x0900_0000), argb(0x0600_0000)),
            }
        };
        let accent = theme.accent;
        let item_radius = theme.corner(|corners| corners.menu_item, ITEM_CORNER);
        let pill_radius = theme.resolve_radius(ACCENT_BAR_RADIUS);
        let popup = div()
            .relative()
            .size_full()
            .id("combo-box-popup")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .when_some(shadow, |el, shadow| {
                el.child(div().absolute().inset_0().child(shadow.render_layer()))
            })
            .child(
                div()
                    .id("combo-box-items")
                    .absolute()
                    .left(self.bounds.origin.x)
                    .top(self.bounds.origin.y)
                    .w(self.bounds.size.width)
                    .h(self.bounds.size.height)
                    .flex()
                    .flex_col()
                    .py(rows.popup_block)
                    .overflow_hidden()
                    .rounded(self.radius)
                    .border(self.border)
                    .border_color(theme.menu.border)
                    .bg(background)
                    .shadow(theme.surface_shadows(Vec::new()))
                    .child(
                        div()
                            .id("combo-box-item-list")
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(self.request.items.iter().enumerate().map(
                                |(index, item)| {
                                    let selected = self.request.selected == Some(index);
                                    let lit = highlight.is_some()
                                        && item.selectable
                                        && self.hovered.map_or(selected, |row| row == index);
                                    let ink = highlight
                                        .and_then(|highlight| highlight.ink)
                                        .filter(|_| lit)
                                        .unwrap_or(theme.palette.text);
                                    div()
                                        .id(("combo-box-item", index))
                                        .relative()
                                        .flex_none()
                                        .self_stretch()
                                        .mx(rows.margin_inline)
                                        .my(rows.margin_block)
                                        .rounded(item_radius)
                                        .px(rows.padding_inline)
                                        .pt(rows.padding_top)
                                        .pb(rows.padding_bottom)
                                        .flex()
                                        .items_center()
                                        .when(item.selectable, |el| {
                                            el.role(Role::MenuItem)
                                                .aria_label(item.label.clone())
                                                .cursor_pointer()
                                                .group(COMBO_ITEM_GROUP)
                                                .map(|el| match highlight {
                                                    Some(highlight) => el
                                                        .border_1()
                                                        .border_color(gpui::transparent_black())
                                                        .when(lit, |el| {
                                                            el.bg(highlight.hover).when_some(
                                                                highlight.outline,
                                                                Styled::border_color,
                                                            )
                                                        })
                                                        .on_hover(cx.listener(
                                                            move |this, over: &bool, _, cx| {
                                                                this.hover(index, *over, cx);
                                                            },
                                                        )),
                                                    None => el
                                                        .hover(move |el| {
                                                            el.bg(if selected {
                                                                pressed
                                                            } else {
                                                                selected_bg
                                                            })
                                                        })
                                                        .active(move |el| el.bg(pressed))
                                                        .when(selected, |el| el.bg(selected_bg)),
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.commit(Some(index), cx);
                                                }))
                                        })
                                        .when(
                                            item.selectable && selected && highlight.is_none(),
                                            |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .left(ACCENT_BAR_INSET)
                                                        .top_0()
                                                        .bottom_0()
                                                        .flex()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .id("selection-pill")
                                                                .w(ACCENT_BAR_W)
                                                                .h(ACCENT_BAR_H)
                                                                .rounded(pill_radius)
                                                                .bg(accent)
                                                                .group_active(
                                                                    COMBO_ITEM_GROUP,
                                                                    |pill| {
                                                                        pill.h(ACCENT_BAR_H
                                                                            * ACCENT_PRESS_SCALE)
                                                                    },
                                                                ),
                                                        ),
                                                )
                                            },
                                        )
                                        .child(
                                            div()
                                                .when(highlight.is_some(), Styled::flex_1)
                                                .min_w_0()
                                                .truncate()
                                                .line_height(relative(MENU_LINE_HEIGHT))
                                                .text_size(theme.settings_font(
                                                    if item.selectable {
                                                        SETTINGS.body_size
                                                    } else {
                                                        SETTINGS.description_size
                                                    },
                                                ))
                                                .text_color(if item.selectable {
                                                    ink
                                                } else {
                                                    theme.palette.text_muted
                                                })
                                                .when_some(
                                                    item.font_family.clone(),
                                                    Styled::font_family,
                                                )
                                                .child(item.label.clone()),
                                        )
                                        .when(
                                            item.selectable && selected && highlight.is_some(),
                                            |el| {
                                                el.child(
                                                    IconView::new(IconRole::Check)
                                                        .size(MARK_SIZE)
                                                        .color(ink)
                                                        .two_tone(false),
                                                )
                                            },
                                        )
                                },
                            )),
                    ),
            );
        let layer = Bounds::new(gpui::Point::default(), window.viewport_size());
        if let Some(sample) = self.entrance.sample(layer, window, cx) {
            window.set_anchored_popup_hit_bounds(Some(sample.input_bounds(self.bounds)));
            transformed(popup, sample.transform).into_any_element()
        } else {
            window.set_anchored_popup_hit_bounds(Some(self.bounds));
            popup.into_any_element()
        }
    }
}
