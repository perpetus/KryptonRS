//! The latest warnings, which lead up to a problem.

use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
};

use super::text;

const KEPT: usize = 20;

static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Remembers a warning in the wording a report may use. A repeated one counts once.
pub(crate) fn remember(message: &str) {
    let message = text::public(message);
    let mut recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
    if recent.back() == Some(&message) {
        return;
    }
    if recent.len() == KEPT {
        recent.pop_front();
    }
    recent.push_back(message);
}

/// One warning per line, oldest first. Empty while another thread adds one.
pub(super) fn recent() -> String {
    let mut lines = String::new();
    if let Ok(recent) = RECENT.try_lock() {
        for warning in recent.iter() {
            if !lines.is_empty() {
                lines.push('\n');
            }
            lines.push_str(warning);
        }
    }
    lines
}
