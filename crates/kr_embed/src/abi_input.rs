//! Reads call-scoped, size-prefixed fields at the C ABI.

#![expect(
    unsafe_code,
    reason = "ABI records, strings and arrays enter as raw pointers"
)]

use std::{marker::PhantomData, mem::size_of, slice, str};

use kr_abi_types::{KrRect, KrStr};
use kr_core::core::geometry::Rect;
use kr_core::core::result::{ErrorCode, Result};

/// The Rust equivalent of checking a field or slot against the reported prefix.
pub(super) struct Record<'call, T> {
    data: *const u8,
    len: usize,
    _borrow: PhantomData<&'call T>,
}

impl<T> Record<'_, T> {
    /// The caller supplies at least the size prefix and keeps the reported bytes
    /// readable for the lifetime of this record.
    pub(super) unsafe fn new(data: *const T) -> Option<Self> {
        if data.is_null() {
            return None;
        }
        let data = data.cast::<u8>();
        // SAFETY: The caller supplies the size prefix. It need not be aligned.
        let len = unsafe { data.cast::<usize>().read_unaligned() };
        (len >= size_of::<usize>()).then_some(Self {
            data,
            len,
            _borrow: PhantomData,
        })
    }

    /// Reads a field only if the caller supplied all of its bytes.
    ///
    /// The offset and type must describe a field of the corresponding C record.
    pub(super) unsafe fn get<F: Copy>(&self, offset: usize) -> Option<F> {
        if offset.checked_add(size_of::<F>())? > self.len {
            return None;
        }
        let field = self.data.wrapping_add(offset).cast::<F>();
        // SAFETY: The field's type and offset come from the ABI declaration.
        // The checked record size covers the complete field.
        Some(unsafe { field.read_unaligned() })
    }
}

/// Reads a field using its type and offset from the generated C declaration.
macro_rules! field {
    ($record:expr, $type:ty, $field:ident) => {{
        fn read_field<T: Copy>(
            record: &$crate::abi_input::Record<'_, $type>,
            _: fn(&$type) -> &T,
        ) -> Option<T> {
            // SAFETY: The generated field selects both the offset and its type.
            unsafe { record.get::<T>(std::mem::offset_of!($type, $field)) }
        }
        read_field(&$record, |record| &record.$field)
    }};
}
pub(super) use field;

/// Copies a string whose descriptor and UTF-8 bytes are owned by the caller.
pub(super) unsafe fn owned(value: KrStr) -> Option<String> {
    // SAFETY: The caller keeps the descriptor's bytes alive for the copy.
    unsafe { text(value) }.map(str::to_owned)
}

/// Reads each row's reported size independently from its array stride.
///
/// The caller keeps the entire array allocation readable for the call.
pub(super) unsafe fn records<'call, T: 'call>(
    data: *const T,
    count: usize,
    stride: usize,
    minimum: usize,
) -> Option<impl Iterator<Item = Option<Record<'call, T>>>> {
    if count != 0
        && (data.is_null()
            || stride < minimum
            || stride < size_of::<usize>()
            || count.checked_mul(stride)? > isize::MAX.unsigned_abs())
    {
        return None;
    }
    let data = data.cast::<u8>();
    Some((0..count).map(move |index| {
        let start = data.wrapping_add(index * stride).cast::<T>();
        // SAFETY: Each row's size prefix fits within the validated array extent.
        let record = unsafe { Record::new(start) }?;
        (record.len >= minimum && record.len <= stride).then_some(record)
    }))
}

/// Reads a fixed-stride array of string descriptors.
///
/// The caller keeps the descriptor array and all string bytes readable.
pub(super) unsafe fn strings(data: *const KrStr, count: usize) -> Option<Vec<String>> {
    let len = count.checked_mul(size_of::<KrStr>())?;
    // SAFETY: The caller owns the descriptor array for the duration of conversion.
    let bytes = unsafe { bytes(data.cast(), len) }?;
    let (rows, _) = bytes.as_chunks::<{ size_of::<KrStr>() }>();
    rows.iter()
        .map(|row| {
            // SAFETY: Each chunk contains one initialized KrStr descriptor.
            let value = unsafe { row.as_ptr().cast::<KrStr>().read_unaligned() };
            // SAFETY: The caller also owns the referenced string bytes.
            unsafe { text(value) }.map(str::to_owned)
        })
        .collect()
}

/// The caller owns the bytes and keeps them readable for the returned borrow.
pub(super) unsafe fn bytes<'call>(data: *const u8, len: usize) -> Option<&'call [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if data.is_null() || len > isize::MAX.unsigned_abs() {
        return None;
    }
    // SAFETY: The caller supplies one readable allocation for this extent.
    Some(unsafe { slice::from_raw_parts(data, len) })
}

/// Reads the specified UTF-8 bytes. A NUL byte has no special meaning.
///
/// The caller keeps the allocation readable for the returned borrow.
pub(super) unsafe fn text<'call>(value: KrStr) -> Option<&'call str> {
    // SAFETY: The KrStr storage remains readable until the caller returns.
    str::from_utf8(unsafe { bytes(value.data.cast(), value.size) }?).ok()
}

pub(super) fn rect(value: KrRect) -> Option<Rect> {
    let KrRect {
        x,
        y,
        width,
        height,
    } = value;
    [x, y, width, height]
        .into_iter()
        .all(f32::is_finite)
        .then_some(Rect {
            x,
            y,
            width,
            height,
        })
}

pub(super) fn variant<T: Copy>(value: u32, ordered: &[T]) -> Option<T> {
    ordered.get(usize::try_from(value).ok()?).copied()
}

pub(super) fn status<T>(result: Result<T>) -> kr_abi_types::KrResult {
    use kr_abi_types::{
        KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM, KrResult_KR_ERR_UNSUPPORTED,
        KrResult_KR_ERR_VERSION, KrResult_KR_OK,
    };
    match result {
        Ok(_) => KrResult_KR_OK,
        Err(error) => match error.code {
            ErrorCode::InvalidArgument | ErrorCode::NotFound => KrResult_KR_ERR_INVALID_ARGUMENT,
            ErrorCode::Unsupported => KrResult_KR_ERR_UNSUPPORTED,
            ErrorCode::VersionMismatch => KrResult_KR_ERR_VERSION,
            ErrorCode::Platform => KrResult_KR_ERR_PLATFORM,
        },
    }
}
