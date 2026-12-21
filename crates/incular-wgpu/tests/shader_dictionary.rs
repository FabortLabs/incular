#[path = "../src/shader_dictionary.rs"]
mod dictionary;

use dictionary::{MAX_DICTIONARY, MAX_MODULE, PLAIN_V1, SEEDED_V1, inflate};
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
