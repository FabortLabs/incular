use std::{fmt, str::FromStr};

/// The number of a service or a characteristic.
///
/// ```
/// use incular_bluetooth::Uuid;
///
/// const HEART_RATE: Uuid = Uuid::short(0x180D);
/// const UART: Uuid = Uuid::from_u128(0x6E400001_B5A3_F393_E0A9_E50E24DCCA9E);
///
/// assert_eq!(HEART_RATE.to_string(), "0000180d-0000-1000-8000-00805f9b34fb");
/// assert_eq!("6e400001-b5a3-f393-e0a9-e50e24dcca9e".parse(), Ok(UART));
/// assert_eq!("180D".parse(), Ok(HEART_RATE));
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(u128);

/// What the short numbers of the Bluetooth standard are added to.
const BASE: u128 = 0x00000000_0000_1000_8000_00805F9B34FB;

impl Uuid {
    /// One of the numbers of the Bluetooth standard, of 16 or 32 bits.
    #[must_use]
    pub const fn short(number: u32) -> Self {
        Self(BASE | (number as u128) << 96)
    }

    #[must_use]
    pub const fn from_u128(number: u128) -> Self {
        Self(number)
    }

    #[must_use]
    pub const fn as_u128(self) -> u128 {
        self.0
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let number = self.0;
        write!(
            formatter,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            number >> 96,
            number >> 80 & 0xFFFF,
            number >> 64 & 0xFFFF,
            number >> 48 & 0xFFFF,
            number & 0xFFFF_FFFF_FFFF,
        )
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// The text is not a [`Uuid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a UUID: expected 4, 8 or 32 hexadecimal digits")]
pub struct ParseUuidError;

impl FromStr for Uuid {
    type Err = ParseUuidError;

    /// Reads the long form, and the short one of 4 or 8 digits.
    fn from_str(text: &str) -> Result<Self, ParseUuidError> {
        let mut number = 0;
        let mut digits = 0;
        for character in text.chars() {
            if character == '-' && matches!(digits, 8 | 12 | 16 | 20) {
                continue;
            }
            let digit = character.to_digit(16).ok_or(ParseUuidError)?;
            digits += 1;
            if digits > 32 {
                return Err(ParseUuidError);
            }
            number = number << 4 | u128::from(digit);
        }
        match digits {
            4 | 8 => Ok(Self(BASE | number << 96)),
            32 => Ok(Self(number)),
            _ => Err(ParseUuidError),
        }
    }
}
