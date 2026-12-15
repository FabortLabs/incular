//! Build-time parsed, backend-independent built-in shaders.
//!
//! The producer and consumer share Cargo's resolved Naga version. These bytes
//! are embedded in this binary, never loaded from application or external data.
//! WGPU still validates the decoded module and compiles it for the selected GPU.
//! The straight-alpha presentation shader unpremultiplies the retained scene
//! exactly once for native surfaces requiring postmultiplied RGB.

#[path = "shader_payload.rs"]
mod shader_payload;

include!(concat!(env!("OUT_DIR"), "/built_in_shaders.rs"));

pub(crate) fn decode(bytes: &'static [u8]) -> wgpu::ShaderSource<'static> {
    wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(decode_module(bytes)))
}

pub(crate) fn decode_module(bytes: &[u8]) -> naga::Module {
    let raw = shader_payload::inflate(bytes);
    postcard::from_bytes(&raw).expect("build-validated embedded Naga module")
}
