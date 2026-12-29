//! Identity and visibility bookkeeping for registered chrome and popup surfaces.

use std::{
    collections::HashMap,
    rc::{Rc, Weak},
};

use kr_shell::FlyoutLightDismiss;

use super::{InputState, SurfaceKind};
use crate::platform::WindowKey;

pub(crate) struct FlyoutTarget {
    pub(crate) order: u64,
    pub(crate) target: FlyoutLightDismiss,
}

pub(crate) struct Surface {
    pub(crate) owner: Weak<InputState>,
    pub(crate) kind: SurfaceKind,
    pub(crate) visible: bool,
    /// A popup that stays open while the user works elsewhere. It counts as
    /// visible only while it has the keyboard, so that it doesn't hold back
    /// reveals, previews or typing in the page.
    pub(crate) rests: bool,
    pub(crate) boost_serial: Option<u32>,
    pub(crate) flyout: Option<FlyoutTarget>,
    pub(crate) identity: Rc<()>,
}

#[derive(Default)]
pub(crate) struct SurfaceRegistry {
    entries: HashMap<WindowKey, Surface>,
}

impl SurfaceRegistry {
    pub(crate) fn contains_key(&self, key: WindowKey) -> bool {
        self.entries.contains_key(&key)
    }

    pub(crate) fn get(&self, key: WindowKey) -> Option<&Surface> {
        self.entries.get(&key)
    }

    pub(crate) fn get_mut(&mut self, key: WindowKey) -> Option<&mut Surface> {
        self.entries.get_mut(&key)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&WindowKey, &Surface)> {
        self.entries.iter()
    }

    pub(crate) fn register(
        &mut self,
        key: WindowKey,
        owner: &Rc<InputState>,
        kind: SurfaceKind,
        visible: bool,
        identity: &Rc<()>,
    ) {
        self.entries.insert(
            key,
            Surface {
                owner: Rc::downgrade(owner),
                kind,
                visible,
                rests: false,
                boost_serial: None,
                flyout: None,
                identity: Rc::clone(identity),
            },
        );
    }

    /// A stale registration may not remove the surface that replaced it.
    pub(crate) fn remove(&mut self, key: WindowKey, identity: Option<&Rc<()>>) -> Option<Surface> {
        if let Some(identity) = identity
            && !self
                .get(key)
                .is_some_and(|surface| Rc::ptr_eq(identity, &surface.identity))
        {
            return None;
        }
        self.entries.remove(&key)
    }

    pub(crate) fn rests(&self, key: WindowKey) -> bool {
        self.get(key).is_some_and(|surface| surface.rests)
    }

    pub(crate) fn set_rests(&mut self, key: WindowKey, rests: bool) {
        if let Some(surface) = self.get_mut(key) {
            surface.rests = rests;
        }
    }

    /// Reports only open/close transitions on retained grabbing popups.
    pub(crate) fn set_popup_visible(&mut self, key: WindowKey, visible: bool) -> bool {
        let Some(surface) = self.get_mut(key) else {
            return false;
        };
        if surface.kind != SurfaceKind::GrabbingPopup || surface.visible == visible {
            return false;
        }
        surface.visible = visible;
        true
    }
}
