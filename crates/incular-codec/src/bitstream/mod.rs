//! Reads as much of a compressed picture as it takes to set up a decoder: where
//! a viewer can start, how large the pictures are, and how H.264 and H.265 are
//! packed.

mod bits;
mod nal;
mod sequence;

pub(crate) use nal::{Headers, Unpacker, headers};
#[allow(unused_imports, reason = "only some systems need them")]
pub(crate) use nal::{is_parameter_set, units};
pub(crate) use sequence::{Sequence, sequence};
