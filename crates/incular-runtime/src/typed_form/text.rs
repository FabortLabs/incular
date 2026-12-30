//! Values that are edited as text.

use std::{
    num::{ParseFloatError, ParseIntError},
    str::FromStr,
};

/// A field value that a text field edits. `E` is the form's error type.
///
/// Text and numbers have it. A number needs `E: From<ParseIntError>` or
/// `From<ParseFloatError>`, which says what is wrong with "12a". An `Option`
/// is `None` while the text is blank. Decimals take a point in every language,
/// and neither "nan" nor "inf". Implement it for a type of your own to keep
/// only values that parse, such as an `Email`.
#[diagnostic::on_unimplemented(
    message = "a text field cannot edit `{Self}` with the form error `{E}`",
    note = "numbers need an error type of your own that says what is wrong with \"12a\": give the \
            struct `#[form(error = Problem)]`, and `Problem` an `impl From<ParseIntError>` or, \
            for decimals, `From<ParseFloatError>`",
    note = "other types need an `impl TextValue<{E}> for {Self}`"
)]
pub trait TextValue<E>: Sized {
    /// Reads what was typed.
    ///
    /// # Errors
    ///
    /// The error to show while the text is not a value.
    fn from_text(text: &str) -> Result<Self, E>;

    /// The text to show for a value that was not typed.
    fn to_text(&self) -> String;
}

impl<E> TextValue<E> for String {
    fn from_text(text: &str) -> Result<Self, E> {
        Ok(text.to_owned())
    }

    fn to_text(&self) -> String {
        self.clone()
    }
}

impl<E, T: TextValue<E>> TextValue<E> for Option<T> {
    fn from_text(text: &str) -> Result<Self, E> {
        if text.trim().is_empty() {
            Ok(None)
        } else {
            T::from_text(text).map(Some)
        }
    }

    fn to_text(&self) -> String {
        self.as_ref().map(T::to_text).unwrap_or_default()
    }
}

fn parse_integer<T: FromStr>(text: &str) -> Result<T, T::Err> {
    text.trim().parse()
}

fn parse_decimal<T: FromStr>(text: &str) -> Result<T, T::Err> {
    let text = text.trim();
    // `parse` takes "nan" and "inf", and makes infinity of "1e999".
    let is_finite = text.parse().is_ok_and(f64::is_finite);
    if is_finite { text } else { "?" }.parse()
}

macro_rules! numbers {
    ($error:ty, $parse:expr; $($number:ty),*) => {$(
        #[diagnostic::do_not_recommend]
        impl<E: From<$error>> TextValue<E> for $number {
            fn from_text(text: &str) -> Result<Self, E> {
                $parse(text).map_err(E::from)
            }

            fn to_text(&self) -> String {
                self.to_string()
            }
        }
    )*};
}

numbers!(ParseIntError, parse_integer; i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);
numbers!(ParseFloatError, parse_decimal; f32, f64);
