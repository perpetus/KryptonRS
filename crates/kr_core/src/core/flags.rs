use std::marker::PhantomData;
use std::ops::{BitAnd, BitOr, BitOrAssign};

pub trait Flag: Copy + Eq {
    fn bits(self) -> u32;
}

/// Stores flags of one enum type. Raw masks can retain bits from newer browser versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags<E: Flag> {
    bits: u32,
    kind: PhantomData<E>,
}

impl<E: Flag> Flags<E> {
    pub const EMPTY: Self = Self::from_bits(0);

    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self {
            bits,
            kind: PhantomData,
        }
    }

    #[must_use]
    pub const fn bits(self) -> u32 {
        self.bits
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }

    #[must_use]
    pub fn has(self, flag: E) -> bool {
        self.bits & flag.bits() != 0
    }

    #[must_use]
    pub const fn has_any(self, other: Self) -> bool {
        self.bits & other.bits != 0
    }

    pub fn set(&mut self, flag: E, enabled: bool) {
        if enabled {
            self.bits |= flag.bits();
        } else {
            self.bits &= !flag.bits();
        }
    }
}

impl<E: Flag> Default for Flags<E> {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<E: Flag> From<E> for Flags<E> {
    fn from(flag: E) -> Self {
        Self::from_bits(flag.bits())
    }
}

impl<E: Flag> BitOr for Flags<E> {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self::from_bits(self.bits | other.bits)
    }
}

impl<E: Flag> BitOrAssign for Flags<E> {
    fn bitor_assign(&mut self, other: Self) {
        self.bits |= other.bits;
    }
}

impl<E: Flag> BitAnd for Flags<E> {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        Self::from_bits(self.bits & other.bits)
    }
}
