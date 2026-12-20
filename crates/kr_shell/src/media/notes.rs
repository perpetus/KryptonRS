//! Playback sprite on the front media card (`media_stack.cpp:282–372`).

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{AnyElement, App, IntoElement, Rgba, Window, div, px};
use kr_core::core::ids::MediaId;
use kr_ui::{
    ActiveTheme as _, Sprite,
    compositor_sprite::SpriteTimeline,
    sprite_icon::sampled_sprite_frame,
    tokens::{library::MEDIA_CONTROLS, motion::CubicBezier},
};

const FADE: CubicBezier = CubicBezier::new(0.25, 0.1, 0.25, 1.0);

#[derive(Clone, Copy)]
struct Playback {
    phase_start: Instant,
    fade_start: Instant,
    from: f32,
    playing: bool,
}

impl Playback {
    fn opacity(self, now: Instant, duration: Duration) -> f32 {
        let fraction = if duration.is_zero() {
            1.0
        } else {
            (now.duration_since(self.fade_start).as_secs_f32() / duration.as_secs_f32()).min(1.0)
        };
        let to = if self.playing { 1.0 } else { 0.0 };
        self.from + (to - self.from) * FADE.evaluate(fraction)
    }
}

pub(super) fn playback_notes(
    id: MediaId,
    playing: bool,
    ink: Rgba,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if !cx.theme().animations_enabled(cx) {
        return None;
    }
    let state = window.use_keyed_state(("playback-notes", id.get()), cx, |_, _| {
        Cell::<Option<Playback>>::new(None)
    });
    let t = MEDIA_CONTROLS;
    let duration = cx.theme().duration(t.note_fade_ms);
    let now = Instant::now();
    let playback = match state.read(cx).get() {
        Some(current) if current.playing != playing => Playback {
            phase_start: if playing { now } else { current.phase_start },
            fade_start: now,
            from: current.opacity(now, duration),
            playing,
        },
        Some(current) => current,
        None if playing => Playback {
            phase_start: now,
            fade_start: now,
            from: 0.0,
            playing,
        },
        None => return None,
    };
    if !playing && now.duration_since(playback.fade_start) >= duration {
        state.read(cx).set(None);
        return None;
    }
    state.read(cx).set(Some(playback));
    // The strip has 90 discrete frames in a 3-second loop.
    let cycle = Duration::from_secs_f32(t.note_loop_ms / 1000.0);
    let retained = super::native_notes::prepare(
        id,
        t.button_size,
        ink,
        SpriteTimeline {
            started: playback.phase_start,
            period: cycle,
            fade_started: playback.fade_start,
            from: playback.from,
            playing,
            fade: duration,
        },
        window,
        cx,
    );
    let overlay = div()
        .absolute()
        .left(px(1.0) + t.card_padding_inline)
        .bottom(px(1.0) + t.card_padding_block - t.button_size * t.note_top_fraction)
        .size(t.button_size);
    let active = retained.as_ref().is_some_and(|retained| retained.active);
    let overlay = overlay.children(retained.map(|retained| retained.element));
    if active {
        return Some(overlay.into_any_element());
    }
    window.request_animation_frame();
    let tick = now.duration_since(playback.phase_start).as_nanos() % cycle.as_nanos();
    let frame = usize::try_from(tick * t.note_frames as u128 / cycle.as_nanos()).ok()?;
    Some(
        overlay
            .opacity(playback.opacity(now, duration))
            .child(sampled_sprite_frame(
                Sprite::PlaybackNotes,
                t.button_size,
                ink,
                frame,
                window,
                cx,
            ))
            .into_any_element(),
    )
}
