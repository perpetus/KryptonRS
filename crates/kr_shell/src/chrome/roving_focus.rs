//! One Tab stop for a whole list. The arrow keys move inside it.

use gpui::{App, FocusHandle, Window};

/// Where a key moves the focused item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RovingStep {
    /// By this many items, stopping at the ends.
    By(isize),
    /// To the first item.
    First,
    /// To the last item.
    Last,
}

impl RovingStep {
    /// The step for a key in a list that runs from top to bottom.
    pub(crate) fn vertical(key: &str) -> Option<Self> {
        Self::along(key, "up", "down")
    }

    /// The step for a key in a list that runs from left to right.
    pub(crate) fn horizontal(key: &str) -> Option<Self> {
        Self::along(key, "left", "right")
    }

    /// The step for a key in rows of `columns` items.
    pub(crate) fn grid(key: &str, columns: usize) -> Option<Self> {
        let row = isize::try_from(columns.max(1)).unwrap_or(1);
        match key {
            "up" => Some(Self::By(-row)),
            "down" => Some(Self::By(row)),
            _ => Self::horizontal(key),
        }
    }

    fn along(key: &str, back: &str, forward: &str) -> Option<Self> {
        match key {
            "home" => Some(Self::First),
            "end" => Some(Self::Last),
            _ if key == back => Some(Self::By(-1)),
            _ if key == forward => Some(Self::By(1)),
            _ => None,
        }
    }
}

/// Which item of a list has the list's one focus handle.
pub(crate) struct RovingFocus<K> {
    handle: FocusHandle,
    current: Option<K>,
}

impl<K: Copy + PartialEq> RovingFocus<K> {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            handle: cx.focus_handle(),
            current: None,
        }
    }

    pub(crate) const fn handle(&self) -> &FocusHandle {
        &self.handle
    }

    pub(crate) fn is_focused(&self, window: &Window) -> bool {
        self.handle.is_focused(window)
    }

    /// The item that Tab reaches: the one focused last while it has the
    /// keyboard, else `active`, else the first of `items`.
    pub(crate) fn stop(
        &self,
        mut items: impl Iterator<Item = K> + Clone,
        active: Option<K>,
        window: &Window,
    ) -> Option<K> {
        let kept = self.current.filter(|_| self.is_focused(window));
        kept.into_iter()
            .chain(active)
            .find(|wanted| items.clone().any(|item| item == *wanted))
            .or_else(|| items.next())
    }

    /// Moves focus to `item`.
    pub(crate) fn focus(&mut self, item: K, window: &mut Window, cx: &mut App) {
        self.current = Some(item);
        self.handle.focus(window, cx);
    }

    /// Moves from `from` through `items` and returns the item it lands on.
    pub(crate) fn step(&mut self, items: &[K], from: Option<K>, step: RovingStep) -> Option<K> {
        let last = items.len().checked_sub(1)?;
        let at = from
            .and_then(|from| items.iter().position(|item| *item == from))
            .unwrap_or(0);
        let to = match step {
            RovingStep::By(by) => match at.checked_add_signed(by) {
                Some(to) if to <= last => to,
                Some(_) | None => at,
            },
            RovingStep::First => 0,
            RovingStep::Last => last,
        };
        self.current = items.get(to).copied();
        self.current
    }
}
