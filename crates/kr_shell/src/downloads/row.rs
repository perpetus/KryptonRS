use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ExternalFileDragCancel, FileDragPaths, Font, IntoElement, MouseButton,
    MouseMoveEvent, Pixels, Point, RenderImage, RenderOnce, Role, SharedString, TextRun,
    WeakEntity, Window, WindowTextSystem, canvas, div, px,
};
use kr_core::{
    core::ids::DownloadId,
    model::{
        downloads::{DownloadCommand, DownloadState},
        menu::MenuKind,
        ui_text::downloads::DownloadsText,
    },
    presentation::library::{
        downloads::{DownloadRow, DownloadStatus},
        palette::LibraryPalette,
    },
};
use kr_ui::{
    ActiveTheme as _, HoverFill, IconArtwork, IconButton, IconRole,
    tokens::{library::DOWNLOAD_STACK, motion::DOWNLOAD_COMPLETE_MS},
};

use crate::{ShellSession, chrome::drag_picture::drag_picture, downloads::badge::DownloadBadge};

#[derive(Default)]
struct RowInput {
    bounds: Cell<Bounds<Pixels>>,
    press: Cell<Option<Point<Pixels>>>,
    drag: RefCell<Option<ExternalFileDragCancel>>,
    native_started: Cell<bool>,
    hovered: Cell<bool>,
    state: Cell<Option<DownloadState>>,
    completion: Cell<Option<Instant>>,
}

impl Drop for RowInput {
    fn drop(&mut self) {
        if let Some(cancel) = self.drag.get_mut().take() {
            cancel.cancel();
        }
    }
}

#[derive(IntoElement)]
pub(super) struct DownloadEntry {
    id: DownloadId,
    title: SharedString,
    status: SharedString,
    state: DownloadState,
    action: Option<(DownloadCommand, DownloadsText, IconRole)>,
    can_open: bool,
    can_drag: bool,
    progress: Option<f32>,
    icon: Option<Arc<RenderImage>>,
    palette: LibraryPalette,
    sidebar: bool,
    compact: bool,
    interactive: bool,
    session: WeakEntity<ShellSession>,
}

impl DownloadEntry {
    pub(super) fn new(
        row: DownloadRow<'_>,
        model: &ShellSession,
        session: WeakEntity<ShellSession>,
        palette: LibraryPalette,
        sidebar: bool,
        compact: bool,
    ) -> Self {
        let action = if row.can_cancel {
            Some((
                DownloadCommand::Cancel,
                DownloadsText::DownloadCancel,
                IconRole::Close,
            ))
        } else if row.can_show {
            Some((
                DownloadCommand::ShowInFolder,
                DownloadsText::DownloadShow,
                IconRole::Folder,
            ))
        } else if row.can_remove {
            Some((
                DownloadCommand::Remove,
                DownloadsText::DownloadRemove,
                IconRole::Delete,
            ))
        } else {
            None
        };
        Self {
            id: row.value.id,
            title: row.value.file_name.clone().into(),
            status: status_text(&row),
            state: row.value.state,
            action,
            can_open: row.can_open,
            can_drag: row.drag_path.is_some(),
            progress: row.pending.then(|| row.progress.unwrap_or(0.0)),
            icon: row.value.icon.and_then(|id| model.resolve_image(id)),
            palette,
            sidebar,
            compact,
            interactive: true,
            session,
        }
    }

    pub(super) const fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
}

fn status_text(row: &DownloadRow<'_>) -> SharedString {
    match row.status {
        DownloadStatus::Host(status) => status.to_owned().into(),
        DownloadStatus::Localized(status) => kr_i18n::text(status.fluent_id()),
    }
}

/// The width a complete dropdown row wants: badge, the wider of its title and
/// status, and the reserved action column (`SetActionSpaceReserved`).
pub(super) fn natural_width(row: &DownloadRow<'_>, text: &WindowTextSystem, cx: &App) -> Pixels {
    let t = DOWNLOAD_STACK;
    let theme = cx.theme();
    let measure = |label: SharedString, font_size: Pixels| {
        let run = TextRun {
            len: label.len(),
            font: Font {
                family: theme.typography.family.clone(),
                ..Font::default()
            },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        text.shape_text(label, font_size, &[run], None, None)
            .map_or(px(0.0), |lines| {
                lines
                    .iter()
                    .fold(px(0.0), |width, line| width.max(line.width()))
            })
    };
    let title = measure(
        row.value.file_name.clone().into(),
        theme.scale_font(t.title_size),
    );
    let status = measure(status_text(row), theme.scale_font(t.subtitle_size));
    let label = px(f32::from(title.max(status)).ceil());
    t.entry_padding_inline * 2.0
        + t.badge_margin_start
        + t.badge_size
        + t.badge_margin_end
        + label
        + t.action_size
        + t.action_margin_end
}

impl RenderOnce for DownloadEntry {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ("download-row", self.id.get());
        let state = window.use_keyed_state(key, cx, |_, _| Rc::new(RowInput::default()));
        let input = Rc::clone(state.read(cx));
        let t = DOWNLOAD_STACK;
        let theme = cx.theme();
        let previous = input.state.replace(Some(self.state));
        let animate = self.interactive && theme.animations_enabled(cx);
        if self.state != DownloadState::Complete || !animate {
            input.completion.set(None);
        } else if previous
            .is_some_and(|state| matches!(state, DownloadState::InProgress | DownloadState::Paused))
        {
            input.completion.set(Some(Instant::now()));
        }
        let completion = input.completion.get().and_then(|start| {
            let duration = theme.duration(DOWNLOAD_COMPLETE_MS);
            let elapsed = start.elapsed();
            (elapsed < duration).then(|| elapsed.as_secs_f32() / duration.as_secs_f32())
        });
        if completion.is_some() {
            window.request_animation_frame();
        } else {
            input.completion.set(None);
        }
        let can_drag = self.can_drag;
        let can_open = self.can_open;
        let sidebar = self.sidebar;
        let id = self.id;
        let press = Rc::clone(&input);
        let outside = Rc::clone(&input);
        let hover = Rc::clone(&input);
        let movement = Rc::clone(&input);
        let tap = Rc::clone(&input);
        let right = Rc::clone(&input);
        let move_session = self.session.clone();
        let tap_session = self.session.clone();
        let context_session = self.session.clone();
        let action_input = Rc::clone(&input);
        let show_action = self.interactive && !self.compact && input.hovered.get();
        let row_action = self.action.map(|(command, key, icon)| {
            let session = self.session.clone();
            div()
                .flex_none()
                .mr(t.action_margin_end)
                .size(t.action_size)
                .when(show_action, |el| {
                    el.child(
                        IconButton::new(
                            ("download-action", id.get()),
                            icon,
                            kr_i18n::text(key.fluent_id()),
                        )
                        .artwork(IconArtwork::FixedFluent)
                        .size(t.action_size)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            action_input.press.set(None);
                            send_command(&session, id, command, cx);
                        }),
                    )
                })
        });
        let radius = theme.corner(|corners| corners.card, t.entry_radius);
        div()
            .id(key)
            .when(self.interactive, |el| {
                el.role(Role::Button).aria_label(self.title.clone())
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(t.entry_height)
            .px(t.entry_padding_inline)
            .rounded(radius)
            .when(self.interactive, |el| {
                el.child(HoverFill::button(theme.palette.button_hover, radius))
                    .on_hover(move |entered, window, _| {
                        if hover.hovered.replace(*entered) != *entered {
                            window.refresh();
                        }
                    })
                    .on_mouse_down(MouseButton::Left, move |event, _, _| {
                        press.native_started.set(false);
                        press.press.set(can_drag.then_some(event.position));
                    })
                    .on_mouse_move(move |event, window, cx| {
                        start_drag(&movement, &move_session, id, event, window, cx);
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, _, _| outside.press.set(None))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        tap.press.set(None);
                        if can_open && !tap.native_started.get() {
                            send_command(&tap_session, id, DownloadCommand::Open, cx);
                        }
                    })
                    .on_mouse_up(MouseButton::Right, move |event, _, cx| {
                        cx.stop_propagation();
                        right.press.set(None);
                        let Some(session) = context_session.upgrade() else {
                            return;
                        };
                        let rect = session
                            .read(cx)
                            .surface_bounds_to_frame(sidebar, right.bounds.get());
                        let full = event.modifiers.shift;
                        cx.defer(move |cx| {
                            session.update(cx, |session, cx| {
                                let _request = session.request_menu(
                                    MenuKind::Download,
                                    id.get(),
                                    rect,
                                    full,
                                    cx,
                                );
                            });
                        });
                    })
            })
            .child(
                canvas(
                    move |bounds, window, _| input.bounds.set(window.visual_bounds(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(DownloadBadge {
                progress: self.progress,
                completion,
                picture: self.icon,
                palette: self.palette,
                compact: self.compact,
                scale: 1.0,
            })
            .when(!self.compact, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .text_size(theme.scale_font(t.title_size))
                                .opacity(t.title_opacity)
                                .child(self.title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(theme.scale_font(t.subtitle_size))
                                .opacity(t.subtitle_opacity)
                                .child(self.status),
                        ),
                )
            })
            .children(row_action.filter(|_| !self.compact && (!sidebar || show_action)))
    }
}

fn send_command(
    session: &WeakEntity<ShellSession>,
    id: DownloadId,
    command: DownloadCommand,
    cx: &mut App,
) {
    let session = session.clone();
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

fn start_drag(
    input: &Rc<RowInput>,
    session: &WeakEntity<ShellSession>,
    id: DownloadId,
    event: &MouseMoveEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(initial) = input.press.get() else {
        return;
    };
    if event.pressed_button != Some(MouseButton::Left) {
        input.press.set(None);
        return;
    }
    let Some(threshold) = window.external_file_drag_threshold() else {
        return;
    };
    if (event.position.x - initial.x).abs() < threshold.width
        && (event.position.y - initial.y).abs() < threshold.height
    {
        return;
    }
    input.press.set(None);
    let Some(session) = session.upgrade() else {
        return;
    };
    let model = session.read(cx);
    let Some(download) = model
        .store()
        .library()
        .find_download(id)
        .filter(|row| row.can_drag_file())
    else {
        return;
    };
    let path = PathBuf::from(&download.file_path);
    if !path.is_absolute() || input.bounds.get().size.width <= px(0.0) {
        return;
    }
    let Some(mut lifecycle) = model.host().download_file_drag(window) else {
        return;
    };
    lifecycle.picture = download
        .icon
        .and_then(|icon| model.resolve_image(icon))
        .and_then(|icon| drag_picture(&icon, window));
    let shelf = model.download_shelf();
    if shelf.read(cx).file_drag.is_some() {
        return;
    }
    let drag_shelf = shelf.downgrade();
    let async_cx = cx.to_async();
    let cancel = lifecycle.cancel.clone();
    let finished = Rc::downgrade(input);
    let end = lifecycle.end;
    lifecycle.end = Box::new(move |outcome| {
        if let Some(input) = finished.upgrade() {
            input.press.set(None);
            input.drag.borrow_mut().take();
        }
        end(outcome);
        async_cx
            .spawn(async move |cx| {
                let _finished = drag_shelf.update(cx, |shelf, cx| shelf.finish_file_drag(cx));
            })
            .detach();
    });
    if window.start_external_file_drag(&FileDragPaths::new([(path, false)]), lifecycle) {
        input.native_started.set(true);
        *input.drag.borrow_mut() = Some(cancel.clone());
        shelf.update(cx, |shelf, _| shelf.begin_file_drag(cancel));
        cx.stop_propagation();
    }
}
