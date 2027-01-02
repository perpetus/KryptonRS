//! Materializes bounded declarative nodes with Krypton's own theme and controls.

use std::{collections::BTreeSet, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, ElementId, IntoElement, Pixels, Render, Rgba, Role, SharedString,
    WeakEntity, Window, div, img,
};
use kr_core::plugin::{
    actions::Action,
    slots::SlotId,
    view::{ColorToken, Icon, NodeKind, SizeToken, Text, UiNode},
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, FocusStop, IconRole, IconView, Theme};

use super::{catalog::Plugin, slots::Item};
use crate::ShellSession;

pub(super) struct SlotView {
    id: SlotId,
    items: Vec<Item>,
    counter: usize,
    switches: BTreeSet<(String, usize, usize)>,
    session: WeakEntity<ShellSession>,
}

impl SlotView {
    pub fn new(
        id: SlotId,
        items: Vec<Item>,
        counter: usize,
        session: WeakEntity<ShellSession>,
    ) -> Self {
        Self {
            id,
            items,
            counter,
            switches: BTreeSet::new(),
            session,
        }
    }

    pub fn set(&mut self, items: Vec<Item>, count: usize, cx: &mut Context<Self>) -> bool {
        let layout_changed = items.len() != self.items.len();
        if layout_changed
            || items.iter().zip(&self.items).any(|(new, old)| {
                new.index != old.index
                    || new.trial != old.trial
                    || !Arc::ptr_eq(&new.plugin, &old.plugin)
            })
        {
            self.items = items;
            self.switches.clear();
            cx.notify();
        }
        self.set_counter(count, cx);
        layout_changed
    }

    pub fn set_counter(&mut self, count: usize, cx: &mut Context<Self>) {
        if self.counter != count {
            self.counter = count;
            cx.notify();
        }
    }

    pub fn extent(&self, theme: &Theme) -> Pixels {
        let rows = if matches!(self.id, SlotId::ToolbarLeading | SlotId::ToolbarTrailing) {
            1
        } else {
            u16::try_from(self.items.len()).unwrap_or(1)
        };
        theme.spacing.field_height * f32::from(rows)
    }

    fn node(
        &self,
        node: &UiNode,
        item: &Item,
        next: &mut usize,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let index = *next;
        *next += 1;
        let gap = gap(node.style.gap, theme);
        let radius = theme.resolve_radius(radius(node.style.radius, theme));
        let base = div()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .text_color(color(node.style.color, theme))
            .when_some(node.style.background, |el, fill| {
                el.bg(color(fill, theme)).rounded(radius).px(gap)
            });
        match &node.kind {
            NodeKind::Row(children) | NodeKind::Column(children) => base
                .flex()
                .map(|el| {
                    if matches!(node.kind, NodeKind::Row(_)) {
                        el.items_center()
                    } else {
                        el.flex_col()
                    }
                })
                .gap(gap)
                .children(
                    children
                        .iter()
                        .map(|child| self.node(child, item, next, theme, cx)),
                )
                .into_any_element(),
            NodeKind::Text(text) => base
                .truncate()
                .child(match text {
                    Text::Label(label) => SharedString::from(label.clone()),
                    Text::SpaceTabCount => t!("plugins-tab-count", count = self.counter),
                })
                .into_any_element(),
            NodeKind::Icon(icon) => base
                .child(
                    IconView::new(icon_role(*icon))
                        .size(theme.spacing.icon_size)
                        .color(color(node.style.color, theme)),
                )
                .into_any_element(),
            NodeKind::Image { asset, label } => base
                .id(index)
                .role(Role::Image)
                .aria_label(label.clone())
                .children(
                    item.plugin
                        .assets
                        .get(asset)
                        .map(|image| img(Arc::clone(image)).size(theme.spacing.icon_size)),
                )
                .into_any_element(),
            NodeKind::Button { label, run } | NodeKind::Toggle { label, run } => {
                let toggle = matches!(node.kind, NodeKind::Toggle { .. });
                let key = (item.plugin.manifest.id.clone(), item.index, index);
                let selected = toggle && self.switches.contains(&key);
                let plugin = Arc::clone(&item.plugin);
                let run = run.clone();
                let session = self.session.clone();
                let slot = self.id;
                let trial = item.trial;
                FocusStop::new(
                    base.id(index)
                        .role(if toggle { Role::CheckBox } else { Role::Button })
                        .aria_label(label.clone())
                        .when(toggle, |button| button.aria_selected(selected))
                        .rounded(radius)
                        .px(gap)
                        .truncate()
                        .child(label.clone())
                        .when(selected, |button| button.bg(theme.palette.tab_hover))
                        .when(trial, |button| button.aria_disabled(true))
                        .when(!trial, |button| {
                            button.on_click(cx.listener(move |view, _, _, cx| {
                                if toggle {
                                    if !view.switches.remove(&key) {
                                        view.switches.insert(key.clone());
                                    }
                                    cx.notify();
                                }
                                run_actions(&session, slot, &plugin, &run, cx);
                            }))
                        }),
                    radius,
                )
                .into_any_element()
            }
            NodeKind::Spacer => base.flex_1().into_any_element(),
            NodeKind::Divider => base
                .h(theme.spacing.separator_thickness)
                .w_full()
                .bg(theme.palette.overlay_border)
                .into_any_element(),
            NodeKind::Tooltip { label, child } => {
                let label = SharedString::from(label.clone());
                base.id(index)
                    .child(self.node(child, item, next, theme, cx))
                    .tooltip(move |_, cx| cx.new(|_| SlotTooltip(label.clone())).into())
                    .into_any_element()
            }
            NodeKind::Original => base.into_any_element(),
        }
    }
}

impl Render for SlotView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let toolbar = matches!(self.id, SlotId::ToolbarLeading | SlotId::ToolbarTrailing);
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(theme.spacing.tab_gap)
            .when(!toolbar, Styled::flex_col)
            .children(self.items.iter().filter_map(|item| {
                let contribution = item.contribution()?;
                Some(
                    div()
                        .id(ElementId::named_usize(
                            SharedString::from(item.plugin.manifest.id.clone()),
                            item.index,
                        ))
                        .max_w_full()
                        .max_h(theme.spacing.field_height)
                        .child(self.node(&contribution.view, item, &mut 0, theme, cx)),
                )
            }))
    }
}

fn run_actions(
    session: &WeakEntity<ShellSession>,
    slot: SlotId,
    plugin: &Arc<Plugin>,
    actions: &[Action],
    cx: &mut App,
) {
    let session = session.clone();
    let plugin = Arc::clone(plugin);
    let actions = actions.to_vec();
    cx.defer(move |cx| {
        drop(session.update(cx, |session, cx| {
            session.plugin_button(slot, &plugin, &actions, cx);
        }));
    });
}

struct SlotTooltip(SharedString);
impl Render for SlotTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .bg(theme.palette.overlay)
            .text_color(theme.palette.text)
            .rounded(theme.resolve_radius(theme.radii.button))
            .p(theme.spacing.field_padding)
            .child(self.0.clone())
    }
}

fn icon_role(icon: Icon) -> IconRole {
    match icon {
        Icon::Tabs => IconRole::Tab,
        Icon::Add => IconRole::Add,
        Icon::Library => IconRole::Archive,
        Icon::Reload => IconRole::Reload,
        Icon::Back => IconRole::Back,
        Icon::Forward => IconRole::Forward,
    }
}

fn color(token: ColorToken, theme: &Theme) -> Rgba {
    match token {
        ColorToken::Text => theme.palette.text,
        ColorToken::Muted => theme.chrome_ink.muted,
        ColorToken::Accent => theme.accent,
        ColorToken::Surface => theme.palette.overlay,
    }
}

fn gap(token: SizeToken, theme: &Theme) -> Pixels {
    match token {
        SizeToken::Small => theme.spacing.tab_gap,
        SizeToken::Medium => theme.spacing.field_padding,
        SizeToken::Large => theme.spacing.tab_padding,
    }
}

fn radius(token: SizeToken, theme: &Theme) -> Pixels {
    match token {
        SizeToken::Small => theme.radii.control_resource,
        SizeToken::Medium => theme.radii.button,
        SizeToken::Large => theme.radii.card,
    }
}
