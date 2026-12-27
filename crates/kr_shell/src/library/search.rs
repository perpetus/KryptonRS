//! The search field and filter panel above a section's list.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    FontWeight, Pixels, Render, Role, SharedString, Subscription, Task, Toggled, WeakEntity,
    Window, canvas, div, px,
};
use kr_core::{
    model::{
        downloads::Download,
        library::{LibraryCommand, LibrarySection},
        ui_text::library::LibraryText,
    },
    state::store::Store,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconButton, IconView, TextInput, TextInputPolicy,
    color::with_opacity,
    tokens::{
        library::{LIBRARY, LIBRARY_HISTORY},
        library_panel::{LIBRARY_LIST, PANEL_EASE},
    },
};

use super::{
    colors::LibraryColors,
    filters::{FilterGroup, filter_groups},
    route_form::RouteForm,
};
use crate::{ChromeSurface, ShellSession, TextInputSurface};

/// Told to the section that owns the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchEvent {
    /// The filter panel opened or closed; the list below moves with it.
    FiltersToggled,
    /// Escape was pressed with nothing left to close here.
    Dismiss,
}

pub(super) struct SearchHeader {
    session: WeakEntity<ShellSession>,
    section: LibrarySection,
    input: Entity<TextInput>,
    filters_open: bool,
    /// Whether the panel has been opened, so nothing animates on first show.
    toggled: bool,
    /// Holds the keyboard while the search field is covered.
    focus: FocusHandle,
    refocus: bool,
    filter_height: Rc<Cell<Pixels>>,
    debounce: Option<Task<()>>,
    /// Routing's form, which takes the filter panel's place.
    form: Option<Entity<RouteForm>>,
    _library: Option<Subscription>,
}

impl EventEmitter<SearchEvent> for SearchHeader {}

/// The placeholder of a section's search field.
const fn placeholder(section: LibrarySection) -> LibraryText {
    match section {
        LibrarySection::Media => LibraryText::LibrarySearchMedia,
        LibrarySection::Downloads => LibraryText::LibrarySearchDownloads,
        LibrarySection::Boosts => LibraryText::LibrarySearchBoosts,
        LibrarySection::Routing => LibraryText::LibrarySearchRoutes,
        LibrarySection::Spaces | LibrarySection::History => LibraryText::LibrarySearchHistory,
    }
}

impl SearchHeader {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        section: LibrarySection,
        cx: &mut Context<Self>,
    ) -> Self {
        let label = kr_i18n::text(placeholder(section).fluent_id());
        let input = cx.new(|cx| {
            let mut input = TextInput::new(("library-search", section.index()), label, cx);
            input.set_policy(TextInputPolicy::search_or_command(), cx);
            input
        });
        let header = cx.weak_entity();
        input.update(cx, |input, _| {
            let changed = header.clone();
            input.on_change(move |value, _, cx| {
                let value = value.trim().to_owned();
                let changed = changed.clone();
                cx.defer(move |cx| {
                    let _closed = changed.update(cx, |header, cx| header.schedule(value, cx));
                });
            });
            let submitted = header.clone();
            input.on_submit(move |value, _, cx| {
                let value = value.trim().to_owned();
                let submitted = submitted.clone();
                cx.defer(move |cx| {
                    let _closed = submitted.update(cx, |header, cx| {
                        header.debounce = None;
                        header.search(value, cx);
                    });
                });
            });
            input.on_cancel(move |_, _, cx| {
                let header = header.clone();
                cx.defer(move |cx| {
                    let _closed = header.update(cx, |header, cx| {
                        if !header.escape(cx) {
                            cx.emit(SearchEvent::Dismiss);
                        }
                    });
                });
            });
        });
        // The browser opens and the store closes the route form, so the panel
        // follows the store.
        let library = session
            .upgrade()
            .filter(|_| section == LibrarySection::Routing)
            .map(|session| session.read(cx).library_signal())
            .map(|signal| cx.observe(&signal, |this, _, cx| this.sync_form(cx)));
        let mut header = Self {
            session,
            section,
            input,
            filters_open: false,
            toggled: false,
            focus: cx.focus_handle(),
            refocus: false,
            filter_height: Rc::default(),
            debounce: None,
            form: None,
            _library: library,
        };
        header.sync_form(cx);
        header
    }

    pub(super) const fn filters_open(&self) -> bool {
        self.filters_open
    }

    pub(super) const fn toggled(&self) -> bool {
        self.toggled
    }

    /// How far the open filter panel pushes the list down.
    pub(super) fn filter_travel(&self) -> Pixels {
        self.filter_height.get() + LIBRARY_LIST.control_gap
    }

    /// Puts the keyboard in the search field.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.input.focus_handle(cx);
        window.focus(&handle, cx);
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                session
                    .publish_text_input(Some(TextInputSurface::Chrome(ChromeSurface::Library)), cx);
            });
        });
    }

    fn sync_form(&mut self, cx: &mut Context<Self>) {
        if self.section != LibrarySection::Routing {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let editor = session.read(cx).store().library().routing_editor.clone();
        if editor.open {
            let form = self
                .form
                .get_or_insert_with(|| cx.new(|cx| RouteForm::new(&session, cx)))
                .clone();
            form.update(cx, |form, cx| form.load(&editor, cx));
        }
        if editor.open != self.filters_open {
            self.set_filters_open(editor.open, cx);
        }
    }

    fn move_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.filters_open {
            self.focus(window, cx);
        } else if let Some(form) = &self.form {
            let handle = form.read(cx).input_focus(cx);
            window.focus(&handle, cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    /// Closes the filter panel. Returns whether it was open.
    pub(super) fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.filters_open;
        if open && self.section == LibrarySection::Routing {
            let session = self.session.clone();
            cx.defer(move |cx| {
                let _closed = session.update(cx, |session, cx| {
                    session.update_library(cx, Store::cancel_route);
                });
            });
        } else if open {
            self.set_filters_open(false, cx);
        }
        open
    }

    fn set_filters_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.filters_open = open;
        self.toggled = true;
        self.refocus = true;
        cx.emit(SearchEvent::FiltersToggled);
        cx.notify();
    }

    fn press_button(&mut self, cx: &mut Context<Self>) {
        if self.section != LibrarySection::Routing {
            self.set_filters_open(true, cx);
            return;
        }
        // The browser answers with a blank route for the form.
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                session.run_library_command(
                    LibrarySection::Routing,
                    None,
                    LibraryCommand::Create,
                    cx,
                );
            });
        });
    }

    fn schedule(&mut self, value: String, cx: &Context<Self>) {
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(LIBRARY_LIST.debounce_ms))
                .await;
            let _closed = this.update(cx, |header, cx| header.search(value, cx));
        }));
    }

    fn search(&self, mut value: String, cx: &mut Context<Self>) {
        if value.len() > LIBRARY_HISTORY.search_max_length {
            let end = value.floor_char_boundary(LIBRARY_HISTORY.search_max_length);
            value.truncate(end);
        }
        let section = self.section;
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                // A late timer must not search the section shown since.
                if session.store().library().section == section {
                    session.update_library(cx, |store| store.set_library_search(&value));
                }
            });
        });
    }

    fn render_search(
        &self,
        button: Option<(SharedString, Icon)>,
        clearable: bool,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let radius = theme.corner(|corners| corners.field, LIBRARY_LIST.control_radius);
        let hover = colors.pill_hover;
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .gap(LIBRARY_LIST.control_gap)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap(LIBRARY_LIST.control_gap)
                    .px(LIBRARY_LIST.control_padding)
                    .rounded(radius)
                    .bg(colors.pill)
                    .child(
                        IconView::new(Icon::Standalone("library-search"))
                            .size(LIBRARY_LIST.control_icon)
                            .color(with_opacity(colors.text, LIBRARY_LIST.search_icon_opacity)),
                    )
                    .child(div().flex_1().min_w_0().child(self.input.clone())),
            )
            .when(clearable, |el| {
                let label = kr_i18n::text(LibraryText::LibraryClearDownloads.fluent_id());
                el.child(
                    IconButton::new(
                        "library-clear-downloads",
                        Icon::Standalone("library-trash"),
                        label,
                    )
                    .size(LIBRARY_LIST.control_height)
                    .icon_size(LIBRARY_LIST.control_icon)
                    .color(colors.text)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let session = this.session.clone();
                        cx.defer(move |cx| {
                            let _closed = session.update(cx, |session, cx| {
                                session.run_library_command(
                                    LibrarySection::Downloads,
                                    None,
                                    LibraryCommand::ClearDownloads,
                                    cx,
                                );
                            });
                        });
                    })),
                )
            })
            .when_some(button, |el, (label, icon)| {
                el.child(
                    div()
                        .id("library-filter-button")
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .flex()
                        .flex_none()
                        .h_full()
                        .items_center()
                        .gap(LIBRARY_LIST.control_gap)
                        .px(LIBRARY_LIST.control_padding)
                        .rounded(radius)
                        .bg(colors.pill)
                        .hover(move |style| style.bg(hover))
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(|this, _, _, cx| this.press_button(cx)))
                        .child(
                            IconView::new(icon)
                                .size(LIBRARY_LIST.control_icon)
                                .color(with_opacity(colors.text, LIBRARY_LIST.button_icon_opacity)),
                        )
                        .child(label),
                )
            })
    }

    fn render_filter_header(&self, colors: LibraryColors, cx: &Context<Self>) -> gpui::Div {
        let hover = colors.pill_hover;
        let title = match self.section {
            LibrarySection::Routing => {
                if self
                    .form
                    .as_ref()
                    .is_some_and(|form| form.read(cx).editing())
                {
                    t!("library-route-edit-title")
                } else {
                    t!("library-route-new-title")
                }
            }
            LibrarySection::Downloads => t!("library-filter-downloads"),
            LibrarySection::Media => t!("library-filter-media"),
            LibrarySection::Boosts | LibrarySection::Spaces | LibrarySection::History => {
                t!("library-filter-history")
            }
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_between()
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .when(self.section != LibrarySection::Routing, |el| {
                el.child(
                    div()
                        .id("library-filter-done")
                        .role(Role::Button)
                        .aria_label(t!("library-filter-done"))
                        .px(LIBRARY_LIST.chip_padding_inline)
                        .py(LIBRARY_LIST.done_padding_block)
                        .rounded(
                            cx.theme()
                                .corner(|corners| corners.field, LIBRARY_LIST.control_radius),
                        )
                        .bg(colors.pill)
                        .hover(move |style| style.bg(hover))
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(|this, _, _, cx| this.set_filters_open(false, cx)))
                        .child(t!("library-filter-done")),
                )
            })
    }

    fn render_filters(
        &self,
        groups: Vec<FilterGroup>,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let radius = theme.corner(|corners| corners.field, LIBRARY_LIST.control_radius);
        let heading = theme.scale_font(LIBRARY.title_size) * LIBRARY_LIST.filter_heading_scale;
        let measured = Rc::clone(&self.filter_height);
        div()
            .absolute()
            .top_full()
            .left_0()
            .w_full()
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds.size.height),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(self.form.clone())
            .children(groups.into_iter().enumerate().map(|(index, group)| {
                let title = group.title.clone();
                div()
                    .id(("library-filter-group", index))
                    .role(Role::Group)
                    .aria_label(title.clone())
                    .child(
                        div()
                            .mt(LIBRARY_LIST.filter_group_top)
                            .mb(LIBRARY_LIST.filter_group_bottom)
                            .text_size(heading)
                            .font_weight(FontWeight::SEMIBOLD)
                            .opacity(LIBRARY_LIST.filter_heading_opacity)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(LIBRARY_LIST.control_gap)
                            .pb(LIBRARY_LIST.filter_options_bottom)
                            .children(group.options.into_iter().enumerate().map(
                                |(option_index, option)| {
                                    let change = option.change;
                                    let background = if option.active {
                                        with_opacity(colors.text, LIBRARY_LIST.chip_active_alpha)
                                    } else {
                                        colors.pill
                                    };
                                    let hover = colors.pill_hover;
                                    let label: SharedString = option.label;
                                    div()
                                        .id(("library-filter-option", index * 100 + option_index))
                                        .role(if group.exclusive {
                                            Role::RadioButton
                                        } else {
                                            Role::CheckBox
                                        })
                                        .aria_label(label.clone())
                                        .aria_toggled(if option.active {
                                            Toggled::True
                                        } else {
                                            Toggled::False
                                        })
                                        .px(LIBRARY_LIST.chip_padding_inline)
                                        .py(LIBRARY_LIST.chip_padding_block)
                                        .rounded(radius)
                                        .bg(background)
                                        .child(label)
                                        .when(option.enabled, |el| {
                                            el.when(!option.active, |el| {
                                                el.hover(move |style| style.bg(hover))
                                            })
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    let change = change.clone();
                                                    let session = this.session.clone();
                                                    cx.defer(move |cx| {
                                                        let _closed =
                                                            session.update(cx, |session, cx| {
                                                                session
                                                                    .set_library_filter(change, cx);
                                                            });
                                                    });
                                                }),
                                            )
                                        })
                                        .when(!option.enabled, |el| {
                                            el.opacity(LIBRARY_LIST.disabled_opacity)
                                        })
                                },
                            )),
                    )
            }))
    }
}

impl Render for SearchHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let (colors, groups, clearable) = {
            let session = session.read(cx);
            (
                LibraryColors::resolve(session, cx),
                filter_groups(self.section, session.store().library()),
                self.section == LibrarySection::Downloads
                    && session
                        .store()
                        .library()
                        .downloads()
                        .iter()
                        .any(Download::can_remove),
            )
        };
        let hint = kr_i18n::text(placeholder(self.section).fluent_id());
        self.input.update(cx, |input, cx| {
            input.set_placeholder(hint.clone(), cx);
            input.set_label(hint, cx);
            input.set_ink(
                Some(colors.text),
                Some(with_opacity(colors.text, LIBRARY_LIST.placeholder_opacity)),
                cx,
            );
        });

        let open = self.filters_open;
        // The covered search field must not keep taking keys.
        if std::mem::take(&mut self.refocus) {
            let header = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _closed = header.update(cx, |header, cx| header.move_focus(window, cx));
            });
        }
        let animate = self.toggled && cx.theme().animations_enabled(cx);
        let fade = cx.theme().duration(LIBRARY_LIST.header_fade_ms);
        let panel_fade = cx.theme().duration(LIBRARY_LIST.filter_ms);
        // Only the layer in use takes input. The other fades out inert.
        let layer = |id: &'static str, el: gpui::Div, shown: bool, duration: Duration| {
            if animate {
                el.with_animation(
                    (id, usize::from(shown)),
                    Animation::new(duration).with_easing(PANEL_EASE.easing()),
                    move |el, progress| {
                        let opacity = if shown { progress } else { 1.0 - progress };
                        el.opacity(opacity).when(opacity <= 0.0, Styled::invisible)
                    },
                )
                .into_any_element()
            } else {
                el.when(!shown, Styled::invisible).into_any_element()
            }
        };
        let button = match self.section {
            LibrarySection::Routing => Some((
                kr_i18n::text(LibraryText::LibraryNew.fluent_id()),
                Icon::Standalone("library-plus"),
            )),
            LibrarySection::Media
            | LibrarySection::Downloads
            | LibrarySection::Boosts
            | LibrarySection::Spaces
            | LibrarySection::History => (!groups.is_empty())
                .then(|| (t!("library-filter"), Icon::Standalone("library-filter"))),
        };
        let has_filters = button.is_some();
        let search = self.render_search(button, clearable, colors, cx);
        let filter_header = self.render_filter_header(colors, cx);
        let filters = self.render_filters(groups, colors, cx);
        // The layer in use goes last, so it is on top and takes the clicks.
        let search = layer("library-search-layer", search, !open, fade);
        let filter_header = layer("library-filter-layer", filter_header, open, fade);
        let (below, above) = if open {
            (search, filter_header)
        } else {
            (filter_header, search)
        };

        div()
            .track_focus(&self.focus)
            .relative()
            .flex_none()
            .pt(LIBRARY.header_padding_top)
            .px(LIBRARY.header_padding_inline)
            .pb(LIBRARY.header_padding_bottom)
            .child(
                div()
                    .relative()
                    .h(LIBRARY_LIST.control_height)
                    .when(has_filters, |el| el.child(below))
                    .child(above)
                    .when(has_filters, |el| {
                        el.child(layer("library-filters-layer", filters, open, panel_fade))
                    }),
            )
            .text_size(cx.theme().scale_font(LIBRARY.title_size))
            .min_h(px(0.0))
            .into_any_element()
    }
}
