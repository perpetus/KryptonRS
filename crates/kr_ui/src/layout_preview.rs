//! Miniature browser-layout diagram for Settings and Onboarding cards
//! (ported from `layout_preview.cpp:15-245`).
//!
//! `kr_ui` stays free of `kr_core`: callers supply pre-computed preview
//! rectangles (`LayoutPreviewSpec`, built in `kr_shell` from `kr_core`'s
//! `compute_layout` & `horizontal_tab_widths_for`), and this element paints
//! them scaled uniformly inside the requested diagram box using exact
//! `SETTINGS_LAYOUT_PREVIEW` tokens.

use gpui::prelude::*;
use gpui::{App, IntoElement, Pixels, RenderOnce, Rgba, Window, div, px};

use crate::color::with_opacity;
use crate::tokens::settings::SETTINGS_LAYOUT_PREVIEW;
use crate::{ActiveTheme as _, Theme};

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

/// Uniformly scaled miniature browser-layout diagram (`MakeLayoutPreview` in
/// `layout_preview.cpp:232-245`).
#[derive(IntoElement)]
pub struct LayoutPreview {
    spec: LayoutPreviewSpec,
    width: Pixels,
    height: Pixels,
    surface: Option<Rgba>,
    ink: Option<Rgba>,
}

impl LayoutPreview {
    /// Creates a preview diagram using default card diagram dimensions
    /// (`SETTINGS_LAYOUT_PREVIEW.diagram_width × diagram_height`).
    #[must_use]
    pub fn new(spec: LayoutPreviewSpec) -> Self {
        Self {
            spec,
            width: SETTINGS_LAYOUT_PREVIEW.diagram_width,
            height: SETTINGS_LAYOUT_PREVIEW.diagram_height,
            surface: None,
            ink: None,
        }
    }

    /// Sets the target bounding box in DIPs; the `860×460` design canvas is
    /// scaled uniformly and centered inside it.
    #[must_use]
    pub fn size(mut self, width: Pixels, height: Pixels) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Overrides the card surface and ink colours (defaults to
    /// `theme.settings.surface` and `theme.settings.foreground`).
    #[must_use]
    pub fn colors(mut self, surface: Rgba, ink: Rgba) -> Self {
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
        let palette = LayoutPreviewPalette::resolve(theme, surface, ink);

        let design_w = SETTINGS_LAYOUT_PREVIEW.width;
        let design_h = SETTINGS_LAYOUT_PREVIEW.height;
        let box_w: f32 = self.width.into();
        let box_h: f32 = self.height.into();
        let scale = (box_w / design_w).min(box_h / design_h).max(0.0);
        let scaled_w = design_w * scale;
        let scaled_h = design_h * scale;
        let origin_x = (box_w - scaled_w) * 0.5;
        let origin_y = (box_h - scaled_h) * 0.5;

        let mut container = div().relative().flex_none().w(self.width).h(self.height);

        for block in self.spec.blocks {
            let radius = theme.resolve_radius(px(block.radius * scale));
            let stroke = px(
                (block.stroke_width * scale).max(if block.stroke_width > 0.0 { 0.75 } else { 0.0 }),
            );
            container = container.child(
                div()
                    .absolute()
                    .left(px(origin_x + block.rect.x * scale))
                    .top(px(origin_y + block.rect.y * scale))
                    .w(px(block.rect.width * scale))
                    .h(px(block.rect.height * scale))
                    .rounded(radius)
                    .when_some(palette.resolve_fill(block.fill), Styled::bg)
                    .when(block.stroke_width > 0.0, |el| {
                        el.border(stroke).border_color(palette.frame)
                    }),
            );
        }

        container
    }
}
