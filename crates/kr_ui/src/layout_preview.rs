//! Miniature browser-layout diagram for Settings and Onboarding cards
//! (`layout_preview.cpp:20-38, 206-245`).
//!
//! `kr_ui` stays free of `kr_core`: callers supply the shapes
//! (`LayoutPreviewSpec`, built in `kr_shell` from the shared layout rules),
//! and this element paints them, shrinking the whole picture to the width it
//! gets.

use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, Hsla, IntoElement, Pixels, RenderOnce, Rgba, Window, canvas, point,
    px, quad, size, transparent_black,
};

use crate::color::with_opacity;
use crate::tokens::settings::SETTINGS_LAYOUT_PREVIEW;
use crate::{ActiveTheme as _, CornerStyle, Theme};

/// Design-space rectangle (in `860×460` preview units from
/// `SETTINGS_LAYOUT_PREVIEW`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PreviewRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PreviewRect {
    /// Creates a preview rectangle.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Semantic fill role for one block in a [`LayoutPreviewSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewFill {
    None,
    Page,
    Chrome,
    Control,
    Mark,
    Active,
}

/// One rounded rectangle inside the miniature layout canvas
/// (`Block` in `layout_preview.cpp:20-38`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewBlock {
    pub rect: PreviewRect,
    pub radius: f32,
    pub fill: PreviewFill,
    pub stroke_width: f32,
}

/// Resolved colours for a [`LayoutPreview`] (`LayoutPreviewPalette::Apply` in
/// `layout_preview.cpp:206-230`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutPreviewPalette {
    pub page: Rgba,
    pub frame: Rgba,
    pub chrome: Rgba,
    pub control: Rgba,
    pub mark: Rgba,
    pub active: Rgba,
}

impl LayoutPreviewPalette {
    /// Derives the preview palette from `theme`, `surface`, and `ink` with
    /// High Contrast overrides (`layout_preview.cpp:219-230`).
    #[must_use]
    pub fn resolve(theme: &Theme, surface: Rgba, ink: Rgba) -> Self {
        let p = &SETTINGS_LAYOUT_PREVIEW;
        if theme.system.high_contrast {
            let system_page = theme.palette.pill;
            let system_ink = theme.palette.text;
            return Self {
                page: system_page,
                frame: system_ink,
                chrome: system_page,
                control: system_page,
                mark: system_ink,
                active: theme.palette.tab_active,
            };
        }
        Self {
            page: surface,
            frame: with_opacity(ink, ink.a * p.frame_opacity),
            chrome: with_opacity(ink, ink.a * p.chrome_opacity),
            control: with_opacity(ink, ink.a * p.control_opacity),
            mark: with_opacity(ink, ink.a * p.mark_opacity),
            active: with_opacity(theme.accent, theme.accent.a * p.active_opacity),
        }
    }

    fn resolve_fill(self, role: PreviewFill) -> Option<Rgba> {
        match role {
            PreviewFill::None => None,
            PreviewFill::Page => Some(self.page),
            PreviewFill::Chrome => Some(self.chrome),
            PreviewFill::Control => Some(self.control),
            PreviewFill::Mark => Some(self.mark),
            PreviewFill::Active => Some(self.active),
        }
    }
}

/// Complete geometry of one miniature layout preview canvas (`860×460`
/// logical coordinates from `SETTINGS_LAYOUT_PREVIEW`).
#[derive(Clone, Debug, Default)]
pub struct LayoutPreviewSpec {
    pub blocks: Vec<PreviewBlock>,
}

/// Miniature browser window that scales as one picture (`MakeLayoutPreview`
/// in `layout_preview.cpp:232-245`).
#[derive(IntoElement)]
pub struct LayoutPreview {
    spec: LayoutPreviewSpec,
    max_height: Pixels,
    surface: Option<Rgba>,
    ink: Option<Rgba>,
}

impl LayoutPreview {
    /// Creates a diagram that fills its parent's width, up to the size a
    /// layout card gives it.
    #[must_use]
    pub const fn new(spec: LayoutPreviewSpec) -> Self {
        Self {
            spec,
            max_height: SETTINGS_LAYOUT_PREVIEW.diagram_height,
            surface: None,
            ink: None,
        }
    }

    /// Lowers the height the diagram may grow to.
    #[must_use]
    pub const fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = height;
        self
    }

    /// Overrides the card surface and ink colours (defaults to
    /// `theme.settings.surface` and `theme.settings.foreground`).
    #[must_use]
    pub const fn colors(mut self, surface: Rgba, ink: Rgba) -> Self {
        self.surface = Some(surface);
        self.ink = Some(ink);
        self
    }
}

impl RenderOnce for LayoutPreview {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let surface = self.surface.unwrap_or(theme.settings.surface);
        let ink = self.ink.unwrap_or(theme.settings.foreground);
        let painter = Painter {
            palette: LayoutPreviewPalette::resolve(theme, surface, ink),
            corners: theme.customization.corners,
            soften: !theme.system.high_contrast,
        };
        let ratio = SETTINGS_LAYOUT_PREVIEW.width / SETTINGS_LAYOUT_PREVIEW.height;
        let max_width = SETTINGS_LAYOUT_PREVIEW
            .diagram_width
            .min(self.max_height * ratio);

        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| painter.paint(&self.spec.blocks, bounds, window),
        )
        .flex_none()
        .w_full()
        .min_w_0()
        .min_h_0()
        .max_w(max_width)
        .aspect_ratio(ratio)
    }
}

/// How the shapes of one diagram are drawn.
#[derive(Clone, Copy)]
struct Painter {
    palette: LayoutPreviewPalette,
    corners: CornerStyle,
    /// Whether outlines thinner than a pixel fade instead of staying solid.
    soften: bool,
}

impl Painter {
    fn paint(self, blocks: &[PreviewBlock], bounds: Bounds<Pixels>, window: &mut Window) {
        let design = size(
            SETTINGS_LAYOUT_PREVIEW.width,
            SETTINGS_LAYOUT_PREVIEW.height,
        );
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let scale = (width / design.width).min(height / design.height);
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let device = window.scale_factor();
        let origin = bounds.origin
            + point(
                px(design.width.mul_add(-scale, width) / 2.0),
                px(design.height.mul_add(-scale, height) / 2.0),
            );
        for block in blocks {
            let rect = block.rect;
            let stroke = block.stroke_width * scale;
            // Icons and text lines are a few pixels wide. Whole pixels keep
            // those of one size alike wherever they land.
            let extent = |length: f32| {
                let length = length * scale;
                px(if block.stroke_width > 0.0 {
                    length
                } else {
                    (length * device).round().max(1.0) / device
                })
            };
            // The window draws every outline at least a pixel wide.
            let coverage = if self.soften {
                (stroke * device).min(1.0)
            } else {
                1.0
            };
            let frame = self.palette.frame;
            window.paint_quad(quad(
                Bounds::new(
                    origin + point(px(rect.x * scale), px(rect.y * scale)),
                    size(extent(rect.width), extent(rect.height)),
                ),
                self.corners.resolve(px(block.radius)) * scale,
                self.palette
                    .resolve_fill(block.fill)
                    .map_or_else(transparent_black, Hsla::from),
                px(stroke),
                with_opacity(frame, frame.a * coverage),
                BorderStyle::Solid,
            ));
        }
    }
}
