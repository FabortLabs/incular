//! Read the bounded, independently compressed built-in shader payloads.

pub(super) fn inflate(bytes: &[u8]) -> Vec<u8> {
    let (size, deflate) = bytes
        .split_first_chunk::<4>()
        .expect("built-in shader header");
    let size = u32::from_le_bytes(*size) as usize;
    let mut raw = vec![0; size];
    let written = miniz_oxide::inflate::decompress_slice_iter_to_slice(
        &mut raw,
        [deflate].into_iter(),
        false,
        false,
    )
    .expect("build-validated shader compression");
    assert_eq!(written, size, "build-validated shader size");
    raw
}
