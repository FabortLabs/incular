//! Build-time parsed, backend-independent built-in shaders.
//!
//! The producer and consumer share Cargo's resolved Naga version. These bytes
//! are embedded in this binary, never loaded from application or external data.
//! WGPU still validates the decoded module and compiles it for the selected GPU.
//! The straight-alpha presentation shader unpremultiplies the retained scene
//! exactly once for native surfaces requiring postmultiplied RGB.

include!(concat!(env!("OUT_DIR"), "/built_in_shaders.rs"));

pub(crate) fn decode(bytes: &'static [u8]) -> wgpu::ShaderSource<'static> {
    wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(decode_module(bytes)))
}

pub(crate) fn decode_module(bytes: &[u8]) -> naga::Module {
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
    postcard::from_bytes(&raw).expect("build-validated embedded Naga module")
}
