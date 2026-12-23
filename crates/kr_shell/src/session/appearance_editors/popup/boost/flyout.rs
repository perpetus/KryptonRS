//! Anchored secondary controls for the Boost panel.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, Focusable as _, Pixels, WeakEntity, Window,
    canvas, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity},
};
use kr_core::core::geometry::Rect;
use kr_ui::{
    ActiveTheme as _, ColorPicker,
    tokens::native_controls::flyout::{BORDER, TARGET_GAP},
};

use super::{BoostEditor, ColorRole, EditorKey, Section, colors};
use crate::{
    ShellSession, chrome::backdrop::rgba_to_core_color, workspace::popup::FlyoutWindowController,
};

type Anchor = Rc<Cell<Option<Bounds<Pixels>>>>;

pub(super) struct BoostFlyout {
    window: Option<Rc<FlyoutWindowController>>,
    details: Anchor,
    colors: Anchor,
    size: Anchor,
    case: Anchor,
    code: Anchor,
    background: Anchor,
    foreground: Anchor,
}

impl BoostFlyout {
    pub(super) fn new(session: &WeakEntity<ShellSession>, cx: &App) -> Self {
        Self {
            window: session.upgrade().map(|entity| {
                Rc::new(FlyoutWindowController::new(
                    session.clone(),
                    Rc::clone(entity.read(cx).host()),
                ))
            }),
            details: Anchor::default(),
            colors: Anchor::default(),
            size: Anchor::default(),
            case: Anchor::default(),
            code: Anchor::default(),
            background: Anchor::default(),
            foreground: Anchor::default(),
        }
    }

    fn anchor(&self, section: Section) -> &Anchor {
        match section {
            Section::Details => &self.details,
            Section::ColorSettings => &self.colors,
            Section::Size => &self.size,
            Section::Case => &self.case,
            Section::Code => &self.code,
            Section::Color(ColorRole::Background) => &self.background,
            Section::Color(ColorRole::Foreground) => &self.foreground,
        }
    }

    pub(super) fn probe(&self, section: Section) -> AnyElement {
        let anchor = Rc::clone(self.anchor(section));
        canvas(
            move |bounds, window, _| anchor.set(Some(window.visual_bounds(bounds))),
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    pub(super) fn close(&self, cx: &mut App) {
        if let Some(window) = &self.window {
            let window = Rc::clone(window);
            cx.defer(move |cx| window.destroy(cx));
        }
    }

    /// Resizes the open card once the caller has left its window.
    pub(super) fn resize(&self, (width, height): (f32, f32), cx: &mut App) {
        if let Some(window) = &self.window {
            let window = Rc::clone(window);
            cx.defer(move |cx| window.resize_card_to(Some(width), height, cx));
        }
    }
}

impl BoostEditor {
    pub(super) fn toggle_section(
        &mut self,
        section: Section,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.header = None;
        self.palette.cancel();
        if self.section == Some(section) {
            self.close_child(cx);
            return;
        }
        if section == Section::Details {
            let (name, pattern) = (self.draft.name.clone(), self.draft.pattern.clone());
            self.name.update(cx, |input, cx| input.set_value(&name, cx));
            self.pattern
                .update(cx, |input, cx| input.set_value(&pattern, cx));
            self.match_kind = self.draft.match_kind;
            self.details_error = false;
        }
        self.picker = match section {
            Section::Color(role) => Some(self.new_picker(role, cx)),
            Section::Details
            | Section::ColorSettings
            | Section::Size
            | Section::Case
            | Section::Code => None,
        };
        crate::chrome::tooltip::tooltip_dismiss(cx);

        let Some(anchor) = self.flyout.anchor(section).get() else {
            return;
        };
        let Some(child) = &self.flyout.window else {
            return;
        };
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let rtl = session.read(cx).store().window().right_to_left;
        let radius = f32::from(cx.theme().resolve_radius(cx.theme().radii.overlay));
        let (width, height) = self.section_size(section, window, cx);
        let geometry = crate::workspace::popup::FlyoutGeometry::compute(
            width, height, radius, BORDER, window, cx,
        );
        let mut placement = geometry.popup_options(window.window_handle(), Rect::default(), rtl);
        placement.anchor_rect = anchor;
        placement.anchor = if rtl {
            PopupAnchor::TopRight
        } else {
            PopupAnchor::TopLeft
        };
        placement.gravity = if rtl {
            PopupGravity::BottomRight
        } else {
            PopupGravity::BottomLeft
        };
        placement.offset = point(
            if rtl {
                TARGET_GAP - geometry.shadow_insets.left_dip()
            } else {
                geometry.shadow_insets.right_dip() - TARGET_GAP
            },
            -geometry.shadow_insets.top_dip(),
        );
        placement.constraint_adjustment = PopupConstraintAdjustment::FLIP_X
            | PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::SLIDE_Y;

        let weak = cx.weak_entity();
        let dismiss = weak.clone();
        let shell = self.session.clone();
        let key = self.key;
        let first = self.first_focus(section, cx);
        let picker = self.picker.clone();
        self.section = Some(section);
        child.open_placed(
            placement,
            rtl,
            geometry,
            Rc::new(move |window, cx| {
                weak.update(cx, |view, cx| view.render_section(section, window, cx))
                    .unwrap_or_else(|_| div().into_any_element())
            }),
            Rc::new(move |cx| {
                cx.defer({
                    let dismiss = dismiss.clone();
                    move |cx| {
                        drop(dismiss.update(cx, |view, cx| {
                            if view.section == Some(section) {
                                view.close_child(cx);
                            }
                        }));
                    }
                });
            }),
            Some(Rc::new(move |popup, window, cx| {
                if shell
                    .upgrade()
                    .is_some_and(|entity| EditorKey::current(entity.read(cx)) == Some(key))
                {
                    crate::settings::dropdown::install(window, shell.clone(), cx);
                    crate::chrome::text_menu::install(window, shell.clone(), cx);
                    popup.set_text_input_active(matches!(
                        section,
                        Section::Details | Section::Code | Section::Color(_)
                    ));
                    // The native flyout focuses its first control.
                    first.focus(window, cx);
                    if let Some(picker) = &picker {
                        picker.update(cx, |picker, cx| picker.watch_fields(window, cx));
                    }
                }
            })),
            None,
            cx,
        );
    }

    fn new_picker(&self, role: ColorRole, cx: &mut Context<Self>) -> gpui::Entity<ColorPicker> {
        let palette = colors(cx.theme());
        let (color, fallback) = match role {
            ColorRole::Background => (self.draft.background, palette.default_background),
            ColorRole::Foreground => (self.draft.foreground, palette.default_foreground),
        };
        let start = if color.0 == 0 {
            rgba_to_core_color(fallback)
        } else {
            color
        };
        let editor = cx.weak_entity();
        cx.new(|cx| {
            ColorPicker::new(
                [start.r(), start.g(), start.b()],
                move |rgb, window, cx| {
                    drop(editor.update(cx, |editor, cx| editor.pick_color(role, rgb, window, cx)));
                },
                cx,
            )
        })
    }

    /// The control a flyout focuses when it opens.
    fn first_focus(&self, section: Section, cx: &App) -> FocusHandle {
        match section {
            Section::Details => self.name.read(cx).focus_handle(cx),
            Section::Code => self.css.read(cx).focus_handle(cx),
            Section::ColorSettings => self.stops.handle("boost-contrast", cx),
            Section::Size => self.stops.handle("boost-text-size", cx),
            Section::Case => self.stops.handle(("boost-case-option", 0_usize), cx),
            Section::Color(_) => self.picker.as_ref().map_or_else(
                || self.flyout_root.clone(),
                |picker| picker.read(cx).first_focus(),
            ),
        }
    }
}
