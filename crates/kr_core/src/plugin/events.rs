//! Plugin-visible state invalidation. Payloads never include browser text.

use crate::state::store::Dirty;

/// An allowlisted group of changes. Repeated changes coalesce until delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StateEvent {
    Tabs,
    ActiveTab,
    Spaces,
    Layout,
    Library,
}

/// State event names and corresponding Store flags.
pub const EVENTS: [(&str, StateEvent, Dirty); 5] = [
    ("tabs.changed", StateEvent::Tabs, Dirty::Tabs),
    (
        "tabs.active_changed",
        StateEvent::ActiveTab,
        Dirty::ActiveTab,
    ),
    ("spaces.changed", StateEvent::Spaces, Dirty::Spaces),
    ("layout.changed", StateEvent::Layout, Dirty::Layout),
    ("library.changed", StateEvent::Library, Dirty::Library),
];

/// A coalesced store change or completion of a semantic browser request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiEvent {
    State(StateEvent),
    CommandFinished(&'static str),
}
