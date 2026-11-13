//! Bounds-checked big-endian reading. Every read of font data goes through here, so that a
//! damaged font gives an error and never a panic.

use crate::Error;

/// A view of font data whose reads are checked against its length.
#[derive(Clone, Copy)]
pub struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn u8(&self, off: usize) -> Result<u8, Error> {
        self.0.get(off).copied().ok_or(Error::Truncated)
    }

    pub fn u16(&self, off: usize) -> Result<u16, Error> {
        match self.0.get(off..off.wrapping_add(2)) {
            Some(b) => Ok(u16::from_be_bytes([b[0], b[1]])),
            None => Err(Error::Truncated),
        }
    }

    pub fn i16(&self, off: usize) -> Result<i16, Error> {
        self.u16(off).map(|v| v as i16)
    }

    pub fn u32(&self, off: usize) -> Result<u32, Error> {
        match self.0.get(off..off.wrapping_add(4)) {
            Some(b) => Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]])),
            None => Err(Error::Truncated),
        }
    }

    /// The bytes from `off` to the end.
    pub fn from(&self, off: usize) -> Result<Bytes<'a>, Error> {
        self.0.get(off..).map(Bytes).ok_or(Error::Truncated)
    }

    /// `len` bytes from `off`.
    pub fn sub(&self, off: usize, len: usize) -> Result<Bytes<'a>, Error> {
        let end = off.checked_add(len).ok_or(Error::Truncated)?;
        self.0.get(off..end).map(Bytes).ok_or(Error::Truncated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_refuses() {
        let b = Bytes(&[0x12, 0x34, 0x56, 0x78, 0xFF]);
        assert_eq!(b.u8(4), Ok(0xFF));
        assert_eq!(b.u16(0), Ok(0x1234));
        assert_eq!(b.i16(3), Ok(0x78FFu16 as i16));
        assert_eq!(b.u32(0), Ok(0x1234_5678));
        assert_eq!(b.u32(2), Err(Error::Truncated));
        assert_eq!(b.u16(usize::MAX), Err(Error::Truncated));
        assert_eq!(b.sub(1, 2).map(|s| s.len()), Ok(2));
        assert!(b.sub(1, usize::MAX).is_err());
        assert!(b.from(6).is_err());
        assert_eq!(b.from(5).map(|s| s.is_empty()), Ok(true));
    }
}
