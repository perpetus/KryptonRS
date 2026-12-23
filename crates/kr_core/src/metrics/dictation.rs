//! How recognised speech drives the dictation light
//! (`dictation.voiceGlow` in `design/tokens.json`).

/// Level of a pulse that heard nothing new.
pub const PULSE_FLOOR: f32 = 0.55;
/// Level each newly heard UTF-16 unit adds.
pub const PULSE_PER_CHARACTER: f32 = 0.05;
