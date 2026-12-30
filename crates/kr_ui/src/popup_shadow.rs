//! Pre-rendered WinUI 3 hollow nine-grid popup drop shadows.
//!
//! Ported directly from WinUI 3's `DropShadowRecipe.h`, `ThemeShadow.cpp:190-219`,
//! `ElevationHelper.cpp:18-45`, `Popup.cpp:2123-2195`, and
//! `HWCompNodeWinRT.cpp:1498-1788`.
//!
//! Each unique `(corner_radius, translation_z, theme, scale_factor)` recipe is
//! rasterized once off the UI thread with the exact separable Gaussian kernel
//! (`sigma = BlurRadius / 3.0`, matching Direct2D / Windows.UI.Composition
//! `DropShadow`), sliced into 8 hollow border `RenderImage` pieces (4 corners
//! and 4 stretchable 1 px edges, leaving the interior completely untouched so
//! the WinAppSDK backdrop is never tinted), and cached for the process lifetime.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
#[cfg(debug_assertions)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Corners, Global, ImageFrame, IntoElement, Pixels, RenderImage, canvas, point, px,
    size,
};

use crate::{Appearance, tokens::chrome::COMPACT};

/// WinUI 3 windowed-popup depth class (`CThemeShadow::DropShadowDepthClass` in
/// `ThemeShadow.cpp:190-219`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PopupShadowDepth {
    /// Tooltips: tight insets `(4, 1, 4, 8)` DIP, `Translation.Z = 16` DIP.
    Small,
    /// Menus and flyouts (`MenuFlyoutPresenter`, `FlyoutPresenter`): tight
    /// insets `(10, 2, 10, 18)` DIP, `Translation.Z = 32 + 8 * tier` DIP
    /// (`ElevationHelper.cpp:19-44`).
    Medium { tier: u8 },
    /// Chrome that slides over the page, with the shadow of its own that
    /// [`COMPACT`] gives it.
    Reveal,
}

impl PopupShadowDepth {
    /// Base `Translation.Z` elevation in DIPs (`ElevationHelper.cpp:19-44`).
    #[must_use]
    pub const fn translation_z_dip(self) -> f32 {
        match self {
            Self::Small => 16.0,
            Self::Medium { tier } => 32.0 + (tier as f32) * 8.0,
            Self::Reveal => 0.0,
        }
    }

    /// Unscaled tight windowed-popup HWND margins in DIPs
    /// (`CThemeShadow::GetInsetsForWindowedPopup` in `ThemeShadow.cpp:190-219`).
    #[must_use]
    pub fn base_insets_dip(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Small => (4.0, 1.0, 4.0, 8.0),
            Self::Medium { .. } => (10.0, 2.0, 10.0, 18.0),
            Self::Reveal => {
                let padding = COMPACT.shadow_padding.as_f32();
                (padding, padding, padding, padding)
            }
        }
    }

    const fn class_tag(self) -> u8 {
        match self {
            Self::Small => 0,
            Self::Medium { .. } => 1,
            Self::Reveal => 2,
        }
    }
}

/// DPI-snapped windowed-popup shadow margins (`Popup.cpp:2189-2192`:
/// `ceil(inset * scale) / scale` so fractional scaling never clips the shadow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupShadowInsets {
    pub left_px: u32,
    pub top_px: u32,
    pub right_px: u32,
    pub bottom_px: u32,
    pub scale_factor: f32,
}

impl PopupShadowInsets {
    /// Computes WinUI's exact DPI-snapped windowed-popup margins for `depth`
    /// and `scale_factor`.
    #[must_use]
    pub fn for_depth(depth: PopupShadowDepth, scale_factor: f32) -> Self {
        let scale = scale_factor.max(0.5);
        let (l, t, r, b) = depth.base_insets_dip();
        Self {
            left_px: f32_to_u32_clamped((l * scale).ceil()),
            top_px: f32_to_u32_clamped((t * scale).ceil()),
            right_px: f32_to_u32_clamped((r * scale).ceil()),
            bottom_px: f32_to_u32_clamped((b * scale).ceil()),
            scale_factor: scale,
        }
    }

    #[must_use]
    pub fn left_dip(self) -> Pixels {
        px(self.left_px as f32 / self.scale_factor)
    }

    #[must_use]
    pub fn top_dip(self) -> Pixels {
        px(self.top_px as f32 / self.scale_factor)
    }

    #[must_use]
    pub fn right_dip(self) -> Pixels {
        px(self.right_px as f32 / self.scale_factor)
    }

    #[must_use]
    pub fn bottom_dip(self) -> Pixels {
        px(self.bottom_px as f32 / self.scale_factor)
    }

    #[must_use]
    pub fn horizontal_dip(self) -> Pixels {
        px((self.left_px + self.right_px) as f32 / self.scale_factor)
    }

    #[must_use]
    pub fn vertical_dip(self) -> Pixels {
        px((self.top_px + self.bottom_px) as f32 / self.scale_factor)
    }
}

/// Parameters identifying one cached hollow nine-grid shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupShadowSpec {
    pub depth: PopupShadowDepth,
    pub corner_radius_dip: f32,
    pub appearance: Appearance,
    pub scale_factor: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PopupShadowKey {
    depth_class: u8,
    translation_z_tenths: u16,
    radius_tenths: u16,
    is_dark: bool,
    scale_milli: u16,
}

impl PopupShadowSpec {
    fn key(self) -> PopupShadowKey {
        PopupShadowKey {
            depth_class: self.depth.class_tag(),
            translation_z_tenths: f32_to_u16_clamped(
                (self.depth.translation_z_dip() * 10.0).round(),
            ),
            radius_tenths: f32_to_u16_clamped((self.corner_radius_dip.max(0.0) * 10.0).round()),
            is_dark: self.appearance == Appearance::Dark,
            scale_milli: f32_to_u16_clamped((self.scale_factor.max(0.5) * 1000.0).round()),
        }
    }
}

/// Pre-rendered hollow nine-grid drop shadow (4 corners + 4 stretchable
/// edge strips; no center piece so the backdrop interior is never touched).
pub struct PopupShadowNineGrid {
    pub insets: PopupShadowInsets,
    corner_px: u32,
    top_left: Arc<RenderImage>,
    top_right: Arc<RenderImage>,
    bottom_left: Arc<RenderImage>,
    bottom_right: Arc<RenderImage>,
    top: Arc<RenderImage>,
    bottom: Arc<RenderImage>,
    left: Arc<RenderImage>,
    right: Arc<RenderImage>,
    #[cfg(debug_assertions)]
    debug_layout_logged: Arc<AtomicBool>,
}

impl PopupShadowNineGrid {
    /// Renders the 8 hollow shadow slices around a popup whose full expanded
    /// window size is `size_full()`, matching `self.insets`.
    ///
    /// Uses a single [`gpui::canvas`] calling [`gpui::Window::paint_image`]
    /// directly rather than `img(...).size_full()`: `Img::request_layout`
    /// injects `style.aspect_ratio = Some(w / h)`, which lets Taffy's cross-axis
    /// `min-height: auto` blow narrow horizontal edge strips (`8x27`) up to
    /// `width / (8/27) ≈ 783 DIP` so only row 0 stays visible inside the window.
    #[must_use]
    pub fn render_layer(&self) -> impl IntoElement {
        let insets = self.insets;
        let corner_px = self.corner_px;
        let top_left = self.top_left.clone();
        let top_right = self.top_right.clone();
        let bottom_left = self.bottom_left.clone();
        let bottom_right = self.bottom_right.clone();
        let top = self.top.clone();
        let bottom = self.bottom.clone();
        let left = self.left.clone();
        let right = self.right.clone();
        #[cfg(debug_assertions)]
        let debug_layout_logged = self.debug_layout_logged.clone();

        canvas(
            |_, _, _| {},
            move |bounds, (), window, _cx| {
                let scale = insets.scale_factor;
                let to_dip = |pixels: u32| px(pixels as f32 / scale);

                let left_w = to_dip(insets.left_px);
                let right_w = to_dip(insets.right_px);
                let top_h = to_dip(insets.top_px);
                let bottom_h = to_dip(insets.bottom_px);

                let tl_w = to_dip(insets.left_px + corner_px);
                let tr_w = to_dip(insets.right_px + corner_px);
                let tl_h = to_dip(insets.top_px + corner_px);
                let bl_h = to_dip(insets.bottom_px + corner_px);

                let mid_w = (bounds.size.width - tl_w - tr_w).max(px(0.0));
                let mid_h = (bounds.size.height - tl_h - bl_h).max(px(0.0));
                let x0 = bounds.origin.x;
                let y0 = bounds.origin.y;
                let x_right = bounds.right();
                let y_bottom = bounds.bottom();

                let bl_rect = Bounds::new(point(x0, y_bottom - bl_h), size(tl_w, bl_h));
                let bottom_rect =
                    Bounds::new(point(x0 + tl_w, y_bottom - bottom_h), size(mid_w, bottom_h));
                let right_rect =
                    Bounds::new(point(x_right - right_w, y0 + tl_h), size(right_w, mid_h));

                #[cfg(debug_assertions)]
                if !debug_layout_logged.swap(true, Ordering::Relaxed) {
                    let bl_img = bottom_left.size(0);
                    let b_img = bottom.size(0);
                    let r_img = right.size(0);
                    log::info!(
                        "popup_shadow: canvas paint (scale={:.2}, bounds={:?}, \
                         bottom_left_rect={:?}, bottom_left_img={}x{}, \
                         bottom_rect={:?}, bottom_img={}x{}, \
                         right_rect={:?}, right_img={}x{})",
                        insets.scale_factor,
                        bounds,
                        bl_rect,
                        bl_img.width.0,
                        bl_img.height.0,
                        bottom_rect,
                        b_img.width.0,
                        b_img.height.0,
                        right_rect,
                        r_img.width.0,
                        r_img.height.0,
                    );
                }

                let slices = [
                    (Bounds::new(point(x0, y0), size(tl_w, tl_h)), top_left),
                    (
                        Bounds::new(point(x_right - tr_w, y0), size(tr_w, tl_h)),
                        top_right,
                    ),
                    (bl_rect, bottom_left),
                    (
                        Bounds::new(point(x_right - tr_w, y_bottom - bl_h), size(tr_w, bl_h)),
                        bottom_right,
                    ),
                    (Bounds::new(point(x0 + tl_w, y0), size(mid_w, top_h)), top),
                    (bottom_rect, bottom),
                    (Bounds::new(point(x0, y0 + tl_h), size(left_w, mid_h)), left),
                    (right_rect, right),
                ];

                for (rect, image) in slices {
                    if rect.size.width > px(0.0)
                        && rect.size.height > px(0.0)
                        && let Err(error) =
                            window.paint_image(rect, rect, Corners::default(), image, 0, false)
                    {
                        log::warn!("popup_shadow: paint_image failed: {error:?}");
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// Process-wide cache of off-thread pre-rendered popup nine-grid shadows.
#[derive(Default)]
pub struct PopupShadowCache {
    ready: HashMap<PopupShadowKey, Arc<PopupShadowNineGrid>>,
    in_flight: HashSet<PopupShadowKey>,
}

impl Global for PopupShadowCache {}

impl PopupShadowCache {
    fn ensure_global(cx: &mut App) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
    }

    /// Pre-renders a shadow recipe off the UI thread so the first popup open
    /// hits a warm cache.
    pub fn warm_up(spec: PopupShadowSpec, cx: &mut App) {
        Self::ensure_global(cx);
        let key = spec.key();
        let cache = cx.global_mut::<Self>();
        if cache.ready.contains_key(&key) || !cache.in_flight.insert(key) {
            return;
        }

        let task = cx
            .background_executor()
            .spawn(async move { rasterize_nine_grid(spec) });
        cx.spawn(async move |cx| {
            let grid = task.await;
            cx.update(|cx| {
                if cx.has_global::<Self>() {
                    let cache = cx.global_mut::<Self>();
                    cache.in_flight.remove(&key);
                    if let Some(grid) = grid {
                        cache.ready.insert(key, Arc::new(grid));
                    }
                }
            });
        })
        .detach();
    }

    /// Looks up a cached shadow nine-grid. On a cache miss, schedules
    /// off-thread rasterization and invokes `on_ready` on the UI thread once
    /// the cached nine-grid is inserted (never blocking the UI thread).
    pub fn get_or_request(
        spec: PopupShadowSpec,
        cx: &mut App,
        on_ready: impl FnOnce(&mut App) + 'static,
    ) -> Option<Arc<PopupShadowNineGrid>> {
        Self::ensure_global(cx);
        let key = spec.key();
        if let Some(hit) = cx.global::<Self>().ready.get(&key) {
            return Some(hit.clone());
        }

        let started_here = cx.global_mut::<Self>().in_flight.insert(key);
        if started_here {
            let task = cx
                .background_executor()
                .spawn(async move { rasterize_nine_grid(spec) });
            cx.spawn(async move |cx| {
                let grid = task.await;
                cx.update(|cx| {
                    if cx.has_global::<Self>() {
                        let cache = cx.global_mut::<Self>();
                        cache.in_flight.remove(&key);
                        if let Some(grid) = grid {
                            cache.ready.insert(key, Arc::new(grid));
                        }
                    }
                    on_ready(cx);
                });
            })
            .detach();
        }
        None
    }
}

struct ShadowPass {
    blur_radius_dip: f32,
    y_offset_dip: f32,
    alpha: f32,
}

fn build_recipe_passes(spec: PopupShadowSpec) -> (Option<ShadowPass>, Option<ShadowPass>) {
    if spec.depth == PopupShadowDepth::Reveal {
        let color = match spec.appearance {
            Appearance::Dark => COMPACT.shadow_dark,
            Appearance::Light => COMPACT.shadow_light,
        };
        let shadow = ShadowPass {
            blur_radius_dip: COMPACT.shadow_blur.into(),
            y_offset_dip: COMPACT.shadow_offset.into(),
            alpha: color.a,
        };
        return (None, Some(shadow));
    }

    // Exact `GetDropShadowRecipe` from `DropShadowRecipe.h:109-153`, plus the
    // +1 DIP blur-radius compensation from `HWCompNodeWinRT.cpp:1695, 1707`.
    let elevation = (spec.depth.translation_z_dip() * 0.5).min(64.0);
    if elevation < 2.0 {
        return (None, None);
    }

    let is_dark = spec.appearance == Appearance::Dark;
    let quantize_alpha = |opacity: f32| f32::from(f32_to_u8_trunc(opacity * 255.0)) / 255.0;

    if elevation <= 16.0 {
        let dir_opacity = if is_dark {
            0.26
        } else {
            ((elevation / 100.0) + 0.06).min(0.14)
        };
        let directional = ShadowPass {
            blur_radius_dip: elevation + 1.0,
            y_offset_dip: elevation * 0.5,
            alpha: quantize_alpha(dir_opacity),
        };
        (None, Some(directional))
    } else {
        let (amb_opacity, dir_opacity) = if is_dark { (0.37, 0.37) } else { (0.15, 0.19) };
        let ambient = ShadowPass {
            blur_radius_dip: elevation / 3.0 + 1.0,
            y_offset_dip: 2.0,
            alpha: quantize_alpha(amb_opacity),
        };
        let directional = ShadowPass {
            blur_radius_dip: elevation + 1.0,
            y_offset_dip: elevation * 0.5,
            alpha: quantize_alpha(dir_opacity),
        };
        (Some(ambient), Some(directional))
    }
}

fn rasterize_nine_grid(spec: PopupShadowSpec) -> Option<PopupShadowNineGrid> {
    let (ambient, directional) = build_recipe_passes(spec);
    if ambient.is_none() && directional.is_none() {
        return None;
    }

    let insets = PopupShadowInsets::for_depth(spec.depth, spec.scale_factor);
    let scale = insets.scale_factor;
    let radius_dip = spec.corner_radius_dip.max(0.0);

    // Exact dummy square size from `HWCompNodeWinRT.cpp:1631-1639`.
    let dummy_dip = (2.0 * radius_dip).round().max(64.0);
    let dummy_px = f32_to_u32_clamped((dummy_dip * scale).round().max(8.0));
    let cr_px = f32_to_u32_clamped((radius_dip * scale).ceil()).min(dummy_px / 2);

    let canvas_w = insets.left_px + dummy_px + insets.right_px;
    let canvas_h = insets.top_px + dummy_px + insets.bottom_px;

    // Caster rounded rect inset by 1 DIP on each side (`HWCompNodeWinRT.cpp:1640-1645`).
    let inset_1dip_px = 1.0 * scale;
    let caster_x0 = insets.left_px as f32 + inset_1dip_px;
    let caster_y0 = insets.top_px as f32 + inset_1dip_px;
    let caster_w = (dummy_px as f32 - 2.0 * inset_1dip_px).max(1.0);
    let caster_h = (dummy_px as f32 - 2.0 * inset_1dip_px).max(1.0);
    let caster_r = radius_dip * scale;

    let caster_mask = rasterize_rounded_rect_mask(
        canvas_w, canvas_h, caster_x0, caster_y0, caster_w, caster_h, caster_r,
    );

    let mut combined = vec![0.0f32; (canvas_w * canvas_h) as usize];
    if let Some(pass) = ambient {
        let blurred = blur_and_shift(&caster_mask, canvas_w, canvas_h, &pass, scale);
        for (dst, src) in combined.iter_mut().zip(blurred) {
            *dst = src * pass.alpha;
        }
    }
    if let Some(pass) = directional {
        let blurred = blur_and_shift(&caster_mask, canvas_w, canvas_h, &pass, scale);
        for (dst, src) in combined.iter_mut().zip(blurred) {
            let a_dir = src * pass.alpha;
            // Porter-Duff SrcOver: directional above ambient.
            *dst = a_dir + *dst * (1.0 - a_dir);
        }
    }

    // Exclude the full content rounded rect so GPUI's topmost shadow layer never
    // tints the WinAppSDK Acrylic/Mica backdrop inside the popup bounds.
    let content_mask = rasterize_rounded_rect_mask(
        canvas_w,
        canvas_h,
        insets.left_px as f32,
        insets.top_px as f32,
        dummy_px as f32,
        dummy_px as f32,
        radius_dip * scale,
    );
    for (alpha, inside) in combined.iter_mut().zip(content_mask) {
        *alpha *= 1.0 - inside;
    }

    // Minimum edge-slice thickness along the stretched axis so every packed D3D11
    // atlas tile has >= 32-byte rows and >= 8 texels, avoiding 1xN sub-box
    // `UpdateSubresource` pitch replication issues in `directx_atlas.rs`.
    const EDGE_STRIP_REPEAT: u32 = 8;

    let cw_left = insets.left_px + cr_px;
    let cw_right = insets.right_px + cr_px;
    let ch_top = insets.top_px + cr_px;
    let ch_bottom = insets.bottom_px + cr_px;
    let mid_x = insets.left_px + dummy_px / 2;
    let mid_y = insets.top_px + dummy_px / 2;

    let bottom_img = repeat_column_bgra(
        &combined,
        canvas_w,
        mid_x,
        canvas_h - insets.bottom_px.max(1),
        insets.bottom_px.max(1),
        EDGE_STRIP_REPEAT,
    )?;
    let right_img = repeat_row_bgra(
        &combined,
        canvas_w,
        canvas_w - insets.right_px.max(1),
        mid_y,
        insets.right_px.max(1),
        EDGE_STRIP_REPEAT,
    )?;

    #[cfg(debug_assertions)]
    {
        let bottom_bytes = bottom_img.as_bytes(0).unwrap_or(&[]);
        let bottom_sz = bottom_img.size(0);
        let stride = usize::try_from(bottom_sz.width.0).unwrap_or(0) * 4;
        let bottom_col_alphas: Vec<u8> = if stride >= 4 {
            bottom_bytes
                .chunks_exact(stride)
                .filter_map(|row| row.get(3).copied())
                .collect()
        } else {
            Vec::new()
        };
        let bottom_first_px = bottom_bytes.get(0..4).unwrap_or(&[]);

        let right_bytes = right_img.as_bytes(0).unwrap_or(&[]);
        let right_sz = right_img.size(0);
        let right_row_bytes = usize::try_from(right_sz.width.0).unwrap_or(0) * 4;
        let right_row_alphas: Vec<u8> = if let Some(prefix) = right_bytes.get(..right_row_bytes) {
            prefix.as_chunks::<4>().0.iter().map(|px| px[3]).collect()
        } else {
            Vec::new()
        };

        log::info!(
            "popup_shadow: cpu slices created (scale={:.2}, radius={:.1}dip, \
             canvas={}x{}, mid_x={}, mid_y={}, bottom={}x{}, first_bgra={:?}, \
             bottom_col_alphas={:?}, right={}x{}, right_row_alphas={:?})",
            scale,
            radius_dip,
            canvas_w,
            canvas_h,
            mid_x,
            mid_y,
            bottom_sz.width.0,
            bottom_sz.height.0,
            bottom_first_px,
            bottom_col_alphas,
            right_sz.width.0,
            right_sz.height.0,
            right_row_alphas,
        );
    }

    Some(PopupShadowNineGrid {
        insets,
        corner_px: cr_px,
        top_left: slice_bgra(&combined, canvas_w, 0, 0, cw_left, ch_top)?,
        top_right: slice_bgra(
            &combined,
            canvas_w,
            canvas_w - cw_right,
            0,
            cw_right,
            ch_top,
        )?,
        bottom_left: slice_bgra(
            &combined,
            canvas_w,
            0,
            canvas_h - ch_bottom,
            cw_left,
            ch_bottom,
        )?,
        bottom_right: slice_bgra(
            &combined,
            canvas_w,
            canvas_w - cw_right,
            canvas_h - ch_bottom,
            cw_right,
            ch_bottom,
        )?,
        top: repeat_column_bgra(
            &combined,
            canvas_w,
            mid_x,
            0,
            insets.top_px.max(1),
            EDGE_STRIP_REPEAT,
        )?,
        bottom: bottom_img,
        left: repeat_row_bgra(
            &combined,
            canvas_w,
            0,
            mid_y,
            insets.left_px.max(1),
            EDGE_STRIP_REPEAT,
        )?,
        right: right_img,
        #[cfg(debug_assertions)]
        debug_layout_logged: Arc::new(AtomicBool::new(false)),
    })
}

fn rasterize_rounded_rect_mask(
    width: u32,
    height: u32,
    x0: f32,
    y0: f32,
    rect_w: f32,
    rect_h: f32,
    radius: f32,
) -> Vec<f32> {
    let cx = x0 + rect_w * 0.5;
    let cy = y0 + rect_h * 0.5;
    let half_w = rect_w * 0.5;
    let half_h = rect_h * 0.5;
    let r = radius.clamp(0.0, half_w.min(half_h));
    let inner_w = half_w - r;
    let inner_h = half_h - r;

    let mut mask = vec![0.0f32; (width * height) as usize];
    for (y, row) in mask.chunks_exact_mut(width as usize).enumerate() {
        let py = y as f32 + 0.5;
        let qy = (py - cy).abs() - inner_h;
        let qy_pos = qy.max(0.0);
        for (x, pixel) in row.iter_mut().enumerate() {
            let px = x as f32 + 0.5;
            let qx = (px - cx).abs() - inner_w;
            let outside = qx.max(0.0).hypot(qy_pos);
            let inside = qx.max(qy).min(0.0);
            let sdf = outside + inside - r;
            *pixel = (0.5 - sdf).clamp(0.0, 1.0);
        }
    }
    mask
}

fn blur_and_shift(src: &[f32], width: u32, height: u32, pass: &ShadowPass, scale: f32) -> Vec<f32> {
    let w = width as usize;
    let h = height as usize;
    // Direct2D / Windows.UI.Composition `DropShadow`: BlurRadius = 3 * sigma.
    let sigma = (pass.blur_radius_dip * scale) / 3.0;
    let kernel = gaussian_kernel(sigma);
    let half = kernel.len() / 2;

    // Horizontal pass.
    let mut horiz = vec![0.0f32; w * h];
    for (dst_row, src_row) in horiz.chunks_exact_mut(w).zip(src.chunks_exact(w)) {
        for (x, dst) in dst_row.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for (ki, &weight) in kernel.iter().enumerate() {
                if let Some(sx) = (x + ki).checked_sub(half)
                    && let Some(&sample) = src_row.get(sx)
                {
                    sum += sample * weight;
                }
            }
            *dst = sum;
        }
    }

    // Vertical pass with fractional Y-offset (`y_offset_dip * scale`, positive = down).
    let y_shift = pass.y_offset_dip * scale;
    let half_i32 = i32::try_from(half).unwrap_or(i32::MAX);
    let mut out = vec![0.0f32; w * h];
    for (y, dst_row) in out.chunks_exact_mut(w).enumerate() {
        let shifted_y = y as f32 - y_shift;
        let base_y = f32_to_i32_floor(shifted_y);
        let frac = shifted_y - base_y as f32;
        for (x, dst) in dst_row.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for (ki, &weight) in kernel.iter().enumerate() {
                let ki_i32 = i32::try_from(ki).unwrap_or(0);
                let sy0 = base_y + (ki_i32 - half_i32);
                let sy1 = sy0 + 1;
                let s0 = usize::try_from(sy0)
                    .ok()
                    .and_then(|row| horiz.get(row * w + x))
                    .copied()
                    .unwrap_or(0.0);
                let s1 = usize::try_from(sy1)
                    .ok()
                    .and_then(|row| horiz.get(row * w + x))
                    .copied()
                    .unwrap_or(0.0);
                sum += (s0 * (1.0 - frac) + s1 * frac) * weight;
            }
            *dst = sum;
        }
    }
    out
}

fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    if sigma <= 0.1 {
        return vec![1.0];
    }
    let radius_u32 = f32_to_u32_clamped((sigma * 3.0).ceil());
    let radius = i32::try_from(radius_u32).unwrap_or(i32::MAX / 2);
    let len = (radius_u32 as usize) * 2 + 1;
    let mut kernel = Vec::with_capacity(len);
    let inv_two_sigma_sq = 1.0 / (2.0 * sigma * sigma);
    let mut sum = 0.0f32;
    for i in -radius..=radius {
        let d = i as f32;
        let v = (-d * d * inv_two_sigma_sq).exp();
        kernel.push(v);
        sum += v;
    }
    let inv_sum = 1.0 / sum;
    for v in &mut kernel {
        *v *= inv_sum;
    }
    kernel
}

fn slice_bgra(
    alpha_map: &[f32],
    stride: u32,
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
) -> Option<Arc<RenderImage>> {
    let w = width.max(1);
    let h = height.max(1);
    let row_bytes = (w as usize) * 4;
    let mut bgra = vec![0u8; row_bytes * (h as usize)];
    for (dy, dst_row) in bgra.chunks_exact_mut(row_bytes).enumerate() {
        let sy = y0 as usize + dy;
        let src_start = sy * stride as usize + x0 as usize;
        if let Some(src_slice) = alpha_map.get(src_start..src_start + w as usize) {
            for (dst_px, &alpha) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(src_slice) {
                // Pure black shadow in premultiplied BGRA: B=0, G=0, R=0, A=a.
                dst_px[3] = f32_to_u8_round(alpha);
            }
        }
    }
    let frame = ImageFrame::from_bgra(w, h, bgra, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

fn repeat_column_bgra(
    alpha_map: &[f32],
    stride: u32,
    x: u32,
    y0: u32,
    height: u32,
    repeat_w: u32,
) -> Option<Arc<RenderImage>> {
    let w = repeat_w.max(4);
    let h = height.max(1);
    let row_bytes = (w as usize) * 4;
    let mut bgra = vec![0u8; row_bytes * (h as usize)];
    for (dy, dst_row) in bgra.chunks_exact_mut(row_bytes).enumerate() {
        let sy = y0 as usize + dy;
        let alpha = alpha_map
            .get(sy * stride as usize + x as usize)
            .copied()
            .unwrap_or(0.0);
        let a = f32_to_u8_round(alpha);
        for dst_px in dst_row.as_chunks_mut::<4>().0 {
            dst_px[3] = a;
        }
    }
    let frame = ImageFrame::from_bgra(w, h, bgra, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

fn repeat_row_bgra(
    alpha_map: &[f32],
    stride: u32,
    x0: u32,
    y: u32,
    width: u32,
    repeat_h: u32,
) -> Option<Arc<RenderImage>> {
    let w = width.max(1);
    let h = repeat_h.max(4);
    let row_bytes = (w as usize) * 4;
    let mut bgra = vec![0u8; row_bytes * (h as usize)];
    let src_start = y as usize * stride as usize + x0 as usize;
    if let Some(src_slice) = alpha_map.get(src_start..src_start + w as usize) {
        for dst_row in bgra.chunks_exact_mut(row_bytes) {
            for (dst_px, &alpha) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(src_slice) {
                dst_px[3] = f32_to_u8_round(alpha);
            }
        }
    }
    let frame = ImageFrame::from_bgra(w, h, bgra, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped non-negative finite DIP/pixel value converted to u32"
)]
fn f32_to_u32_clamped(value: f32) -> u32 {
    value.max(0.0) as u32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped non-negative finite cache-key scalar converted to u16"
)]
fn f32_to_u16_clamped(value: f32) -> u16 {
    value.clamp(0.0, f32::from(u16::MAX)) as u16
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped [0, 255] opacity value truncated to u8 matching DropShadowRecipe.h"
)]
fn f32_to_u8_trunc(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped [0, 1] alpha channel rounded to u8"
)]
fn f32_to_u8_round(alpha: f32) -> u8 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "pixel coordinate floor fits within i32 range"
)]
fn f32_to_i32_floor(value: f32) -> i32 {
    value.floor() as i32
}
