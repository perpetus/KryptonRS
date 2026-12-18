//! Stable ABI identities for shell instances on the browser's UI thread.

use std::{
    collections::{HashMap, hash_map::Entry},
    ffi::c_void,
    mem::ManuallyDrop,
    num::NonZeroUsize,
    ptr,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_SHELL: AtomicUsize = AtomicUsize::new(1);

/// An opaque handle is an identity, never an address that the module dereferences.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct ShellId(NonZeroUsize);

impl ShellId {
    pub(super) fn from_opaque(handle: *mut c_void) -> Option<Self> {
        NonZeroUsize::new(handle.addr()).map(Self)
    }

    pub(super) const fn as_opaque(self) -> *mut c_void {
        ptr::without_provenance_mut(self.0.get())
    }

    pub(super) const fn value(self) -> usize {
        self.0.get()
    }
}

pub(super) struct ShellRegistry<T> {
    // Explicit removal drives native teardown on the UI thread. TLS destruction
    // must not drop a window or its composition resources.
    entries: HashMap<ShellId, Option<ManuallyDrop<Rc<T>>>>,
}

impl<T> ShellRegistry<T> {
    pub(super) fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub(super) fn reserve(&mut self) -> Option<ShellId> {
        let next = NEXT_SHELL
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .ok()?;
        let id = ShellId(NonZeroUsize::new(next)?);
        self.entries.insert(id, None);
        Some(id)
    }

    pub(super) fn publish(&mut self, id: ShellId, instance: Rc<T>) -> Result<(), Rc<T>> {
        match self.entries.entry(id) {
            Entry::Occupied(mut entry) if entry.get().is_none() => {
                entry.insert(Some(ManuallyDrop::new(instance)));
                Ok(())
            }
            Entry::Occupied(_) | Entry::Vacant(_) => Err(instance),
        }
    }

    pub(super) fn get(&self, id: ShellId) -> Option<Rc<T>> {
        let instance = self.entries.get(&id)?.as_ref()?;
        Some(Rc::clone(instance))
    }

    pub(super) fn cancel(&mut self, id: ShellId) {
        if let Entry::Occupied(entry) = self.entries.entry(id)
            && entry.get().is_none()
        {
            entry.remove();
        }
    }

    pub(super) fn remove(&mut self, id: ShellId) -> Option<Rc<T>> {
        self.entries.remove(&id)?.map(ManuallyDrop::into_inner)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
