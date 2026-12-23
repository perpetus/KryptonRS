//! Writes only the caller-declared prefixes of multi-page output records.

use std::{mem::size_of, ptr};

use crate::abi_input::records;

pub(super) struct Output<T> {
    data: *mut T,
    len: usize,
}

impl<T> Output<T> {
    /// The caller owns a writable, size-prefixed ABI allocation until return.
    pub(super) unsafe fn new(data: *mut T, minimum: usize) -> Option<Self> {
        if data.is_null() {
            return None;
        }
        // SAFETY: Every output record starts with a readable size word.
        let len = unsafe { data.cast::<usize>().read_unaligned() };
        (len >= minimum).then_some(Self { data, len })
    }

    pub(super) fn write_field<F: Copy>(&self, offset: usize, value: F, _: fn(&T) -> &F) {
        if offset.saturating_add(size_of::<F>()) <= self.len {
            let field = self.data.cast::<u8>().wrapping_add(offset).cast::<F>();
            // SAFETY: The generated field selects the type and offset, and the
            // caller's prefix covers the whole field.
            unsafe { field.write_unaligned(value) };
        }
    }

    pub(super) fn write(self, value: &T) {
        let prefix = size_of::<usize>();
        let count = self.len.min(size_of::<T>()).saturating_sub(prefix);
        let source = ptr::from_ref(value).cast::<u8>().wrapping_add(prefix);
        let dest = self.data.cast::<u8>().wrapping_add(prefix);
        // SAFETY: The caller has writable storage for count bytes after its
        // size word. The local source and the caller's output do not overlap.
        unsafe { ptr::copy_nonoverlapping(source, dest, count) };
    }
}

macro_rules! put {
    ($out:expr, $ty:ty, $field:ident, $value:expr) => {
        $out.write_field(std::mem::offset_of!($ty, $field), $value, |row| &row.$field)
    };
}
pub(super) use put;

pub(super) struct Rows<T, const N: usize> {
    entries: [Option<Output<T>>; N],
}

impl<T, const N: usize> Rows<T, N> {
    /// The caller supplies disjoint writable elements whose byte stride is
    /// independent of the size reported in each element.
    pub(super) unsafe fn new(
        data: *mut T,
        count: usize,
        stride: usize,
        minimum: usize,
    ) -> Option<Self> {
        if count > N {
            return None;
        }
        // SAFETY: The caller-provided storage is also readable. Validate all
        // row prefixes, stride and extent before writing any rows.
        let rows = unsafe { records(data, count, stride, minimum) }?;
        let mut entries = [const { None }; N];
        for (index, (slot, row)) in entries.iter_mut().zip(rows).enumerate() {
            let row = row?;
            // SAFETY: Offset zero is the validated size word on every row.
            let len = unsafe { row.get::<usize>(0) }?;
            let data = data.cast::<u8>().wrapping_add(index * stride).cast::<T>();
            *slot = Some(Output { data, len });
        }
        Some(Self { entries })
    }

    pub(super) fn write(self, values: impl IntoIterator<Item = T>) {
        for (entry, value) in self.entries.into_iter().flatten().zip(values) {
            entry.write(&value);
        }
    }
}
