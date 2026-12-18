use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ExternalFileDragCancel, FileDragPaths, IntoElement, MouseButton, MouseMoveEvent,
    Pixels, Point, RenderImage, RenderOnce, Role, SharedString, WeakEntity, Window, canvas, div,
};
use kr_core::{
    core::ids::DownloadId,
    model::{downloads::DownloadCommand, menu::MenuKind, ui_text::downloads::DownloadsText},
    presentation::library::{
        downloads::{DownloadRow, DownloadStatus},
        palette::LibraryPalette,
    },
};
use kr_ui::{ActiveTheme as _, IconArtwork, IconButton, IconRole, tokens::library::DOWNLOAD_STACK};

use crate::{ShellSession, downloads::badge::DownloadBadge};

#[derive(Default)]
struct RowInput {
    bounds: Cell<Bounds<Pixels>>,
    press: Cell<Option<Point<Pixels>>>,
    drag: RefCell<Option<ExternalFileDragCancel>>,
    native_started: Cell<bool>,
    hovered: Cell<bool>,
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
    action: Option<(DownloadCommand, DownloadsText, IconRole)>,
    can_open: bool,
    can_drag: bool,
    progress: Option<f32>,
    icon: Option<Arc<RenderImage>>,
    palette: LibraryPalette,
    sidebar: bool,
    compact: bool,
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
            status: match row.status {
                DownloadStatus::Host(status) => status.to_owned().into(),
                DownloadStatus::Localized(status) => kr_i18n::text(status.fluent_id()),
            },
            action,
            can_open: row.can_open,
            can_drag: row.drag_path.is_some(),
            progress: row.pending.then(|| row.progress.unwrap_or(0.0)),
            icon: row.value.icon.and_then(|id| model.resolve_image(id)),
            palette,
            sidebar,
            compact,
            session,
        }
    }
}

impl RenderOnce for DownloadEntry {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ("download-row", self.id.get());
        let state = window.use_keyed_state(key, cx, |_, _| Rc::new(RowInput::default()));
        let input = Rc::clone(state.read(cx));
        let t = DOWNLOAD_STACK;
        let theme = cx.theme();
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
        let show_action = !self.compact && input.hovered.get();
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
        div()
            .id(key)
            .role(Role::Button)
            .aria_label(self.title.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(t.entry_height)
            .px(t.entry_padding_inline)
            .rounded(theme.resolve_radius(t.entry_radius))
            .hover(|el| el.bg(theme.palette.tab_hover))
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
                        let _request =
                            session.request_menu(MenuKind::Download, id.get(), rect, full, cx);
                    });
                });
            })
            .child(
                canvas(
                    move |bounds, _, _| input.bounds.set(bounds),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(DownloadBadge {
                progress: self.progress,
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
    if !path.is_absolute() || input.bounds.get().size.width <= gpui::px(0.0) {
        return;
    }
    let Some(mut lifecycle) = model.host().download_file_drag(window) else {
        return;
    };
    let cancel = lifecycle.cancel.clone();
    let finished = Rc::downgrade(input);
    let end = lifecycle.end;
    lifecycle.end = Box::new(move |outcome| {
        if let Some(input) = finished.upgrade() {
            input.press.set(None);
            input.drag.borrow_mut().take();
        }
        end(outcome);
    });
    if window.start_external_file_drag(&FileDragPaths::new([(path, false)]), lifecycle) {
        input.native_started.set(true);
        *input.drag.borrow_mut() = Some(cancel);
        cx.stop_propagation();
    }
}
