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

#[cfg(test)]
mod tests {
    use super::{MAX_DICTIONARY, MAX_MODULE, PLAIN_V1, SEEDED_V1, inflate};
    use miniz_oxide::{deflate::compress_to_vec, mz_adler32_oxide};

    fn plain(data: &[u8]) -> Vec<u8> {
        let compressed = compress_to_vec(data, 9);
        [
            &[PLAIN_V1][..],
            &(data.len() as u32).to_le_bytes(),
            &mz_adler32_oxide(1, data).to_le_bytes(),
            &compressed,
        ]
        .concat()
    }

    #[test]
    fn seeded_stream_requires_the_exact_shared_history() {
        let history = b"\x01a deliberately distinctive history string\x02";
        let raw =
            b"a deliberately distinctive history string!a deliberately distinctive history string!";
        // Raw DEFLATE fixture produced with the given preset dictionary.
        let stream = [35, 90, 165, 34, 241, 42, 1];
        let payload = [
            &[SEEDED_V1][..],
            &(raw.len() as u32).to_le_bytes(),
            &mz_adler32_oxide(1, raw).to_le_bytes(),
            &stream,
        ]
        .concat();
        let (out, offset) = inflate(&payload, history).unwrap();
        assert_eq!(offset, history.len());
        assert_eq!(&out[offset..], raw);
        let mut wrong_history = *history;
        wrong_history[8] ^= 1;
        assert!(inflate(&payload, &wrong_history).is_none());
    }

    #[test]
    fn rejects_incomplete_overlong_wrong_length_and_corrupt_streams() {
        let raw = b"A short independent DEFLATE payload.";
        let encoded = plain(raw);
        let (decoded, offset) = inflate(&encoded, b"ignored for the plain format").unwrap();
        assert_eq!(&decoded[offset..], raw);
        for size in [0, 1, raw.len() + 1, MAX_MODULE + 1] {
            let mut malformed = encoded.clone();
            malformed[1..5].copy_from_slice(&(size as u32).to_le_bytes());
            assert!(inflate(&malformed, &[]).is_none(), "{size}");
        }
        for len in [0, 1, 8, encoded.len() - 1] {
            assert!(inflate(&encoded[..len], &[]).is_none());
        }
        let mut wrong_version = encoded.clone();
        wrong_version[0] = 0xf1;
        assert!(inflate(&wrong_version, &[]).is_none());
        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(inflate(&trailing, &[]).is_none());
        let mut bad_crc = encoded.clone();
        bad_crc[5] ^= 1;
        assert!(inflate(&bad_crc, &[]).is_none());
        let mut seeded = encoded;
        seeded[0] = SEEDED_V1;
        assert!(inflate(&seeded, &[]).is_none());
        assert!(inflate(&seeded, &vec![0; MAX_DICTIONARY + 1]).is_none());
    }
}
