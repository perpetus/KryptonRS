//! History and download rows.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight,
    MouseButton, ObjectFit, Pixels, Role, SharedString, Stateful, Window, canvas, div, img,
    radians, relative,
};
use kr_core::{
    core::ids::LibraryItemId,
    model::{
        downloads::{DownloadCommand, DownloadState},
        library::{LibraryCommand, LibraryItem, LibrarySection},
        menu::MenuKind,
        ui_text::library::LibraryText,
    },
    presentation::library::{
        downloads::{DownloadRow, DownloadStatus},
        sections::LibraryRowKey,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconButton, IconRole, IconView, ProgressRing,
    color::with_opacity,
    tokens::{
        library::{LIBRARY, LIBRARY_HISTORY},
        library_panel::LIBRARY_LIST,
    },
};

use super::{
    colors::LibraryColors,
    list::{ListSection, month_name},
};
use crate::{ShellSession, library_calendar};

/// Seconds in a day half, an hour and a minute.
const HALF_DAY: i64 = 12 * 60 * 60;
const HOUR: i64 = 60 * 60;
const MINUTE: i64 = 60;

/// `https://www.example.com/path/` as `example.com/path`.
pub(super) fn display_url(url: &str) -> &str {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .map_or(url, |rest| rest.strip_prefix("www.").unwrap_or(rest));
    rest.strip_suffix('/').unwrap_or(rest)
}

/// The day and time of a visit, or `None` without a usable time.
pub(crate) fn visit_time(time_ms: i64, cx: &App) -> Option<SharedString> {
    if time_ms <= 0 {
        return None;
    }
    let calendar = library_calendar(cx)?;
    let seconds = time_ms / 1000;
    if let Some(text) = calendar.moment_text(seconds) {
        return Some(text.into());
    }
    let date = calendar.local_date(seconds)?;
    let into_day = (seconds - calendar.local_midnight(date)?).clamp(0, 2 * HALF_DAY - 1);
    let hour = (into_day % HALF_DAY) / HOUR;
    Some(t!(
        "library-visit-time",
        month = month_name(date).to_string(),
        day = date.day().to_string(),
        year = date.year().to_string(),
        hour = (if hour == 0 { 12 } else { hour }).to_string(),
        minute = format!("{:02}", into_day % HOUR / MINUTE),
        half = if into_day < HALF_DAY { "am" } else { "pm" }
    ))
}

/// A row's place in its list and the state every row kind draws the same way.
pub(super) struct RowShell {
    pub(super) key: LibraryRowKey,
    pub(super) id: (&'static str, u64),
    pub(super) title: SharedString,
    pub(super) position: usize,
    pub(super) count: usize,
    pub(super) active: bool,
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl ListSection {
    /// Whether the row shows its hover look: under the pointer, or while its
    /// menu is open.
    pub(super) fn row_active(
        &self,
        key: LibraryRowKey,
        kind: MenuKind,
        target: u64,
        session: &ShellSession,
    ) -> bool {
        self.hovered == Some(key)
            || session
                .menu()
                .is_some_and(|open| open.request.kind == kind && open.request.target == target)
    }

    pub(super) fn row(
        shell: &RowShell,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let key = shell.key;
        let bounds = Rc::clone(&shell.bounds);
        div()
            .id(shell.id)
            .role(Role::ListItem)
            .aria_label(shell.title.clone())
            .aria_position_in_set(shell.position + 1)
            .aria_size_of_set(shell.count)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_h(LIBRARY.row_height)
            .gap(LIBRARY.row_gap)
            .px(LIBRARY.row_padding_inline)
            .py(LIBRARY_LIST.row_padding_block)
            .rounded(theme.corner(|corners| corners.card, LIBRARY.row_radius))
            .when(shell.active, |el| {
                el.bg(with_opacity(colors.text, LIBRARY_LIST.row_hover_alpha))
            })
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let next = hovered.then_some(key);
                if *hovered || this.hovered == Some(key) {
                    this.hovered = next;
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |area, window, _| bounds.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }

    pub(super) fn row_text(title: SharedString, subtitle: SharedString, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .gap(LIBRARY_LIST.row_text_gap)
            .child(
                div()
                    .truncate()
                    .text_size(theme.scale_font(LIBRARY.title_size))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_size(theme.scale_font(LIBRARY_LIST.row_subtitle_size))
                    .opacity(LIBRARY_LIST.row_subtitle_opacity)
                    .child(subtitle),
            )
    }

    pub(super) fn row_action(
        id: (&'static str, u64),
        icon: Icon,
        label: SharedString,
        colors: LibraryColors,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> IconButton {
        IconButton::new(id, icon, label)
            .size(LIBRARY_HISTORY.action_size)
            .icon_size(LIBRARY_HISTORY.action_icon_size)
            .color(colors.text)
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                on_click(event, window, cx);
            })
    }

    /// Asks the browser for a row's menu, beside `bounds`.
    pub(super) fn open_menu(
        &self,
        kind: MenuKind,
        target: u64,
        bounds: Bounds<Pixels>,
        full: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_session(cx, move |session, cx| {
            let anchor = session.library_bounds_to_frame(bounds);
            let _request = session.request_menu(kind, target, anchor, full, cx);
        });
    }

    pub(super) fn run(&self, item: LibraryItemId, command: LibraryCommand, cx: &mut Context<Self>) {
        let section = self.section;
        self.update_session(cx, move |session, cx| {
            session.run_library_command(section, Some(item), command, cx);
        });
    }

    pub(super) fn render_history(
        &self,
        item: &LibraryItem,
        position: usize,
        count: usize,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = item.id;
        let key = LibraryRowKey::Item(id);
        let active = self.row_active(key, MenuKind::LibraryItem, id.get(), session);
        let title: SharedString = if item.title.is_empty() {
            item.subtitle.clone().into()
        } else {
            item.title.clone().into()
        };
        // Under the pointer the address makes way for when it was visited.
        let subtitle = active
            .then(|| visit_time(item.time_ms, cx))
            .flatten()
            .unwrap_or_else(|| display_url(&item.subtitle).to_owned().into());
        let picture = item.image.and_then(|image| session.resolve_image(image));
        let icon = div()
            .flex_none()
            .size(LIBRARY.row_icon_size)
            .rounded(theme.corner(|corners| corners.small, LIBRARY_LIST.row_icon_radius))
            .overflow_hidden()
            .map(|el| match picture {
                Some(picture) => el.child(img(picture).size_full().object_fit(ObjectFit::Contain)),
                None => el.child(
                    IconView::new(Icon::Standalone("globe"))
                        .size(LIBRARY.row_icon_size)
                        .color(colors.text),
                ),
            });
        let shell = RowShell {
            key,
            id: ("library-item", id.get()),
            title: title.clone(),
            position,
            count,
            active,
            bounds: Rc::default(),
        };
        let bounds = Rc::clone(&shell.bounds);
        let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.run(id, LibraryCommand::Remove, cx);
        });
        let reopen = cx.listener(move |this, event: &ClickEvent, _, cx| {
            this.open(id, event.modifiers().secondary(cx), cx);
        });
        Self::row(&shell, colors, cx)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.open(id, event.modifiers().secondary(cx), cx);
            }))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |this, _, _, cx| this.open(id, true, cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    this.open_menu(MenuKind::LibraryItem, id.get(), bounds.get(), full, cx);
                }),
            )
            .child(icon)
            .child(Self::row_text(title, subtitle, cx))
            .when(active, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(LIBRARY_HISTORY.action_gap)
                        .child(Self::row_action(
                            ("library-forget", id.get()),
                            Icon::Standalone("library-trash"),
                            kr_i18n::text(LibraryText::LibraryForgetPage.fluent_id()),
                            colors,
                            remove,
                        ))
                        .child(Self::row_action(
                            ("library-reopen", id.get()),
                            Icon::Standalone("library-reopen"),
                            kr_i18n::text(LibraryText::LibraryReopenPage.fluent_id()),
                            colors,
                            reopen,
                        )),
                )
            })
            .into_any_element()
    }

    /// Opens a page. In the background, the Library stays and a toast says so.
    fn open(&self, id: LibraryItemId, background: bool, cx: &mut Context<Self>) {
        let section = self.section;
        self.update_session(cx, move |session, cx| {
            let background = background
                && section == LibrarySection::History
                && session.store().library().capabilities.history;
            let command = if background {
                LibraryCommand::OpenBackground
            } else {
                LibraryCommand::Open
            };
            session.run_library_command(section, Some(id), command, cx);
            if background
                && let Err(error) =
                    session.show_notification(t!("library-opened-in-background").to_string(), cx)
            {
                log::debug!("library: the background open has no toast: {error}");
            }
        });
    }

    fn send_download(
        &self,
        id: kr_core::core::ids::DownloadId,
        command: DownloadCommand,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let Some(session) = session.upgrade() else {
                return;
            };
            let model = session.read(cx);
            if model.store().can_send_download_command(id, command) {
                let browser = Rc::clone(model.browser());
                browser.download_command(id, command, cx);
            }
        });
    }

    pub(super) fn render_download(
        &self,
        row: DownloadRow<'_>,
        position: usize,
        count: usize,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = row.value.id;
        let raw = id.get();
        let key = LibraryRowKey::Download(id);
        let active = self.row_active(key, MenuKind::Download, raw, session);
        let title: SharedString = row.value.file_name.clone().into();
        let subtitle: SharedString = match row.status {
            // A finished row names its site under the pointer.
            _ if active && !row.pending && !row.value.source_host.is_empty() => {
                row.value.source_host.clone().into()
            }
            DownloadStatus::Host(status) => status.to_owned().into(),
            DownloadStatus::Localized(status) => kr_i18n::text(status.fluent_id()),
        };
        let shell = RowShell {
            key,
            id: ("library-download", raw),
            title: title.clone(),
            position,
            count,
            active,
            bounds: Rc::default(),
        };
        let bounds = Rc::clone(&shell.bounds);
        let more_bounds = Rc::clone(&shell.bounds);
        let can_open = row.can_open;
        let action = |command: DownloadCommand| {
            cx.listener(move |this, _: &ClickEvent, _, cx| this.send_download(id, command, cx))
        };
        let more = cx.listener(move |this, event: &ClickEvent, _, cx| {
            let full = event.modifiers().shift;
            this.open_menu(MenuKind::Download, raw, more_bounds.get(), full, cx);
        });
        Self::row(&shell, colors, cx)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if can_open {
                    this.send_download(id, DownloadCommand::Open, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    this.open_menu(MenuKind::Download, raw, bounds.get(), full, cx);
                }),
            )
            .child(Self::download_icon(&row, session, colors, cx))
            .child(Self::row_text(title, subtitle, cx))
            .when(active, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(LIBRARY_HISTORY.action_gap)
                        .when(row.can_cancel, |el| {
                            el.child(Self::row_action(
                                ("library-download-cancel", raw),
                                Icon::Standalone("close"),
                                t!("library-download-cancel"),
                                colors,
                                action(DownloadCommand::Cancel),
                            ))
                        })
                        .when(row.can_show, |el| {
                            el.child(Self::row_action(
                                ("library-download-show", raw),
                                Icon::Standalone("library-folder"),
                                t!("library-download-show"),
                                colors,
                                action(DownloadCommand::ShowInFolder),
                            ))
                        })
                        .child(Self::row_action(
                            ("library-download-more", raw),
                            Icon::Role(IconRole::More),
                            t!("library-more-options"),
                            colors,
                            more,
                        )),
                )
            })
            .into_any_element()
    }

    /// The file's icon, or a ring around an arrow while it is coming in.
    fn download_icon(
        row: &DownloadRow<'_>,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let size = LIBRARY_LIST.download_icon_size;
        let frame = div().relative().flex_none().size(size);
        if !row.pending {
            let picture = row
                .value
                .icon
                .and_then(|image| session.resolve_image(image));
            return frame
                .rounded(theme.corner(|corners| corners.small, LIBRARY_LIST.download_icon_radius))
                .overflow_hidden()
                .map(|el| match picture {
                    Some(picture) => {
                        el.child(img(picture).size_full().object_fit(ObjectFit::Contain))
                    }
                    None => el.child(IconView::new(IconRole::File).size(size).color(colors.text)),
                })
                .into_any_element();
        }
        let paused = row.value.state == DownloadState::Paused;
        let fill = if paused {
            with_opacity(colors.accent, LIBRARY_LIST.paused_opacity)
        } else {
            colors.accent
        };
        let ring = ProgressRing {
            size: LIBRARY_LIST.ring_size,
            stroke: LIBRARY_LIST.ring_stroke,
            track: colors.pill_hover,
            fill,
            progress: row.progress.unwrap_or(LIBRARY_LIST.ring_spin_portion),
            turn: 0.0,
        };
        // Without a known size a quarter arc circles, but only while bytes
        // are arriving.
        let spins = row.progress.is_none() && !paused && theme.animations_enabled(cx);
        let ring = if spins {
            ring.with_animation(
                ("library-download-spin", row.value.id.get()),
                Animation::new(theme.duration(LIBRARY_LIST.ring_spin_ms)).repeat(),
                |ring, turn| ProgressRing { turn, ..ring },
            )
            .into_any_element()
        } else {
            ring.into_any_element()
        };
        let overhang = (LIBRARY_LIST.ring_size - size) / 2.0;
        frame
            .flex()
            .items_center()
            .justify_center()
            .child(
                IconView::new(Icon::Standalone("forward"))
                    .size(size * LIBRARY_LIST.download_pending_scale)
                    .color(colors.accent)
                    .rotation(radians(std::f32::consts::FRAC_PI_2)),
            )
            .child(div().absolute().top(-overhang).left(-overhang).child(ring))
            .max_w(relative(1.0))
            .into_any_element()
    }
}
