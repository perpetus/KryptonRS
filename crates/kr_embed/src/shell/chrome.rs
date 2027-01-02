//! Chrome placement, caption input, hover refresh and geometry publication.

use super::{SHELLS, Shell, with_live};
use crate::{
    platform::{self, NativeWindow, native_titlebar::CaptionFloorSource},
    reentrancy,
    registry::ShellId,
    snapshot::{ContentBoundsSnapshot, ShellMetricsSnapshot},
    window_backdrop,
};
use gpui::App;
use kr_shell::ShellSession;
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

impl Shell {
    /// Brings the title bar up to date with controls the chrome has measured
    /// since, then shows which joined window button the pointer is on.
    pub(crate) fn refresh_caption_input(&self, cx: &mut App) {
        if self.snapshot.borrow().caption_input_stale() || self.titlebar.missed_areas() {
            self.sync_titlebar(cx);
        }
        #[cfg(target_os = "linux")]
        self.publish_drag_regions(cx);
        let pointer = crate::window_buttons::pointer(&self.snapshot.borrow(), self.input.state());
        if self.session.read(cx).window_button_pointer() != pointer {
            self.session.update(cx, |session, cx| {
                session.set_window_button_pointer(pointer, cx);
            });
        }
    }

    /// Tells the browser which parts of its own surface move the window. The
    /// parts under a bar are this module's own.
    #[cfg(target_os = "linux")]
    fn publish_drag_regions(&self, cx: &mut App) {
        let changed = {
            let snapshot = self.snapshot.borrow();
            let regions = snapshot.window_drag_regions();
            let cache = &mut self.geometry.borrow_mut().last_drag_regions;
            (cache != regions).then(|| {
                cache.clear();
                cache.extend_from_slice(regions);
                cache.clone()
            })
        };
        if let Some(regions) = changed {
            self.host.set_drag_regions(cx, &regions);
        }
    }

    pub(crate) fn sync_titlebar(&self, cx: &mut App) {
        self.snapshot.borrow_mut().caption_input_synced();
        if !self.titlebar.enabled() {
            return;
        }
        #[cfg(windows)]
        {
            self.titlebar
                .follow_block(self.id, &self.snapshot.borrow(), cx);
            self.titlebar.set_dragged(
                self.input.state().in_frame_drag() || self.session.read(cx).resizing_sidebar(),
            );
        }
        let reveal_settled = self.surfaces.toolbar_reveal_settled(cx);
        let changed = {
            let session = self.session.read(cx);
            let theme = session.resolved_theme(cx);
            let snap = self.snapshot.borrow();
            let floor = CaptionFloorSource::read(session, &snap, cx);
            self.titlebar.sync_from_shell(
                &snap,
                theme.appearance == kr_ui::Appearance::Dark,
                theme.system.high_contrast,
                floor,
                reveal_settled.unwrap_or(false),
            )
        };
        #[cfg(windows)]
        self.titlebar.follow_drag(self.id, cx);
        // The reveal root was mid-update. Read it again once that update ends,
        // or a settled strip would keep its buttons hidden.
        if reveal_settled.is_none() && self.titlebar.awaiting_reveal() {
            on_toolbar_reveal_settled(self.id);
        }
        if let Some(metrics) = changed {
            self.snapshot.borrow_mut().record_native_titlebar(metrics);
            let session = self.session.clone();
            cx.defer(move |cx| {
                session.update(cx, |s, cx| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                });
            });
        }
    }

    pub(crate) fn refresh_reveals(
        &self,
        caption_delay_elapsed: bool,
        outside_deadline_elapsed: bool,
        horizontal_elapsed: kr_core::layout::reveal_hover::HorizontalLeave,
        cx: &mut App,
    ) {
        self.reveals.refresh(
            self.id,
            self.input.state().frame(),
            self.input.state(),
            &self.session,
            &self.snapshot,
            self.titlebar.caption_visible(),
            crate::reveal::Elapsed {
                caption: caption_delay_elapsed,
                outside: outside_deadline_elapsed,
                horizontal: horizontal_elapsed,
            },
            cx,
        );
    }

    /// Settles the compact reveals once the Library stops holding them.
    pub(crate) fn library_closed(&self, cx: &mut App) {
        self.reveals.library_closed(
            self.input.state().frame(),
            self.input.state(),
            &self.session,
            &self.snapshot,
            self.titlebar.caption_visible(),
            cx,
        );
        self.input.state().queue_hover_refresh();
    }

    pub(crate) fn on_outside_reveal_timer(&self, serial: u64, cx: &mut App) {
        if self
            .reveals
            .finish_outside_timer(serial, self.input.state())
        {
            self.refresh_reveals(
                false,
                true,
                kr_core::layout::reveal_hover::HorizontalLeave::None,
                cx,
            );
        }
    }

    pub(crate) fn on_caption_reveal_timer(&self, serial: u64, cx: &mut App) {
        if self
            .reveals
            .finish_caption_timer(serial, self.input.state())
        {
            self.refresh_reveals(
                true,
                false,
                kr_core::layout::reveal_hover::HorizontalLeave::None,
                cx,
            );
        }
    }

    pub(crate) fn on_horizontal_reveal_timer(
        &self,
        serial: u64,
        saved_interaction: u64,
        leave: kr_core::layout::reveal_hover::HorizontalLeave,
        cx: &mut App,
    ) {
        if let Some(elapsed) = self.reveals.finish_horizontal_timer(
            serial,
            saved_interaction,
            leave,
            self.input.state(),
        ) {
            self.refresh_reveals(false, false, elapsed, cx);
        }
    }

    pub(crate) fn on_sidebar_retract_timer(&self, serial: u64, cx: &mut App) {
        self.reveals
            .complete_sidebar_retract(serial, &self.session, &self.snapshot, cx);
    }

    pub(crate) fn on_toolbar_retract_timer(&self, serial: u64, cx: &mut App) {
        self.reveals
            .complete_toolbar_retract(serial, &self.session, &self.snapshot, cx);
    }

    /// Synchronously publishes changed shell metrics and card bounds to the
    /// host from `ShellSnapshot` outside any entity lease (`shell.cpp:1170-1242`).
    ///
    /// On Windows, drag regions stay internal to `hit_test_frame` because the embed
    /// owns the window frame (`!view_->OwnsWindowFrame()` is false at `shell.cpp:1237`,
    /// matching `shell_view.cpp:1219`).
    pub(crate) fn publish_geometry(&self, cx: &mut App) {
        static WARNED: AtomicBool = AtomicBool::new(false);
        struct ResetPublishing<'a>(&'a Cell<bool>);
        impl Drop for ResetPublishing<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        if self.publishing_geometry.replace(true) {
            self.pending_publish.set(true);
            return;
        }
        let _reset = ResetPublishing(&self.publishing_geometry);
        let mut converged = false;
        for _ in 0..3 {
            let mut layout = self.snapshot.borrow().layout;
            let minimum = ShellMetricsSnapshot::from_layout(&layout);
            let metrics_changed = {
                let mut cache = self.geometry.borrow_mut();
                let changed = cache.last_metrics.is_none_or(|prev| !prev.matches(minimum));
                if changed {
                    cache.last_metrics = Some(minimum);
                }
                changed
            };
            if metrics_changed {
                self.host
                    .set_shell_metrics(cx, minimum.minimum_width, minimum.minimum_height);
                // Re-read the effective layout in case `set_shell_metrics` synchronously resized.
                layout = self.snapshot.borrow().layout;
            }

            let bounds = ContentBoundsSnapshot::from_layout(&layout);
            let bounds_changed = {
                let mut cache = self.geometry.borrow_mut();
                let changed = cache
                    .last_content_bounds
                    .is_none_or(|prev| !prev.matches(bounds));
                if changed {
                    cache.last_content_bounds = Some(bounds);
                }
                changed
            };
            if bounds_changed {
                self.host.set_content_bounds(
                    cx,
                    bounds.rect,
                    bounds.top_radius,
                    bounds.bottom_radius,
                );
                // Updating content bounds resizes the host's legacy input child
                // without `SWP_NOZORDER`, which raises it to `HWND_TOP`. Keep
                // the SDK caption windows and chrome surfaces above it.
                self.surfaces.keep_stacked();
                layout = self.snapshot.borrow().layout;
            }

            if !self.pending_publish.replace(false) && self.snapshot.borrow().layout == layout {
                converged = true;
                break;
            }
        }
        if !converged {
            self.pending_publish.set(true);
            if !WARNED.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "embed: publish_geometry did not converge within 3 passes; deferring remaining publish"
                );
            }
        }
        #[cfg(target_os = "linux")]
        self.publish_drag_regions(cx);
        // The window colours follow the geometry, as in `shell.cpp:1251-1298`.
        window_backdrop::publish(&self.host, &self.backdrop, &self.session, cx);
    }
}

pub(crate) fn trigger_hover_refresh(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        let _timing = crate::stats::ui_stats_enabled().then(|| crate::stats::InputTiming {
            shell: id,
            started: Instant::now(),
            hover: true,
        });
        let closing_target = SHELLS.with_borrow(|shells| {
            shells.get(id).map(|live| {
                live.surfaces.restack_if_needed();
                if live.input.state().take_keyboard_left() {
                    live.surfaces.release_keyboard(cx);
                }
                if live.input.state().take_chat_left() {
                    live.session.update(cx, ShellSession::leave_chat_text);
                }
                live.refresh_reveals(
                    false,
                    false,
                    kr_core::layout::reveal_hover::HorizontalLeave::None,
                    cx,
                );
                live.refresh_caption_input(cx);
                (
                    live.session.clone(),
                    live.input.state().frame(),
                    live.snapshot.borrow().window.scale_factor,
                )
            })
        });
        if let Some((session, frame, raw_scale)) = closing_target
            && session.read(cx).is_horizontal_closing_active(cx)
            && let Some(cursor) = platform::cursor_position()
                .and_then(|cursor| platform::screen_to_client(frame, cursor))
        {
            let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
                raw_scale
            } else {
                1.0
            };
            ShellSession::on_closing_frame_pointer_move(
                &session,
                gpui::point(
                    gpui::px(cursor.x as f32 / scale),
                    gpui::px(cursor.y as f32 / scale),
                ),
                cx,
            );
        }
    });
}

pub(crate) fn on_titlebar_window_changed(
    id: ShellId,
    presenter: bool,
    size: bool,
    visibility: bool,
) {
    let Some((app, metrics)) = SHELLS.with_borrow(|shells| {
        shells.get(id).map(|shell| {
            let metrics = shell
                .titlebar
                .on_window_changed(presenter, size, visibility);
            (Rc::clone(&shell.app), metrics)
        })
    }) else {
        return;
    };
    if let Some(metrics) = metrics {
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |s, cx, snap| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                    snap.record_native_titlebar(metrics);
                });
            });
        });
    }
}

/// Restacks the steady chrome below the SDK caption windows after the frame
/// is presented (`shell_view.cpp:3634-3648`), or after a window opened in it.
/// `captions_changed` asks for a search through all of the frame's windows.
#[cfg(windows)]
pub(crate) fn restack_surfaces(id: ShellId, captions_changed: bool) {
    let surfaces =
        SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.surfaces)));
    if let Some(surfaces) = surfaces {
        if captions_changed {
            surfaces.restack_all();
        } else {
            surfaces.restack();
        }
    }
}

/// Opens the chrome of a browser window that is about to appear.
pub(crate) fn open_surfaces_with_frame(id: ShellId) {
    let shell = SHELLS.with_borrow(|shells| {
        shells
            .get(id)
            .map(|shell| (Rc::clone(&shell.surfaces), Rc::clone(&shell.app)))
    });
    if let Some((surfaces, app)) = shell {
        surfaces.open_with_frame(&app);
    }
}

/// Opens the chrome of a browser window that appeared without a message this
/// shell could see.
#[cfg(windows)]
pub(crate) fn open_surfaces_if_missed(id: ShellId) {
    let shell = SHELLS.with_borrow(|shells| {
        shells
            .get(id)
            .filter(|shell| shell.surfaces.missed_frame())
            .map(|shell| (Rc::clone(&shell.surfaces), Rc::clone(&shell.app)))
    });
    if let Some((surfaces, app)) = shell {
        surfaces.open_with_frame(&app);
    }
}

pub(crate) fn refresh_titlebar_from_frame(id: ShellId) {
    let Some((app, metrics)) = SHELLS.with_borrow(|shells| {
        shells.get(id).map(|shell| {
            let dragged = shell.input.state().in_frame_drag();
            let metrics = shell.titlebar.refresh_from_frame(dragged);
            (Rc::clone(&shell.app), metrics)
        })
    }) else {
        return;
    };
    if let Some(metrics) = metrics {
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |s, cx, snap| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                    snap.record_native_titlebar(metrics);
                });
            });
        });
    }
}

/// A native move, size or system-menu loop started or ended: pending caption
/// and horizontal leave work no longer applies (`shell_view.cpp:354-381`).
pub(crate) fn on_frame_loop_changed(id: ShellId) {
    // Runs from window procedures and SDK callbacks: never panic on a busy registry.
    let shell = SHELLS
        .try_with(|shells| shells.try_borrow().ok().and_then(|shells| shells.get(id)))
        .ok()
        .flatten();
    if let Some(shell) = shell {
        shell.reveals.cancel_for_frame_loop();
    }
}

/// The toolbar reveal finished sliding in. The native caption buttons appear
/// now, with the strip, not before it (`shell_view.cpp:4048-4061`).
pub(crate) fn on_toolbar_reveal_settled(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| live.sync_titlebar(cx));
    });
}

/// A panel opened or closed over the bars a moment ago: they stop or start
/// moving the window now that its first picture is out.
#[cfg(windows)]
pub(crate) fn on_caption_block_due(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.titlebar.settle_block(&live.snapshot.borrow());
            live.sync_titlebar(cx);
        });
    });
}

/// A drag that resizes the window or the sidebar is taking a while: the bars'
/// areas catch up with it.
#[cfg(windows)]
pub(crate) fn on_caption_areas_due(id: ShellId) {
    with_live(id, |live| live.titlebar.settle_areas());
}

pub(crate) fn on_popup_destroyed(id: ShellId, hwnd: NativeWindow) {
    with_live(id, |live| {
        live.embed_host.on_popup_destroyed(hwnd);
    });
}
