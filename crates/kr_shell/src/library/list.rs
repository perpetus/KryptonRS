//! A section shown as a search field over a virtual list of rows.

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Entity, FontWeight, ListAlignment,
    ListSizingBehavior, ListState, Render, Role, SharedString, Subscription, WeakEntity, Window,
    div, list, px,
};
use kr_core::{
    model::{library::LibrarySection, ui_text::library::LibraryText},
    presentation::library::{
        dates::{CivilDate, LibraryCalendar, LibraryDayLabel},
        sections::{
            LibraryHeading, LibraryRow, LibraryRowIndex, LibraryRowKey, LibraryRows,
            resolve_library_headings,
        },
    },
    state::library::LibraryState,
};
use kr_ui::{
    ActiveTheme as _,
    color::with_opacity,
    tokens::{
        library::{LIBRARY, LIBRARY_HISTORY},
        library_panel::{LIBRARY_LIST, PANEL_EASE},
    },
};

use super::{
    colors::LibraryColors,
    search::{SearchEvent, SearchHeader},
};
use crate::{ShellSession, library_calendar, session::library::now_unix_seconds};

/// The scroll position and query a list was last built from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ListStamp {
    revision: u64,
    generation: u64,
    day: i64,
}

pub(super) struct ListSection {
    pub(super) session: WeakEntity<ShellSession>,
    pub(super) section: LibrarySection,
    header: Entity<SearchHeader>,
    list: ListState,
    rows: LibraryRows,
    index: Vec<LibraryRowIndex>,
    keys: Vec<LibraryRowKey>,
    next_keys: Vec<LibraryRowKey>,
    stamp: Option<ListStamp>,
    pub(super) hovered: Option<LibraryRowKey>,
    /// Whether rows are hidden above the top, which draws a line there.
    scrolled: bool,
    _subscriptions: [Subscription; 2],
}

/// `Jan` to `Dec`, resolved for the current locale.
pub(super) fn month_name(date: CivilDate) -> SharedString {
    kr_i18n::text(date.month_text().fluent_id())
}

fn heading_text(
    heading: LibraryHeading<'_>,
    calendar: Option<&(dyn LibraryCalendar + Send + Sync)>,
) -> SharedString {
    match heading {
        LibraryHeading::Browser(name) => SharedString::from(name.to_owned()),
        LibraryHeading::Day(LibraryDayLabel::Relative(LibraryText::LibraryDaysAgo { count })) => {
            kr_i18n::t!("library-days-ago", count = count)
        }
        LibraryHeading::Day(LibraryDayLabel::Relative(label)) => kr_i18n::text(label.fluent_id()),
        LibraryHeading::Day(LibraryDayLabel::Date(date)) => calendar
            .and_then(|calendar| calendar.date_text(date))
            .map_or_else(|| older_date(date), SharedString::from),
    }
}

/// The translated pattern, for a system without a date format of its own.
fn older_date(date: CivilDate) -> SharedString {
    kr_i18n::t!(
        "library-older-date",
        month = month_name(date).to_string(),
        day = date.day().to_string(),
        year = date.year().to_string()
    )
}

impl ListSection {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        section: LibrarySection,
        cx: &mut Context<Self>,
    ) -> Self {
        let header = cx.new(|cx| SearchHeader::new(session.clone(), section, cx));
        let events = cx.subscribe(&header, |this, _, event, cx| match event {
            SearchEvent::FiltersToggled => cx.notify(),
            SearchEvent::Dismiss => {
                this.update_session(cx, ShellSession::dismiss_library);
            }
        });
        let signal = session
            .upgrade()
            .map(|session| session.read(cx).library_signal());
        let library = signal.map_or_else(
            || Subscription::new(|| {}),
            |signal| cx.observe(&signal, |_, _, cx| cx.notify()),
        );
        let list = ListState::new(0, ListAlignment::Top, LIBRARY_HISTORY.page_threshold);
        let scrolled = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            let scrolled = scrolled.clone();
            cx.defer(move |cx| {
                let _closed = scrolled.update(cx, |this, cx| {
                    let top = this.list.logical_scroll_top();
                    let below = top.item_ix > 0 || top.offset_in_item > px(0.0);
                    if this.scrolled != below {
                        this.scrolled = below;
                        cx.notify();
                    }
                });
            });
        });
        Self {
            session,
            section,
            header,
            list,
            rows: LibraryRows::default(),
            index: Vec::new(),
            keys: Vec::new(),
            next_keys: Vec::new(),
            stamp: None,
            hovered: None,
            scrolled: false,
            _subscriptions: [events, library],
        }
    }

    pub(super) fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, update);
        });
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.header
            .update(cx, |header, cx| header.focus(window, cx));
    }

    /// Closes what is open in this section. Returns whether anything was.
    pub(super) fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        self.header.update(cx, SearchHeader::escape)
    }

    /// Rebuilds the rows when the catalog, a filter or the date changed.
    fn sync(&mut self, library: &LibraryState, cx: &Context<Self>) {
        let Some(calendar) = library_calendar(cx) else {
            return;
        };
        let now = now_unix_seconds();
        let stamp = ListStamp {
            revision: library.revision,
            generation: library.history.generation,
            day: calendar
                .local_date(now)
                .map_or(0, CivilDate::days_since_epoch),
        };
        let previous = self.stamp.replace(stamp);
        if previous == Some(stamp) {
            return;
        }
        self.rows.rebuild(library, calendar, now);
        let labels: Vec<SharedString> = self
            .rows
            .headings(library)
            .flatten()
            .map(|heading| heading_text(heading, Some(calendar)))
            .collect();
        let mut label = labels.iter();
        resolve_library_headings(
            self.rows.headings(library),
            |_| label.next().map_or("", |text| text.as_ref()),
            &mut self.index,
        );
        self.next_keys.clear();
        self.next_keys.extend(
            self.index
                .iter()
                .filter_map(|&row| self.rows.row_at(library, row))
                .map(LibraryRow::key),
        );
        let restart = self.section == LibrarySection::History
            && previous.is_some_and(|previous| previous.generation != stamp.generation);
        if restart {
            self.list.reset(self.next_keys.len());
            self.scrolled = false;
        } else {
            self.splice_keys();
        }
        std::mem::swap(&mut self.keys, &mut self.next_keys);
    }

    /// Replaces only the rows between the unchanged ends, so the list keeps
    /// its scroll position when a page arrives or a row goes away.
    fn splice_keys(&self) {
        let start = self
            .keys
            .iter()
            .zip(&self.next_keys)
            .take_while(|(old, new)| old == new)
            .count();
        let room = self.keys.len().min(self.next_keys.len()) - start;
        let end = self
            .keys
            .iter()
            .rev()
            .zip(self.next_keys.iter().rev())
            .take(room)
            .take_while(|(old, new)| old == new)
            .count();
        let old = start..self.keys.len() - end;
        let added = self.next_keys.len() - end - start;
        if !old.is_empty() || added != 0 {
            self.list.splice(old, added);
        }
    }

    fn render_item(
        &mut self,
        position: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A page ahead of the last rows loads before the list runs out.
        if self.section == LibrarySection::History && position + 1 == self.index.len() {
            self.update_session(cx, ShellSession::load_more_library);
        }
        let Some(session) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let session = session.read(cx);
        let library = session.store().library();
        let Some(row) = self
            .index
            .get(position)
            .and_then(|&row| self.rows.row_at(library, row))
        else {
            return div().into_any_element();
        };
        let colors = LibraryColors::resolve(session, cx);
        let count = self.index.len();
        match row {
            LibraryRow::Heading { title, ordinal } => {
                let title = heading_text(title, library_calendar(cx));
                div()
                    .id(("library-heading", ordinal))
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .pt(LIBRARY_LIST.heading_top)
                    .pb(LIBRARY_LIST.heading_bottom)
                    .px(LIBRARY_LIST.heading_inline)
                    .text_size(cx.theme().scale_font(LIBRARY.group_size))
                    .font_weight(FontWeight::BOLD)
                    .opacity(LIBRARY_LIST.row_subtitle_opacity)
                    .truncate()
                    .child(title)
                    .into_any_element()
            }
            LibraryRow::Item(item) => match self.section {
                LibrarySection::Boosts => {
                    self.render_boost(item, position, count, session, colors, cx)
                }
                LibrarySection::Routing => {
                    self.render_route(item, position, count, session, colors, cx)
                }
                LibrarySection::History
                | LibrarySection::Media
                | LibrarySection::Downloads
                | LibrarySection::Spaces => {
                    self.render_history(item, position, count, session, colors, cx)
                }
            },
            LibraryRow::Download(download) => {
                self.render_download(download, position, count, session, colors, cx)
            }
        }
    }
}

impl Render for ListSection {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let colors = LibraryColors::resolve(session.read(cx), cx);
        // A closing panel keeps its last rows while it slides out.
        let library = session.read(cx).store().library();
        if library.open && library.section == self.section {
            self.sync(library, cx);
        }
        let (open, toggled, travel) = {
            let header = self.header.read(cx);
            (
                header.filters_open(),
                header.toggled(),
                header.filter_travel(),
            )
        };
        let line = if self.scrolled {
            with_opacity(colors.text, LIBRARY_LIST.scrolled_line_alpha)
        } else {
            with_opacity(colors.text, 0.0)
        };
        let body = if let Some(empty) = self.rows.empty {
            let text = kr_i18n::text(empty.fluent_id());
            div()
                .id("library-empty")
                .role(Role::Status)
                .aria_label(text.clone())
                .py(LIBRARY_LIST.empty_padding)
                .text_center()
                .text_size(cx.theme().scale_font(LIBRARY.empty_size))
                .opacity(LIBRARY.empty_opacity)
                .child(text)
                .into_any_element()
        } else {
            list(self.list.clone(), cx.processor(Self::render_item))
                .with_sizing_behavior(ListSizingBehavior::Auto)
                .size_full()
                .into_any_element()
        };
        let results = div()
            .id("library-results")
            .role(Role::List)
            .aria_label(kr_i18n::text(
                kr_core::presentation::library::sections::library_section_text(self.section)
                    .fluent_id(),
            ))
            .relative()
            .flex_1()
            .min_h_0()
            .px(LIBRARY_LIST.list_padding)
            .border_t_1()
            .border_color(line)
            .child(body);
        let form = self.section == LibrarySection::Routing;
        let results = if toggled && cx.theme().animations_enabled(cx) {
            results
                .with_animation(
                    ("library-results-shift", usize::from(open)),
                    Animation::new(cx.theme().duration(LIBRARY_LIST.filter_ms))
                        .with_easing(PANEL_EASE.easing()),
                    move |el, progress| {
                        let amount = if open { progress } else { 1.0 - progress };
                        if form {
                            // The form covers the routes instead of moving them.
                            el.opacity(1.0 - amount)
                                .when(amount >= 1.0, Styled::invisible)
                        } else {
                            el.top(travel * amount)
                        }
                    },
                )
                .into_any_element()
        } else {
            results
                .when(open && form, Styled::invisible)
                .top(if open && !form { travel } else { px(0.0) })
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_size(cx.theme().scale_font(LIBRARY.title_size))
            .child(self.header.clone())
            .child(results)
            .into_any_element()
    }
}
