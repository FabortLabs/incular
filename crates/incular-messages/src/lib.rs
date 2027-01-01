#![doc = include_str!("../README.md")]

mod key;
mod pattern;
mod signature;

pub use key::method_name;
pub use pattern::{Cases, Kind, Part, Parts, PatternError, plain_text, swallowed_argument};
pub use signature::{
    Argument, Mismatch, Signature, integer_plurals, missing_ordinals, missing_plurals, ordinals,
};
