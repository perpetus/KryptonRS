use crate::core::flags::{Flag, Flags};

/// Identifies the current owner of keyboard focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusOwner {
    #[default]
    Page,
    PointerChrome,
    KeyboardChrome,
    Text,
    Transient,
}

/// A surface that owns focus until its close completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FocusSurface {
    Menu = 1 << 0,
    Search = 1 << 1,
    Editor = 1 << 2,
    Library = 1 << 3,
    Modal = 1 << 4,
    Flyout = 1 << 5,
    GlancePrompt = 1 << 6,
    SidebarReveal = 1 << 7,
    ToolbarReveal = 1 << 8,
    DownloadDrag = 1 << 9,
}

impl Flag for FocusSurface {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Tracks input ownership. Native notifications observe this state.
#[derive(Debug)]
pub struct FocusOwnership {
    owner: FocusOwner,
    surfaces: Flags<FocusSurface>,
    generation: u64,
    surface_generation: u64,
    active: bool,
}

impl Default for FocusOwnership {
    fn default() -> Self {
        Self {
            owner: FocusOwner::Page,
            surfaces: Flags::EMPTY,
            generation: 0,
            surface_generation: 0,
            active: true,
        }
    }
}

impl FocusOwnership {
    /// Records a new input interaction and invalidates older focus returns.
    pub fn enter(&mut self, owner: FocusOwner) {
        self.owner = owner;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Records a surface opening or completing its close.
    pub fn set_surface(&mut self, surface: FocusSurface, open: bool) {
        if self.surfaces.has(surface) == open {
            return;
        }
        self.surfaces.set(surface, open);
        self.generation = self.generation.wrapping_add(1);
        if open {
            self.surface_generation = self.surface_generation.wrapping_add(1);
        }
    }

    /// Records a change in window activation.
    pub fn set_active(&mut self, active: bool) {
        if self.active != active {
            self.active = active;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Transient surfaces take precedence while any of them remain open.
    #[must_use]
    pub const fn owner(&self) -> FocusOwner {
        if self.surfaces.is_empty() {
            self.owner
        } else {
            FocusOwner::Transient
        }
    }

    /// Captures the current interaction for a deferred focus return.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the generation that advances when a surface opens.
    #[must_use]
    pub const fn surface_generation(&self) -> u64 {
        self.surface_generation
    }

    /// Checks whether this interaction can still give focus back to the page.
    #[must_use]
    pub const fn can_return(&self, generation: u64) -> bool {
        self.active
            && generation == self.generation
            && self.surfaces.is_empty()
            && matches!(self.owner, FocusOwner::Page | FocusOwner::PointerChrome)
    }
}
