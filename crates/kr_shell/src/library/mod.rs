//! The Library: a panel over the sidebar with media, downloads, Boosts,
//! Spaces, history and routing.

mod boost_row;
pub(crate) mod colors;
mod confirmation;
mod filters;
mod footer;
mod list;
mod media;
mod media_pulse;
pub(crate) mod motion;
mod panel;
mod rail;
mod route_form;
mod route_row;
mod row;
mod search;
mod space_card;
mod spaces;

pub(crate) use media_pulse::PulseSurfaces;
pub(crate) use panel::LibraryPanel;
pub(crate) use row::visit_time;
