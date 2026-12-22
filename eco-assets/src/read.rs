//! Little-endian values at a place in a file; None past its end.

use crate::mrb::Name;

pub(crate) fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    array(bytes, at).map(u16::from_le_bytes)
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    array(bytes, at).map(u32::from_le_bytes)
}

pub(crate) fn floats<const N: usize>(bytes: &[u8], at: usize) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for (i, f) in out.iter_mut().enumerate() {
        *f = f32::from_bits(u32_at(bytes, at + i * 4)?);
    }
    Some(out)
}

/// The text from `at` up to its NUL.
pub(crate) fn text(bytes: &[u8], at: usize) -> Option<Name> {
    let rest = bytes.get(at..)?;
    Some(rest[..rest.iter().position(|&b| b == 0)?].to_vec())
}
