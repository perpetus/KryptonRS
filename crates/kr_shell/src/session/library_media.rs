//! Tells the browser which media files are on screen, so that it sends only
//! their pictures, and where the open video plays.

use std::rc::Rc;

use gpui::Context;
use kr_core::{
    core::ids::LibraryItemId,
    model::{
        library::LibrarySection,
        library_media::{LibraryMediaView, MediaPlayerPlace},
    },
    state::store::Store,
};

use crate::ShellSession;

/// What the Media section shows, and what the browser knows of it.
#[derive(Default)]
pub(super) struct MediaReport {
    view: LibraryMediaView,
    sent: LibraryMediaView,
    pending: bool,
}

impl ShellSession {
    /// Whether the browser was told about exactly these files.
    pub(crate) fn reports_media_files(
        &self,
        mut files: impl Iterator<Item = LibraryItemId>,
        pixels: i32,
    ) -> bool {
        let view = &self.library_media.view;
        let known = view.items.iter().all(|item| files.next() == Some(*item));
        known && files.next().is_none() && (view.items.is_empty() || view.item_pixels == pixels)
    }

    /// The files in the grid's visible part, and the longest side of their
    /// pictures in pixels.
    pub(crate) fn set_media_files(
        &mut self,
        files: Vec<LibraryItemId>,
        pixels: i32,
        cx: &mut Context<Self>,
    ) {
        self.library_media.view.items = files;
        self.library_media.view.item_pixels = pixels;
        self.report_media(cx);
    }

    /// The file shown large, with the most pixels that its picture can use.
    pub(crate) fn set_media_preview_file(
        &mut self,
        file: Option<LibraryItemId>,
        pixels: (i32, i32),
        cx: &mut Context<Self>,
    ) {
        self.library_media.view.preview = file;
        self.library_media.view.preview_pixels = pixels;
        self.report_media(cx);
    }

    pub(crate) fn set_media_player(
        &mut self,
        place: Option<MediaPlayerPlace>,
        cx: &mut Context<Self>,
    ) {
        self.library_media.view.player = place;
        self.report_media(cx);
    }

    /// Shows a file large, or the one after or before it.
    pub(crate) fn open_media_preview(&mut self, file: LibraryItemId, cx: &mut Context<Self>) {
        self.update_library(cx, |store| store.open_media_preview(file));
    }

    pub(crate) fn step_media_preview(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.update_library(cx, |store| store.step_media_preview(forward));
    }

    pub(crate) fn close_media_preview(&mut self, cx: &mut Context<Self>) {
        self.update_library(cx, Store::close_media_preview);
    }

    /// The browser forgets the view when it hears that the section was hidden.
    pub(super) fn forget_media_view(&mut self) {
        self.library_media.view = LibraryMediaView::default();
        self.library_media.sent = LibraryMediaView::default();
    }

    /// Sends the view after this update, once for all of its changes.
    fn report_media(&mut self, cx: &mut Context<Self>) {
        let report = &mut self.library_media;
        if report.pending || report.view == report.sent {
            return;
        }
        report.pending = true;
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            let view = session.update(cx, |session, _| session.take_media_view());
            if let Ok(Some(view)) = view {
                browser.set_library_media_view(&view, cx);
            }
        });
    }

    fn take_media_view(&mut self) -> Option<LibraryMediaView> {
        self.library_media.pending = false;
        let library = self.store.library();
        // The panel still draws while it closes, when the browser no longer
        // listens.
        if !library.open || library.section != LibrarySection::Media {
            self.forget_media_view();
            return None;
        }
        let report = &mut self.library_media;
        if report.view == report.sent {
            return None;
        }
        report.sent.clone_from(&report.view);
        Some(report.view.clone())
    }
}
