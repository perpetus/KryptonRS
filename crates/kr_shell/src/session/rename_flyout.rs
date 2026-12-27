//! Flyout title editors: a tab whose row shows no editable title
//! (`TabList::EnsureTabRenameEditor`, `tab_list.cpp:74-120`), and the folder
//! label fallback and independently anchored folder icon picker.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, Focusable as _, Role,
    SharedString, WeakEntity, div, point, px, size, transparent_black,
};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{FolderId, TabId},
    },
    model::folder::{FolderCommand, FolderCommandKind},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, TextInput, TextInputPolicy, TextInputVariant,
    tokens::{chrome::TAB_RENAME, settings::SETTINGS},
};

use super::{ShellSession, rename::RenameTarget};
use crate::{
    Browser, ChromeSurface, TextInputSurface,
    host::ShellHost,
    workspace::{
        icon_picker::WorkspaceIconPicker,
        popup::{
            FlyoutAfterOpenHook, FlyoutContentBuilder, FlyoutDismissCallback, FlyoutGeometry,
            FlyoutWindowController,
        },
    },
};

/// `FlyoutContentPadding` (left, top, right, bottom) of the WinUI flyout presenter.
const CONTENT_PADDING: [f32; 4] = [16.0, 15.0, 16.0, 17.0];
/// `TextBoxTopHeaderMargin` bottom.
const HEADER_GAP: f32 = 8.0;
/// `TextControlThemeMinHeight` and the button's `MinHeight`.
const CONTROL_HEIGHT: f32 = 32.0;
/// `TextControlThemePadding` inline start and end.
const FIELD_PADDING: [f32; 2] = [10.0, 6.0];
/// `BodyTextBlockStyle` line height.
const LINE_HEIGHT: f32 = 20.0;

pub(crate) struct RenameFlyout {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    flyout: FlyoutWindowController,
    title: Entity<TextInput>,
    picker: Entity<WorkspaceIconPicker>,
    /// Chrome surface the anchor lives on; read by the session's reveal locks.
    surface: Rc<Cell<Option<ChromeSurface>>>,
    target: Option<RenameTarget>,
    editing_icon: bool,
    error: bool,
    serial: u64,
}

impl RenameFlyout {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        surface: Rc<Cell<Option<ChromeSurface>>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let title = cx.new(|cx| {
            let mut input = TextInput::new("rename-flyout-title", t!("tabs-rename-tab"), cx);
            input.set_variant(TextInputVariant::Bare, cx);
            input.set_policy(
                TextInputPolicy {
                    spell_check: false,
                    ..TextInputPolicy::default()
                },
                cx,
            );
            let submit = weak.clone();
            input.on_submit(move |_, _, cx| {
                let submit = submit.clone();
                cx.defer(move |cx| drop(submit.update(cx, |this, cx| this.submit(false, cx))));
            });
            let changed = weak.clone();
            input.on_change(move |_, _, cx| {
                let changed = changed.clone();
                cx.defer(move |cx| drop(changed.update(cx, RenameFlyout::clear_error)));
            });
            input
        });
        let picker = cx.new(|cx| {
            let mut picker = WorkspaceIconPicker::new(
                "rename-flyout-icon",
                session.clone(),
                Rc::clone(&host),
                true,
                true,
                cx,
            );
            picker.keep_open_on_pick();
            let selected = weak.clone();
            picker.set_on_selection_changed(move |glyph, cx| {
                let selected = selected.clone();
                let glyph = glyph.to_owned();
                cx.defer(move |cx| {
                    drop(selected.update(cx, |this, cx| this.apply_folder_icon(&glyph, cx)));
                });
            });
            let closed = weak;
            picker.set_on_close(move |cx| {
                let closed = closed.clone();
                cx.defer(move |cx| {
                    drop(closed.update(cx, RenameFlyout::hide));
                });
            });
            picker
        });
        Self {
            flyout: FlyoutWindowController::new(session.clone(), Rc::clone(&host)),
            session,
            browser,
            host,
            title,
            picker,
            surface,
            target: None,
            editing_icon: false,
            error: false,
            serial: 0,
        }
    }

    /// Target of the open (or opening) editor.
    pub(crate) const fn target(&self) -> Option<RenameTarget> {
        self.target
    }

    /// Opens the editor beside `anchor`, given in frame-client DIPs. Callers
    /// must not hold the session (see [`Self::hide`]).
    pub(crate) fn open(
        &mut self,
        target: RenameTarget,
        anchor: Rect,
        surface: ChromeSurface,
        title: String,
        cx: &mut Context<Self>,
    ) {
        // The session already holds `surface`'s reveal for this editor.
        self.close_popups(cx);
        self.serial = self.serial.wrapping_add(1);
        self.surface.set(Some(surface));
        self.target = Some(target);
        self.editing_icon = false;
        self.error = false;
        let label = match target {
            RenameTarget::Tab(_) => t!("tabs-rename-tab"),
            RenameTarget::Folder(_) => t!("folders-rename-folder"),
        };
        self.title.update(cx, |input, cx| {
            input.set_label(label, cx);
            input.set_value(title, cx);
        });
        let serial = self.serial;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    this.complete_open(parent, serial, anchor, cx);
                }));
            }),
            cx,
        );
    }

    /// Hides the editor. Callers must not hold the session: closing the icon
    /// picker releases its search field through the session.
    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.serial = self.serial.wrapping_add(1);
        self.target = None;
        self.editing_icon = false;
        let was_open = self.flyout.is_open();
        self.close_popups(cx);
        if self.surface.take().is_some() || was_open {
            let session = self.session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, ShellSession::rename_flyout_closed));
            });
        }
    }

    fn close_popups(&self, cx: &mut Context<Self>) {
        if self.picker.read(cx).owns_input() {
            self.picker.update(cx, WorkspaceIconPicker::close);
        }
        self.flyout.hide(cx);
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.surface.set(None);
        self.picker.update(cx, |picker, cx| picker.destroy(cx));
        self.flyout.destroy(cx);
    }

    pub(crate) fn open_icon(
        &mut self,
        folder: FolderId,
        anchor: Rect,
        surface: ChromeSurface,
        glyph: &str,
        cx: &mut Context<Self>,
    ) {
        self.close_popups(cx);
        self.serial = self.serial.wrapping_add(1);
        self.surface.set(Some(surface));
        self.target = Some(RenameTarget::Folder(folder));
        self.editing_icon = true;
        self.picker
            .update(cx, |picker, cx| picker.set_value(glyph, false, cx));
        let serial = self.serial;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    this.complete_icon_open(parent, serial, anchor, cx);
                }));
            }),
            cx,
        );
    }

    fn complete_icon_open(
        &mut self,
        parent: AnyWindowHandle,
        serial: u64,
        anchor: Rect,
        cx: &mut Context<Self>,
    ) {
        if self.serial != serial || !self.editing_icon {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            self.hide(cx);
            return;
        };
        let offset = {
            let shell = session.read(cx);
            shell.parent_offset_in_frame(
                parent.window_id(),
                &shell.layout(),
                shell.window_state().client,
            )
        };
        let picker = self.picker.clone();
        let bounds = Bounds::new(
            point(px(anchor.x - offset.0), px(anchor.y - offset.1)),
            size(px(anchor.width), px(anchor.height)),
        );
        if parent
            .update(cx, |_, window, cx| {
                picker.update(cx, |picker, cx| picker.open_at(bounds, window, cx));
            })
            .is_err()
        {
            self.hide(cx);
        }
    }

    fn apply_folder_icon(&self, glyph: &str, cx: &mut Context<Self>) {
        let Some(RenameTarget::Folder(folder)) = self.target.filter(|_| self.editing_icon) else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        let session = self.session.clone();
        let glyph = glyph.to_owned();
        cx.defer(move |cx| {
            if let Some((space, name, _)) = folder_values(&session, folder, cx) {
                let _renamed = submit_folder(&*browser, folder, space, &name, &glyph, cx);
            }
        });
    }

    fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.error {
            self.error = false;
            self.resize(cx);
        }
    }

    fn card_width(cx: &App) -> f32 {
        f32::from(TAB_RENAME.width)
            + CONTENT_PADDING[0]
            + CONTENT_PADDING[2]
            + 2.0 * f32::from(cx.theme().sizes.menu.border_width)
    }

    fn card_height(&self, cx: &App) -> f32 {
        let theme = cx.theme();
        let line = f32::from(theme.scale_font(px(LINE_HEIGHT)));
        let control = CONTROL_HEIGHT.max(line + 12.0);
        let gap = f32::from(theme.spacing.section_gap);
        let field = line + HEADER_GAP + control;
        let error = if self.error { gap + line * 2.0 } else { 0.0 };
        let body = field + gap + control + error;
        body + CONTENT_PADDING[1]
            + CONTENT_PADDING[3]
            + 2.0 * f32::from(theme.sizes.menu.border_width)
    }

    fn complete_open(
        &mut self,
        parent: AnyWindowHandle,
        serial: u64,
        anchor: Rect,
        cx: &mut Context<Self>,
    ) {
        if serial != self.serial || self.target.is_none() {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let (offset, rtl) = {
            let guard = session.read(cx);
            let offset = guard.parent_offset_in_frame(
                parent.window_id(),
                &guard.layout(),
                guard.window_state().client,
            );
            (offset, guard.store().window().right_to_left)
        };
        let width = Self::card_width(cx);
        let height = self.card_height(cx);
        let radius = f32::from(cx.theme().resolve_radius(cx.theme().sizes.menu.radius));
        let border = f32::from(cx.theme().sizes.menu.border_width);
        let Ok(geometry) = parent.update(cx, |_, window, cx| {
            FlyoutGeometry::compute(width, height, radius, border, window, cx)
        }) else {
            self.hide(cx);
            return;
        };
        let anchor = Rect {
            x: anchor.x - offset.0,
            y: anchor.y - offset.1,
            ..anchor
        };
        let content = cx.weak_entity();
        let builder: FlyoutContentBuilder = Rc::new(move |_window, cx| {
            content.upgrade().map_or_else(
                || div().into_any_element(),
                |flyout| render_content(&flyout, cx),
            )
        });
        let dismiss = cx.weak_entity();
        let on_dismiss: FlyoutDismissCallback = Rc::new(move |cx| {
            drop(dismiss.update(cx, |this, cx| {
                this.hide(cx);
            }));
        });
        let title = self.title.clone();
        let focus_session = self.session.clone();
        let after_open: FlyoutAfterOpenHook = Rc::new(move |popup, window, cx| {
            popup.set_text_input_active(true);
            title.update(cx, |input, cx| input.select_all(Some(window), cx));
            title.focus_handle(cx).focus(window, cx);
            let session = focus_session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| {
                    session.publish_text_input(Some(TextInputSurface::Popup), cx);
                }));
            });
        });
        self.flyout.open(
            parent,
            anchor,
            rtl,
            geometry,
            builder,
            on_dismiss,
            Some(after_open),
            cx,
        );
    }

    /// Submits the edited title (`TabList::SubmitTabRename`) or folder
    /// (`FolderCommand::Rename`); Reset clears a tab's title override.
    fn submit(&self, reset: bool, cx: &mut Context<Self>) {
        let Some(target) = self.target else {
            return;
        };
        if self.picker.read(cx).owns_input() {
            return;
        }
        let name = if reset {
            String::new()
        } else {
            self.title.read(cx).value().to_owned()
        };
        if matches!(target, RenameTarget::Folder(_)) && name.trim().is_empty() {
            return;
        }
        let session = self.session.clone();
        let serial = self.serial;
        let browser = Rc::clone(&self.browser);
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            let accepted = match target {
                RenameTarget::Tab(tab) => submit_tab(&*browser, tab, &name, cx),
                RenameTarget::Folder(folder) => {
                    folder_values(&session, folder, cx).is_some_and(|(space, _, glyph)| {
                        submit_folder(&*browser, folder, space, &name, &glyph, cx)
                    })
                }
            };
            drop(weak.update(cx, |this, cx| {
                if this.serial != serial {
                    return;
                }
                if accepted {
                    this.hide(cx);
                } else if matches!(target, RenameTarget::Tab(_)) && !this.error {
                    this.error = true;
                    this.resize(cx);
                }
            }));
        });
    }

    fn resize(&self, cx: &mut Context<Self>) {
        let height = self.card_height(cx);
        self.flyout.resize_card(height, cx);
    }
}

fn folder_values(
    session: &WeakEntity<ShellSession>,
    folder: FolderId,
    cx: &App,
) -> Option<(Option<kr_core::core::ids::SpaceId>, String, String)> {
    let session = session.upgrade()?;
    let folder = session.read(cx).store().folders().find(folder)?;
    Some((folder.space, folder.name.clone(), folder.glyph.clone()))
}

fn submit_tab(browser: &dyn Browser, tab: TabId, title: &str, cx: &mut App) -> bool {
    browser.rename_tab(tab, title, cx).is_ok()
}

fn submit_folder(
    browser: &dyn Browser,
    folder: FolderId,
    space: Option<kr_core::core::ids::SpaceId>,
    name: &str,
    glyph: &str,
    cx: &mut App,
) -> bool {
    let command = FolderCommand {
        kind: FolderCommandKind::Rename,
        folder: Some(folder),
        space,
        name,
        glyph,
        ..FolderCommand::default()
    };
    browser.folder_command(&command, cx).is_ok()
}

/// WinUI `Button` (`ButtonPadding` 11,5,11,6, `ControlCornerRadius`).
fn button(
    id: &'static str,
    label: SharedString,
    cx: &App,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let theme = cx.theme();
    let paint = theme.button_paint(transparent_black().into(), theme.menu.border);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .min_h(px(CONTROL_HEIGHT))
        .px(theme.sizes.settings.button_padding_inline)
        .pt(px(5.0))
        .pb(px(6.0))
        .rounded(theme.corner(|corners| corners.button, theme.radii.control_resource))
        .border(SETTINGS.border_width)
        .border_color(paint.border)
        .bg(paint.rest)
        .flex()
        .items_center()
        .justify_center()
        .font_family(theme.typography.family.clone())
        .text_size(theme.scale_font(theme.typography.size))
        .text_color(theme.palette.text)
        .cursor_pointer()
        .hover(move |style| paint.hovered(style))
        .active(move |style| match paint.pressed {
            Some(pressed) => style.bg(pressed),
            None => style.opacity(0.86),
        })
        .on_click(move |_: &ClickEvent, _, cx| on_click(cx))
        .child(label)
        .into_any_element()
}

fn render_content(flyout: &Entity<RenameFlyout>, cx: &App) -> AnyElement {
    let (folder, error, title) = {
        let guard = flyout.read(cx);
        (
            matches!(guard.target, Some(RenameTarget::Folder(_))),
            guard.error,
            guard.title.clone(),
        )
    };
    let theme = cx.theme().clone();
    let font = theme.typography.family.clone();
    let body = theme.scale_font(theme.typography.size);
    let line = theme.scale_font(px(LINE_HEIGHT));
    let control_radius = theme.corner(|corners| corners.field, theme.radii.control_resource);
    let field_paint = theme.field_paint(transparent_black().into(), theme.menu.border);
    let header = if folder {
        t!("folders-rename-folder")
    } else {
        t!("tabs-rename-tab")
    };
    let field = div()
        .flex()
        .flex_col()
        .gap(px(HEADER_GAP))
        .child(
            div()
                .font_family(font.clone())
                .text_size(body)
                .line_height(line)
                .text_color(theme.palette.text)
                .child(header),
        )
        .child(
            div()
                .min_h(px(CONTROL_HEIGHT))
                .pl(px(FIELD_PADDING[0]))
                .pr(px(FIELD_PADDING[1]))
                .flex()
                .items_center()
                .rounded(control_radius)
                .border(SETTINGS.border_width)
                .border_color(field_paint.border)
                .bg(field_paint.rest)
                .child(title),
        );
    let weak = flyout.downgrade();
    let save_label = if folder {
        t!("folders-save-folder")
    } else {
        t!("tabs-rename-tab-save")
    };
    let save_weak = weak.clone();
    let save = button("rename-flyout-save", save_label, cx, move |cx| {
        drop(save_weak.update(cx, |this, cx| this.submit(false, cx)));
    });
    let content = div()
        .size_full()
        .pl(px(CONTENT_PADDING[0]))
        .pt(px(CONTENT_PADDING[1]))
        .pr(px(CONTENT_PADDING[2]))
        .pb(px(CONTENT_PADDING[3]))
        .flex()
        .flex_col()
        .gap(theme.spacing.section_gap)
        .child(field);
    if folder {
        return content.child(div().flex().child(save)).into_any_element();
    }
    let reset = button(
        "rename-flyout-reset",
        t!("tabs-rename-tab-reset"),
        cx,
        move |cx| {
            drop(weak.update(cx, |this, cx| this.submit(true, cx)));
        },
    );
    content
        .child(
            div()
                .flex()
                .gap(theme.spacing.section_gap)
                .child(save)
                .child(reset),
        )
        .when(error, |el| {
            el.child(
                div()
                    .font_family(font)
                    .text_size(body)
                    .line_height(line)
                    .text_color(theme.palette.text)
                    .child(t!("tabs-rename-tab-error")),
            )
        })
        .into_any_element()
}
