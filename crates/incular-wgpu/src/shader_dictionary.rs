//! The portable built-in shader container (format v1).
//!
//! Tag, little-endian length, Adler-32 of the complete decoded shader, and a
//! raw DEFLATE stream. A seeded stream may refer to the shared dictionary
//! within DEFLATE's normal 32 KiB history window. Each shader is independently
//! decoded into temporary storage, with no persistent initialized state.

use miniz_oxide::{
    inflate::{
        TINFLStatus,
        core::{
            DecompressorOxide, decompress, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        },
    },
    mz_adler32_oxide,
};

pub(super) const PLAIN_V1: u8 = 0x10;
pub(super) const SEEDED_V1: u8 = 0x11;
pub(super) const MAX_DICTIONARY: usize = 32 * 1024;
pub(super) const MAX_MODULE: usize = 1024 * 1024;

pub(super) fn inflate(payload: &[u8], dictionary: &[u8]) -> Option<(Vec<u8>, usize)> {
    let (&tag, payload) = payload.split_first()?;
    let (size, payload) = payload.split_first_chunk::<4>()?;
    let (checksum, stream) = payload.split_first_chunk::<4>()?;
    let size = u32::from_le_bytes(*size) as usize;
    if size == 0 || size > MAX_MODULE {
        return None;
    }
    let history = match tag {
        PLAIN_V1 => &[][..],
        SEEDED_V1 if !dictionary.is_empty() && dictionary.len() <= MAX_DICTIONARY => dictionary,
        _ => return None,
    };
    let offset = history.len();
    let mut output = vec![0; offset.checked_add(size)?];
    output[..offset].copy_from_slice(history);
    // miniz's nonwrapping output API explicitly accepts prior decoded
    // history in out[..out_pos]. The generated stream starts at an aligned
    // block boundary and can refer back only into this initialized prefix.
    let (status, read, written) = decompress(
        &mut DecompressorOxide::new(),
        stream,
        &mut output,
        offset,
        TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    (status == TINFLStatus::Done
        && read == stream.len()
        && written == size
        && mz_adler32_oxide(1, &output[offset..]) == u32::from_le_bytes(*checksum))
    .then_some((output, offset))
}
