//! Animated SVG sprite-strip icons with off-thread rasterization, pre-rendered
//! Gaussian glow, and step-boundary-only waking (ported from `sprite_icon.cpp`).
//!
//! Unlike KryptonUI's compositor-driven `Vector3KeyFrameAnimation`
//! (`sprite_icon.cpp:265-309`), GPUI has no independent compositor translation
//! animation, so each frame step invalidates only this isolated [`SpriteIcon`]
//! entity (recorded under "Blocked or differs" in `docs/ui-port-ledger.md`).
//! Wakes are scheduled strictly at step boundaries — never on every vsync —
//! with zero CPU use at rest.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Corners, DevicePixels, Entity, Global, ImageFrame, IntoElement, Pixels,
    Render, RenderImage, Rgba, Size, StyleRefinement, SvgRenderer, SvgSize, Task, WeakEntity,
    Window, canvas, point, px, size,
};

use crate::assets::library_sprite_svg;
use crate::color::rgba_to_u8;
use crate::tokens::library::{LIBRARY, MEDIA_CONTROLS};

/// Standard frame count for Library tab/button sprite strips
/// (`KryptonUI/tools/gen_sprites.py:268`).
const STANDARD_FRAMES: usize = 36;
/// Frame count for the Boost indicator sprite (`gen_sprites.py:268`).
const BOOST_INDICATOR_FRAMES: usize = 90;

/// Animated sprite strip assets under `assets/icons/library/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sprite {
    Library,
    Media,
    Downloads,
    Boosts,
    Spaces,
    Routing,
    History,
    BoostIndicator,
    PlaybackNotes,
}

impl Sprite {
    /// Embedded SVG stem in `assets/icons/library/<stem>.svg`.
    #[must_use]
    pub const fn asset_stem(self) -> &'static str {
        match self {
            Self::Library => "library-sprite",
            Self::Media => "library-media-sprite",
            Self::Downloads => "library-downloads-sprite",
            Self::Boosts => "library-boosts-sprite",
            Self::Spaces => "library-spaces-sprite",
            Self::Routing => "library-space-routing-sprite",
            Self::History => "library-history-sprite",
            Self::BoostIndicator => "boost-indicator",
            Self::PlaybackNotes => "playback-notes",
        }
    }

    /// Number of horizontal frames in this sprite strip (`sprite_icon.cpp:57-60`).
    #[must_use]
    pub const fn frame_count(self) -> usize {
        match self {
            Self::BoostIndicator => BOOST_INDICATOR_FRAMES,
            Self::PlaybackNotes => MEDIA_CONTROLS.note_frames,
            Self::Library
            | Self::Media
            | Self::Downloads
            | Self::Boosts
            | Self::Spaces
            | Self::Routing
            | Self::History => STANDARD_FRAMES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SpriteStripKey {
    sprite: Sprite,
    stroke: [u8; 4],
    fill: [u8; 4],
    glow: bool,
    frame_px: u32,
}

/// Process-wide cache of off-thread rasterized sprite strips.
#[derive(Default)]
pub struct SpriteStripCache {
    ready: HashMap<SpriteStripKey, Arc<RenderImage>>,
    premultiplied: HashMap<gpui::ImageId, Arc<[u8]>>,
    /// Strips on their way, with every icon that waits for one: windows that
    /// open together ask for the same strip.
    in_flight: HashMap<SpriteStripKey, Vec<WeakEntity<SpriteIcon>>>,
}

impl Global for SpriteStripCache {}

impl SpriteStripCache {
    fn get_or_request(
        key: SpriteStripKey,
        size_dip: f32,
        scale: f32,
        cx: &mut App,
        icon: Option<WeakEntity<SpriteIcon>>,
    ) -> Option<Arc<RenderImage>> {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        if let Some(image) = cx.global::<Self>().ready.get(&key) {
            return Some(image.clone());
        }
        let cache = cx.global_mut::<Self>();
        let started = cache.in_flight.contains_key(&key);
        let waiting = cache.in_flight.entry(key).or_default();
        if let Some(icon) = icon
            && !waiting.contains(&icon)
        {
            waiting.push(icon);
        }
        if started {
            return None;
        }

        let renderer = cx.svg_renderer();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let rendered = bg
                .spawn(async move {
                    let image = rasterize_strip(&renderer, key, size_dip, scale)?;
                    let bgra = (key.sprite == Sprite::PlaybackNotes
                        && crate::composition_layer::system_composition_enabled())
                    .then(|| premultiplied_strip(&image))
                    .flatten();
                    Some((image, bgra))
                })
                .await;
            cx.update(|cx| {
                let cache = cx.global_mut::<Self>();
                let waiting = cache.in_flight.remove(&key).unwrap_or_default();
                if let Some((image, bgra)) = rendered {
                    if let Some(bgra) = bgra {
                        cache.premultiplied.insert(image.id, bgra);
                    }
                    cache.ready.insert(key, image);
                    for icon in waiting {
                        drop(icon.update(cx, |_, cx| cx.notify()));
                    }
                }
            });
        })
        .detach();
        None
    }
}

fn premultiplied_strip(image: &RenderImage) -> Option<Arc<[u8]>> {
    let bytes = image.as_bytes(0)?;
    let mut data = bytes.to_vec();
    let (pixels, []) = data.as_chunks_mut::<4>() else {
        return None;
    };
    for [blue, green, red, alpha] in pixels {
        let alpha = u16::from(*alpha);
        for channel in [blue, green, red] {
            *channel = u8::try_from((u16::from(*channel) * alpha + 127) / 255).ok()?;
        }
    }
    Some(data.into())
}

#[derive(Clone, Copy, Debug)]
struct ActiveStepRun {
    from: usize,
    to: usize,
    end: usize,
    started: Instant,
    duration: Duration,
    repeat: bool,
}

impl ActiveStepRun {
    fn frame_at(&self, now: Instant) -> (usize, bool) {
        let elapsed = now.saturating_duration_since(self.started);
        if !self.repeat && elapsed >= self.duration {
            return (self.end, true);
        }
        let duration_secs = self.duration.as_secs_f64();
        if duration_secs <= 0.0 {
            return (self.end, !self.repeat);
        }
        let count = self.to.abs_diff(self.from) + 1;
        let cycle_secs = if self.repeat {
            elapsed.as_secs_f64() % duration_secs
        } else {
            elapsed.as_secs_f64()
        };
        let progress = (cycle_secs / duration_secs).clamp(0.0, 1.0);
        // Exact `steps(count, jump-none)` semantics (`sprite_icon.cpp:242-246`).
        let index = f64_to_usize_clamped((progress * u32_to_f64(count)).floor()).min(count - 1);
        let frame = if self.to >= self.from {
            self.from + index
        } else {
            self.from.saturating_sub(index)
        };
        (frame, false)
    }

    fn delay_to_next_boundary(&self, now: Instant) -> Duration {
        let elapsed = now.saturating_duration_since(self.started);
        let duration_secs = self.duration.as_secs_f64();
        if duration_secs <= 0.0 {
            return Duration::ZERO;
        }
        let count = self.to.abs_diff(self.from) + 1;
        let step_secs = duration_secs / u32_to_f64(count);
        let cycle_secs = if self.repeat {
            elapsed.as_secs_f64() % duration_secs
        } else {
            elapsed.as_secs_f64().min(duration_secs)
        };
        let current_step = f64_to_usize_clamped((cycle_secs / step_secs).floor());
        let next_secs = if !self.repeat && current_step + 1 >= count {
            duration_secs
        } else {
            u32_to_f64(current_step + 1) * step_secs
        };
        let remaining = (next_secs - cycle_secs).max(0.001);
        Duration::from_secs_f64(remaining)
    }
}

/// Isolated GPUI view entity for an animated sprite-strip icon
/// (`sprite_icon.hpp` / `sprite_icon.cpp`).
pub struct SpriteIcon {
    sprite: Sprite,
    size: Pixels,
    stroke: Rgba,
    fill: Rgba,
    glow: bool,
    frame: usize,
    run: Option<ActiveStepRun>,
    step_task: Option<Task<()>>,
    last_image: Option<Arc<RenderImage>>,
}

impl SpriteIcon {
    /// Creates a new sprite icon starting on frame `0` at `size` DIPs.
    #[must_use]
    pub fn new(sprite: Sprite, size: Pixels) -> Self {
        Self {
            sprite,
            size,
            stroke: Rgba::default(),
            fill: Rgba::default(),
            glow: false,
            frame: 0,
            run: None,
            step_task: None,
            last_image: None,
        }
    }

    /// Places the icon at `size`, the one it was made with, so a playing
    /// sprite redraws itself and not the bar around it.
    pub fn placed(icon: Entity<Self>, size: Pixels) -> impl IntoElement {
        icon.cached(StyleRefinement::default().flex_none().size(size))
    }

    /// Updates theme stroke, fill, and dark-mode Library glow flags
    /// (`SpriteIcon::SetColors`, `sprite_icon.cpp:88-100`).
    pub fn set_colors(&mut self, stroke: Rgba, fill: Rgba, glow: bool, cx: &mut Context<Self>) {
        let glow = glow && self.sprite == Sprite::Library;
        if self.stroke == stroke && self.fill == fill && self.glow == glow {
            return;
        }
        self.stroke = stroke;
        self.fill = fill;
        self.glow = glow;
        cx.notify();
    }

    /// Stops any active animation and jumps to `frame`
    /// (`SpriteIcon::ShowFrame`, `sprite_icon.cpp:226-234`).
    pub fn show_frame(&mut self, frame: usize, cx: &mut Context<Self>) {
        let clamped = frame.min(self.sprite.frame_count().saturating_sub(1));
        let changed = self.frame != clamped || self.run.is_some();
        self.run = None;
        self.step_task = None;
        self.frame = clamped;
        if changed {
            cx.notify();
        }
    }

    /// Returns the currently visible frame, accounting for elapsed animation
    /// time for hover reversal (`SpriteIcon::CurrentFrame`, `sprite_icon.cpp:236-247`).
    #[must_use]
    pub fn current_frame(&self) -> usize {
        match self.run {
            Some(run) => run.frame_at(Instant::now()).0,
            None => self.frame,
        }
    }

    /// Plays from the current frame to `frame` with proportionally scaled
    /// duration (`SpriteIcon::PlayTo`, `sprite_icon.cpp:249-254`).
    pub fn play_to(&mut self, frame: usize, full_duration_ms: f32, cx: &mut Context<Self>) {
        let current = self.current_frame();
        let max_frame = self.sprite.frame_count().saturating_sub(1).max(1);
        let target = frame.min(max_frame);
        let duration = full_duration_ms * (target.abs_diff(current) as f32) / (max_frame as f32);
        self.play(current, target, duration, true, false, cx);
    }

    /// Starts or stops continuous looping across the full strip
    /// (`SpriteIcon::Loop`, `sprite_icon.cpp:259-264`).
    pub fn set_loop(&mut self, running: bool, duration_ms: f32, cx: &mut Context<Self>) {
        let is_looping = self.run.is_some_and(|run| run.repeat);
        if running == is_looping {
            return;
        }
        let last = self.sprite.frame_count().saturating_sub(1);
        if running {
            self.play(0, last, duration_ms, false, true, cx);
        } else {
            self.show_frame(0, cx);
        }
    }

    /// Plays a discrete stepped sequence across `[from..=to]`
    /// (`SpriteIcon::Play`, `sprite_icon.cpp:265-309`).
    pub fn play(
        &mut self,
        from: usize,
        to: usize,
        duration_ms: f32,
        hold: bool,
        repeat: bool,
        cx: &mut Context<Self>,
    ) {
        let max_frame = self.sprite.frame_count().saturating_sub(1);
        let from = from.min(max_frame);
        let to = to.min(max_frame);
        let end = if hold { to } else { 0 };
        if from == to || duration_ms <= 0.0 {
            self.show_frame(end, cx);
            return;
        }

        let duration = Duration::from_millis(f32_to_u64_clamped(duration_ms.max(1.0)));
        let run = ActiveStepRun {
            from,
            to,
            end,
            started: Instant::now(),
            duration,
            repeat,
        };
        self.frame = from;
        self.run = Some(run);
        self.schedule_next_step(cx);
        cx.notify();
    }

    fn schedule_next_step(&mut self, cx: &Context<Self>) {
        let Some(run) = self.run else {
            self.step_task = None;
            return;
        };
        let delay = run.delay_to_next_boundary(Instant::now());
        self.step_task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |this, cx| {
                this.advance_step(cx);
            }));
        }));
    }

    fn advance_step(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.run else {
            self.step_task = None;
            return;
        };
        let (next_frame, finished) = run.frame_at(Instant::now());
        let changed = self.frame != next_frame;
        self.frame = next_frame;
        if finished {
            self.run = None;
            self.step_task = None;
        } else {
            self.schedule_next_step(cx);
        }
        if changed || finished {
            cx.notify();
        }
    }
}

impl Render for SpriteIcon {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let size_dip: f32 = self.size.into();
        let frame_px = f32_to_u32_clamped((size_dip * scale).round().max(1.0));
        let key = SpriteStripKey {
            sprite: self.sprite,
            stroke: rgba_to_u8(self.stroke),
            fill: rgba_to_u8(self.fill),
            glow: self.glow,
            frame_px,
        };

        let icon = Some(cx.weak_entity());
        if let Some(ready) = SpriteStripCache::get_or_request(key, size_dip, scale, cx, icon) {
            self.last_image = Some(ready);
        }

        paint_sprite_frame(
            self.last_image.clone(),
            self.frame,
            self.sprite.frame_count(),
            self.size,
        )
    }
}

/// Draws one externally timed frame from the shared sprite-strip cache.
/// The caller owns the motion clock and frame requests.
pub fn sampled_sprite_frame(
    sprite: Sprite,
    tile: Pixels,
    fill: Rgba,
    frame: usize,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let image = sprite_strip_image(sprite, tile, fill, window, cx);
    paint_sprite_frame(image, frame, sprite.frame_count(), tile)
}

/// Requests the existing off-thread raster of a sprite's whole strip.
#[must_use]
fn sprite_strip_image(
    sprite: Sprite,
    tile: Pixels,
    fill: Rgba,
    window: &Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let scale = window.scale_factor();
    let size_dip = f32::from(tile);
    let key = SpriteStripKey {
        sprite,
        stroke: [0; 4],
        fill: rgba_to_u8(fill),
        glow: false,
        frame_px: f32_to_u32_clamped((size_dip * scale).round().max(1.0)),
    };
    // A sampled sprite requests frames for as long as it is visible.
    SpriteStripCache::get_or_request(key, size_dip, scale, cx, None)
}

/// Returns the shared playback strip ready for a compositor upload.
#[must_use]
pub fn playback_sprite_sheet(
    tile: Pixels,
    fill: Rgba,
    window: &Window,
    cx: &mut App,
) -> Option<crate::compositor_sprite::SpriteSheet> {
    let image = sprite_strip_image(Sprite::PlaybackNotes, tile, fill, window, cx)?;
    let bgra = cx
        .global::<SpriteStripCache>()
        .premultiplied
        .get(&image.id)?
        .clone();
    Some(crate::compositor_sprite::SpriteSheet { image, bgra })
}

fn paint_sprite_frame(
    image: Option<Arc<RenderImage>>,
    frame: usize,
    frames: usize,
    tile: Pixels,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let Some(image) = image else {
                return;
            };
            let strip_origin = point(
                bounds.origin.x - px((frame as f32) * f32::from(tile)),
                bounds.origin.y,
            );
            let strip_size = size(px((frames as f32) * f32::from(tile)), tile);
            let strip_bounds = Bounds::new(strip_origin, strip_size);
            if let Err(error) =
                window.paint_image(bounds, strip_bounds, Corners::default(), image, 0, false)
            {
                log::warn!("sprite_icon: paint_image failed: {error:?}");
            }
        },
    )
    .flex_none()
    .size(tile)
}

fn rasterize_strip(
    renderer: &SvgRenderer,
    key: SpriteStripKey,
    size_dip: f32,
    scale: f32,
) -> Option<Arc<RenderImage>> {
    let raw = library_sprite_svg(key.sprite.asset_stem())?;
    let frames = key.sprite.frame_count();
    let frame_px_i32 = i32::try_from(key.frame_px).ok()?;
    let strip_w_u32 = key.frame_px.checked_mul(u32::try_from(frames).ok()?)?;
    let strip_w_i32 = i32::try_from(strip_w_u32).ok()?;
    let target = Size::new(DevicePixels(strip_w_i32), DevicePixels(frame_px_i32));

    let main_svg = substitute_sprite_colors(raw, key.stroke, key.fill, false);
    let parsed_main = renderer.parse_svg(main_svg.as_bytes()).ok()?;
    let main_image = renderer
        .render_parsed(&parsed_main, SvgSize::ExactSize(target))
        .ok()?;

    if !key.glow || key.sprite != Sprite::Library {
        return Some(main_image);
    }

    // Pre-render the dark-mode Library white glow once off-thread:
    // `BlurRadius = button_glow_blur * size / 18.0`, sigma = BlurRadius / 3.0
    // (`sprite_icon.cpp:201-206`).
    let glow_svg = build_library_glow_svg(raw);
    let parsed_glow = renderer.parse_svg(glow_svg.as_bytes()).ok()?;
    let glow_image = renderer
        .render_parsed(&parsed_glow, SvgSize::ExactSize(target))
        .ok()?;

    let main_bytes = main_image.as_bytes(0)?;
    let glow_bytes = glow_image.as_bytes(0)?;
    let blur_dip =
        f32::from(LIBRARY.button_glow_blur) * (size_dip / f32::from(LIBRARY.button_sprite_size));
    let sigma_px = (blur_dip * scale) / 3.0;
    let glow_rgba = rgba_to_u8(LIBRARY.button_glow_color);

    let composite = composite_blurred_glow_behind(
        main_bytes,
        glow_bytes,
        strip_w_u32,
        key.frame_px,
        frames,
        sigma_px,
        glow_rgba,
    );
    let frame = ImageFrame::from_bgra(strip_w_u32, key.frame_px, composite, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

fn hex_rgb([r, g, b, _]: [u8; 4]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn substitute_sprite_colors(raw: &str, stroke: [u8; 4], fill: [u8; 4], keep_glow: bool) -> String {
    let fill_color = if fill[3] > 0 {
        hex_rgb(fill)
    } else {
        "none".to_owned()
    };
    let fill_opacity = format!("{:.3}", f32::from(fill[3]) / 255.0);
    let stroke_color = hex_rgb(stroke);

    let replaced = raw
        .replace("\"context-fill-opacity\"", &format!("\"{fill_opacity}\""))
        .replace("\"context-fill\"", &format!("\"{fill_color}\""))
        .replace("\"context-stroke\"", &format!("\"{stroke_color}\""));

    if keep_glow {
        return replaced;
    }

    // Suppress CSS `@media` glow rules inside `library-sprite.svg` for the
    // sharp main pass; dark-mode glow is blurred and composited separately.
    replace_style_block(
        &replaced,
        ".zen-library-glow-bg, .zen-library-glow-element { fill: none !important; stroke: none !important; } \
         .zen-library-glow-rays { stroke: none !important; fill: none !important; }",
    )
}

fn build_library_glow_svg(raw: &str) -> String {
    // Make non-glow shapes transparent and glow elements pure white so the
    // rasterized alpha channel is the exact `kLibraryGlowSprite` mask.
    let no_context = raw
        .replace("\"context-fill-opacity\"", "\"1\"")
        .replace("\"context-fill\"", "\"none\"")
        .replace("\"context-stroke\"", "\"none\"");
    replace_style_block(
        &no_context,
        ".zen-library-star, .zen-library-circle, .zen-library-triangle, .zen-library-box { fill: none !important; stroke: none !important; } \
         .zen-library-glow-bg, .zen-library-glow-element { fill: #FFFFFF !important; stroke: none !important; } \
         .zen-library-glow-rays { stroke: #FFFFFF !important; fill: none !important; }",
    )
}

fn replace_style_block(svg: &str, replacement_css: &str) -> String {
    let Some(start) = svg.find("<style>") else {
        return svg.to_owned();
    };
    let Some(end_rel) = svg.get(start..).and_then(|s| s.find("</style>")) else {
        return svg.to_owned();
    };
    let end = start + end_rel + "</style>".len();
    let mut out = String::with_capacity(svg.len());
    if let Some(head) = svg.get(..start) {
        out.push_str(head);
    }
    out.push_str("<style>");
    out.push_str(replacement_css);
    out.push_str("</style>");
    if let Some(tail) = svg.get(end..) {
        out.push_str(tail);
    }
    out
}

fn composite_blurred_glow_behind(
    main_bgra: &[u8],
    glow_bgra: &[u8],
    strip_w: u32,
    frame_h: u32,
    frames: usize,
    sigma_px: f32,
    glow_rgba: [u8; 4],
) -> Vec<u8> {
    let w = strip_w as usize;
    let h = frame_h as usize;
    let frame_w = w / frames.max(1);
    let mut alpha = vec![0.0_f32; w * h];
    for (dst, px_bytes) in alpha.iter_mut().zip(glow_bgra.as_chunks::<4>().0) {
        *dst = f32::from(px_bytes[3]) / 255.0;
    }

    let blurred = separable_gaussian_per_frame(&alpha, w, h, frame_w, sigma_px);
    let [gr, gg, gb, ga] = glow_rgba;
    let glow_a_scale = f32::from(ga) / 255.0;
    let mut out = vec![0_u8; w * h * 4];
    for ((dst, src), &blur_a) in out
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(main_bgra.as_chunks::<4>().0)
        .zip(blurred.iter())
    {
        // SvgRenderer and ImageFrame use straight alpha. Weight both colors
        // for source-over, then convert the blended color back to straight alpha.
        let sa = f32::from(src[3]) / 255.0;
        let glow_weight = (blur_a * glow_a_scale).clamp(0.0, 1.0) * (1.0 - sa);
        let alpha = sa + glow_weight;
        if alpha > 0.0 {
            let channel_scale = 255.0 * alpha;
            dst[0] =
                unit_to_u8((f32::from(src[0]) * sa + f32::from(gb) * glow_weight) / channel_scale);
            dst[1] =
                unit_to_u8((f32::from(src[1]) * sa + f32::from(gg) * glow_weight) / channel_scale);
            dst[2] =
                unit_to_u8((f32::from(src[2]) * sa + f32::from(gr) * glow_weight) / channel_scale);
            dst[3] = unit_to_u8(alpha);
        }
    }
    out
}

fn separable_gaussian_per_frame(
    src: &[f32],
    width: usize,
    height: usize,
    frame_w: usize,
    sigma: f32,
) -> Vec<f32> {
    if sigma <= 0.05 || frame_w == 0 {
        return src.to_vec();
    }
    let radius = f32_to_usize_clamped((sigma * 3.0).ceil()).max(1);
    let mut kernel = Vec::with_capacity(radius * 2 + 1);
    let inv_2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut sum = 0.0_f32;
    for i in 0..=(radius * 2) {
        let d = (i as f32) - (radius as f32);
        let w = (-d * d * inv_2s2).exp();
        kernel.push(w);
        sum += w;
    }
    for w in &mut kernel {
        *w /= sum;
    }

    // Horizontal pass clamped within each individual frame cell so neighboring
    // frames in the strip never bleed into one another.
    let mut horiz = vec![0.0_f32; width * height];
    for y in 0..height {
        let row_off = y * width;
        for x in 0..width {
            let cell_start = (x / frame_w) * frame_w;
            let cell_end = (cell_start + frame_w).min(width);
            let mut acc = 0.0_f32;
            for (k_idx, &kw) in kernel.iter().enumerate() {
                if let Some(sx) = (x + k_idx).checked_sub(radius)
                    && sx >= cell_start
                    && sx < cell_end
                    && let Some(&v) = src.get(row_off + sx)
                {
                    acc += v * kw;
                }
            }
            if let Some(slot) = horiz.get_mut(row_off + x) {
                *slot = acc;
            }
        }
    }

    // Vertical pass.
    let mut out = vec![0.0_f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut acc = 0.0_f32;
            for (k_idx, &kw) in kernel.iter().enumerate() {
                if let Some(sy) = (y + k_idx).checked_sub(radius)
                    && sy < height
                    && let Some(&v) = horiz.get(sy * width + x)
                {
                    acc += v * kw;
                }
            }
            if let Some(slot) = out.get_mut(y * width + x) {
                *slot = acc;
            }
        }
    }
    out
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped positive pixel dimension fits in u32"
)]
fn f32_to_u32_clamped(v: f32) -> u32 {
    v.clamp(0.0, u32::MAX as f32) as u32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped positive blur radius fits in usize"
)]
fn f32_to_usize_clamped(v: f32) -> usize {
    v.max(0.0) as usize
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped positive animation duration in ms fits in u64"
)]
fn f32_to_u64_clamped(v: f32) -> u64 {
    v.max(1.0) as u64
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped non-negative frame step fits in usize"
)]
fn f64_to_usize_clamped(v: f64) -> usize {
    v.max(0.0) as usize
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "unit colour channel scaled to [0, 255] fits in u8"
)]
fn unit_to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn u32_to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}
