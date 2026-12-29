//! The form that adds or edits a route.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, ElementId, Entity, FocusHandle, Focusable as _,
    FontWeight, Pixels, Render, Role, SharedString, Toggled, WeakEntity, Window, canvas, div,
    point, px,
};
use kr_core::{
    core::{geometry::Rect, ids::SpaceId},
    model::routing::{RoutingDraft, RoutingEditorState, RoutingMatch},
    state::store::Store,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, HoverFill, Icon, IconView, MenuRow, TextInput, TextInputPolicy,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST},
        menus::MenuDensity,
    },
};

use super::colors::LibraryColors;
use crate::{
    ShellSession,
    workspace::popup::{
        AnchoredCardPopup, FlyoutContentBuilder, FlyoutDismissCallback, FlyoutGeometry,
        FlyoutWindowController, glyph_font_family,
    },
};

/// An address the field shows before anything is typed. It is not a message:
/// addresses read the same in every language.
const EXAMPLE: &str = "example.com";
const EXAMPLE_REGEX: &str = r"example\.com";
/// Tallest the Space list grows before it scrolls.
const PICKER_MAX_HEIGHT: f32 = 360.0;

pub(super) struct RouteForm {
    session: WeakEntity<ShellSession>,
    input: Entity<TextInput>,
    draft: RoutingDraft,
    error: bool,
    /// Whether the route already matched a whole site, which only routes made
    /// elsewhere do.
    offers_domain: bool,
    picker: FlyoutWindowController,
    picker_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl RouteForm {
    pub(super) fn new(session: &Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("library-route-address", t!("library-route-when"), cx);
            input.set_policy(TextInputPolicy::search_or_command(), cx);
            input
        });
        let form = cx.weak_entity();
        input.update(cx, |input, _| {
            let changed = form.clone();
            input.on_change(move |value, _, cx| {
                let value = value.to_owned();
                let changed = changed.clone();
                cx.defer(move |cx| {
                    let _closed = changed.update(cx, |form, cx| {
                        form.draft.pattern = value;
                        form.error = false;
                        cx.notify();
                    });
                });
            });
            let submitted = form.clone();
            input.on_submit(move |_, _, cx| {
                let submitted = submitted.clone();
                cx.defer(move |cx| {
                    let _closed = submitted.update(cx, |form, cx| form.save(cx));
                });
            });
            input.on_cancel(move |_, _, cx| {
                let form = form.clone();
                cx.defer(move |cx| {
                    let _closed = form.update(cx, |form, cx| form.cancel(cx));
                });
            });
        });
        let host = Rc::clone(session.read(cx).host());
        Self {
            session: session.downgrade(),
            input,
            draft: RoutingDraft::default(),
            error: false,
            offers_domain: false,
            picker: FlyoutWindowController::new(session.downgrade(), host),
            picker_bounds: Rc::default(),
        }
    }

    pub(super) const fn editing(&self) -> bool {
        self.draft.id != 0
    }

    pub(super) fn input_focus(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }

    /// Takes a route from the store. The same route again only brings the
    /// browser's verdict, so what was typed since stays.
    pub(super) fn load(&mut self, editor: &RoutingEditorState, cx: &mut Context<Self>) {
        self.error = editor.error;
        if self.draft.serial != editor.draft.serial {
            self.draft = editor.draft.clone();
            self.offers_domain = self.draft.match_kind == RoutingMatch::Domain;
            let pattern = self.draft.pattern.clone();
            self.input
                .update(cx, |input, cx| input.set_value(pattern, cx));
        }
        cx.notify();
    }

    fn savable(&self) -> bool {
        !self.draft.pattern.trim().is_empty()
    }

    fn save(&self, cx: &mut Context<Self>) {
        if !self.savable() {
            return;
        }
        self.picker.hide(cx);
        let mut draft = self.draft.clone();
        self.draft.pattern.trim().clone_into(&mut draft.pattern);
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| session.save_route(draft, cx));
        });
    }

    fn cancel(&self, cx: &mut Context<Self>) {
        self.picker.hide(cx);
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                session.update_library(cx, Store::cancel_route);
            });
        });
    }

    fn pick(&mut self, space: Option<SpaceId>, cx: &mut Context<Self>) {
        self.draft.workspace = space;
        self.picker.hide(cx);
        cx.notify();
    }

    fn open_picker(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        if self.picker.is_open() {
            return;
        }
        let bounds = self.picker_bounds.get();
        let rows = session.read(cx).store().workspaces().spaces().len() + 1;
        let theme = cx.theme();
        let height = (rows as f32
            * f32::from(theme.menu_metrics_at(MenuDensity::Compact).row_min_height)
            + f32::from(theme.sizes.menu.padding + theme.sizes.menu.border_width) * 2.0)
            .min(PICKER_MAX_HEIGHT);
        let radius = f32::from(theme.resolve_radius(theme.sizes.menu.radius));
        let geometry = FlyoutGeometry::compute(
            f32::from(bounds.size.width),
            height,
            radius,
            f32::from(theme.sizes.menu.border_width),
            window,
            cx,
        );
        let form = cx.weak_entity();
        let content: FlyoutContentBuilder =
            Rc::new(move |_, cx: &mut Context<AnchoredCardPopup>| Self::picker_rows(&form, cx));
        let dismissed = cx.weak_entity();
        let on_dismiss: FlyoutDismissCallback = Rc::new(move |cx| {
            let _closed = dismissed.update(cx, |form, cx| {
                form.picker.hide(cx);
                cx.notify();
            });
        });
        let anchor = Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        };
        self.picker.open(
            window.window_handle(),
            anchor,
            false,
            geometry,
            content,
            on_dismiss,
            None,
            cx,
        );
        cx.notify();
    }

    fn picker_rows(form: &WeakEntity<Self>, cx: &Context<AnchoredCardPopup>) -> AnyElement {
        let Some((spaces, picked)) = form.upgrade().and_then(|form| {
            let form = form.read(cx);
            let session = form.session.upgrade()?;
            let spaces: Vec<(Option<SpaceId>, SharedString)> =
                std::iter::once((None, t!("library-route-most-recent")))
                    .chain(
                        session
                            .read(cx)
                            .store()
                            .workspaces()
                            .spaces()
                            .iter()
                            .map(|space| (space.id, SharedString::from(space.name.clone()))),
                    )
                    .collect();
            Some((spaces, form.draft.workspace))
        }) else {
            return div().into_any_element();
        };
        div()
            .id("library-route-spaces")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(cx.theme().sizes.menu.padding)
            .children(spaces.into_iter().map(|(space, name)| {
                let form = form.clone();
                MenuRow::new(
                    ElementId::from(("library-route-space", space.map_or(0, SpaceId::get))),
                    name,
                )
                .toggle(space == picked)
                .on_click(move |_, _, cx| {
                    let form = form.clone();
                    cx.defer(move |cx| {
                        let _closed = form.update(cx, |form, cx| form.pick(space, cx));
                    });
                })
            }))
            .into_any_element()
    }

    fn heading(text: SharedString, cx: &Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        div()
            .mt(LIBRARY_LIST.filter_group_top)
            .mb(LIBRARY_LIST.filter_group_bottom)
            .text_size(theme.scale_font(LIBRARY.title_size) * LIBRARY_LIST.filter_heading_scale)
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(LIBRARY_LIST.filter_heading_opacity)
            .child(text)
    }

    fn render_matches(&self, colors: LibraryColors, cx: &Context<Self>) -> gpui::Div {
        let radius = cx
            .theme()
            .corner(|corners| corners.field, LIBRARY_LIST.control_radius);
        let kinds = [
            (RoutingMatch::Domain, t!("library-route-domain")),
            (RoutingMatch::Contains, t!("library-route-contains")),
            (RoutingMatch::Exact, t!("library-route-exact")),
            (RoutingMatch::Regex, t!("library-route-regex")),
        ];
        div().flex().gap(LIBRARY_DETAIL.form_gap).children(
            kinds
                .into_iter()
                .filter(|(kind, _)| self.offers_domain || *kind != RoutingMatch::Domain)
                .map(|(kind, label)| {
                    let active = self.draft.match_kind == kind;
                    let hover = colors.pill_hover;
                    div()
                        .id(("library-route-match", kind as usize))
                        .role(Role::RadioButton)
                        .aria_label(label.clone())
                        .aria_toggled(if active {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .flex_1()
                        .flex()
                        .justify_center()
                        .px(LIBRARY_DETAIL.form_chip_inline)
                        .py(LIBRARY_LIST.chip_padding_block)
                        .relative()
                        .rounded(radius)
                        .child(
                            HoverFill::button(hover, radius)
                                .base(if active {
                                    with_opacity(colors.text, LIBRARY_LIST.chip_active_alpha)
                                } else {
                                    colors.pill
                                })
                                .enabled(!active),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.draft.match_kind = kind;
                            this.error = false;
                            cx.notify();
                        }))
                        .child(div().truncate().child(label))
                }),
        )
    }

    fn render_picker(&self, colors: LibraryColors, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let space = self.session.upgrade().and_then(|session| {
            let session = session.read(cx);
            let space = session.store().workspaces().find(self.draft.workspace?)?;
            Some((space.name.clone(), space.glyph.clone()))
        });
        let (name, glyph) = space.map_or_else(
            || (t!("library-route-most-recent"), String::new()),
            |(name, glyph)| (name.into(), glyph),
        );
        let bounds = Rc::clone(&self.picker_bounds);
        let radius = theme.corner(|corners| corners.field, LIBRARY_LIST.control_radius);
        let hover = colors.pill_hover;
        div()
            .id("library-route-picker")
            .role(Role::ComboBox)
            .aria_label(t!("library-route-open-in"))
            .aria_expanded(self.picker.is_open())
            .relative()
            .flex()
            .w_full()
            .h(LIBRARY_LIST.control_height)
            .items_center()
            .gap(LIBRARY_LIST.control_gap)
            .px(LIBRARY_LIST.control_padding)
            .rounded(radius)
            .child(
                HoverFill::button(hover, radius).base(if self.picker.is_open() {
                    hover
                } else {
                    colors.pill
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| this.open_picker(window, cx)))
            .child(
                canvas(
                    move |area, window, _| bounds.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when(!glyph.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .w(LIBRARY.row_icon_size)
                        .text_center()
                        .font_family(glyph_font_family(&glyph, theme))
                        .child(glyph),
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                IconView::new(Icon::Standalone("library-arrow-down"))
                    .size(LIBRARY_DETAIL.form_chevron)
                    .color(with_opacity(
                        colors.text,
                        LIBRARY_DETAIL.form_chevron_opacity,
                    )),
            )
            .into_any_element()
    }

    fn render_buttons(&self, colors: LibraryColors, cx: &Context<Self>) -> gpui::Div {
        let radius = cx
            .theme()
            .corner(|corners| corners.field, LIBRARY_LIST.control_radius);
        let hover = colors.pill_hover;
        let button = |id: &'static str, label: SharedString, fill: HoverFill| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .px(LIBRARY_LIST.chip_padding_inline)
                .py(LIBRARY_LIST.done_padding_block)
                .relative()
                .rounded(radius)
                .font_weight(FontWeight::SEMIBOLD)
                .child(fill)
                .child(label)
        };
        let save = if self.editing() {
            t!("library-route-save")
        } else {
            t!("library-route-add")
        };
        let savable = self.savable();
        div()
            .flex()
            .justify_end()
            .gap(LIBRARY_DETAIL.form_gap)
            .pt(LIBRARY_DETAIL.form_buttons_top)
            .child(
                button(
                    "library-route-cancel",
                    t!("library-route-cancel"),
                    HoverFill::button(hover, radius).base(colors.pill),
                )
                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child(
                button(
                    "library-route-save",
                    save,
                    HoverFill::button(hover, radius)
                        .base(with_opacity(colors.text, LIBRARY_LIST.chip_active_alpha))
                        .enabled(savable),
                )
                .when(savable, |el| {
                    el.on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                })
                .when(!savable, |el| el.opacity(LIBRARY_LIST.disabled_opacity)),
            )
    }
}

impl Render for RouteForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div();
        };
        let colors = LibraryColors::resolve(session.read(cx), cx);
        let example = if self.draft.match_kind == RoutingMatch::Regex {
            EXAMPLE_REGEX
        } else {
            EXAMPLE
        };
        self.input.update(cx, |input, cx| {
            input.set_label(t!("library-route-when"), cx);
            input.set_placeholder(example, cx);
            input.set_ink(
                Some(colors.text),
                Some(with_opacity(colors.text, LIBRARY_LIST.placeholder_opacity)),
                cx,
            );
        });
        let theme = cx.theme();
        div()
            .child(Self::heading(t!("library-route-when"), cx))
            .child(self.render_matches(colors, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(LIBRARY_LIST.control_height)
                    .mt(LIBRARY_DETAIL.form_gap)
                    .px(LIBRARY_LIST.control_padding)
                    .rounded(theme.corner(|corners| corners.field, LIBRARY_LIST.control_radius))
                    .bg(colors.pill)
                    .when(self.error, |el| {
                        el.shadow(vec![BoxShadow {
                            color: LIBRARY_DETAIL.invalid_ring.into(),
                            offset: point(px(0.0), px(0.0)),
                            blur_radius: px(0.0),
                            spread_radius: px(1.0),
                            inset: true,
                        }])
                    })
                    .child(div().flex_1().min_w_0().child(self.input.clone())),
            )
            .when(self.error, |el| {
                el.child(
                    div()
                        .id("library-route-error")
                        .role(Role::Alert)
                        .aria_label(t!("library-route-rejected"))
                        .mt(LIBRARY_DETAIL.form_gap)
                        .text_size(theme.scale_font(LIBRARY_LIST.row_subtitle_size))
                        .child(t!("library-route-rejected")),
                )
            })
            .child(Self::heading(t!("library-route-open-in"), cx))
            .child(self.render_picker(colors, cx))
            .child(self.render_buttons(colors, cx))
    }
}
