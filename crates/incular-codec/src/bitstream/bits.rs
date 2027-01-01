//! Single bits of a header.

use std::borrow::Cow;

/// Every read past the end answers `None`.
#[derive(Clone)]
pub(super) struct Bits<'a> {
    bytes: Cow<'a, [u8]>,
    place: usize,
}

impl<'a> Bits<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes: Cow::Borrowed(bytes),
            place: 0,
        }
    }

    /// The bits of a NAL unit, without the bytes that keep start codes out of
    /// it.
    pub(super) fn of_nal(unit: &[u8]) -> Self {
        let mut bytes = Vec::with_capacity(unit.len());
        let mut zeros = 0;
        for &byte in unit {
            if zeros >= 2 && byte == 3 {
                zeros = 0;
                continue;
            }
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            bytes.push(byte);
        }
        Self {
            bytes: Cow::Owned(bytes),
            place: 0,
        }
    }

    pub(super) fn bit(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.place / 8)?;
        let bit = byte >> (7 - self.place % 8) & 1;
        self.place += 1;
        Some(bit == 1)
    }

    /// At most 32 bits, the highest first.
    pub(super) fn number(&mut self, bits: u32) -> Option<u32> {
        let mut number = 0;
        for _ in 0..bits {
            number = number << 1 | u32::from(self.bit()?);
        }
        Some(number)
    }

    pub(super) fn byte(&mut self) -> Option<u8> {
        self.number(8).map(|number| number as u8)
    }

    pub(super) fn skip(&mut self, bits: usize) {
        self.place += bits;
    }

    /// An Exp-Golomb number, `ue(v)`.
    pub(super) fn golomb(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.bit()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.number(zeros)?)
    }

    /// A signed one, `se(v)`.
    pub(super) fn signed_golomb(&mut self) -> Option<i32> {
        let number = i64::from(self.golomb()?);
        let half = (number + 1) / 2;
        i32::try_from(if number % 2 == 0 { -half } else { half }).ok()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/bits.rs"]
mod tests;
