//! DX12 pipeline stages compiled to DXIL at build time (`dxil.rs`), passed
//! straight to the driver so DX12 windows never wait for a shader compiler.

use super::bind_layouts::ResourceSet;
use std::borrow::Cow;

/// One pipeline's precompiled stages, found by the shader, resources and
/// entry points its contract names.
pub(crate) struct Precompiled {
    /// `shader.vertex.fragment`, naming the build's HLSL and DXIL files.
    #[allow(dead_code, reason = "only the HLSL check reads it")]
    pub(crate) pipeline: &'static str,
    pub(crate) shader: &'static [u8],
    pub(crate) resources: ResourceSet,
    pub(crate) vertex: &'static str,
    pub(crate) fragment: &'static str,
    pub(crate) vertex_dxil: &'static [u8],
    pub(crate) fragment_dxil: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/dx12_shaders.rs"));

/// The device feature precompiled stages need, when `adapter` is DX12 and
/// this build has them.
pub(crate) fn required_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let usable = !PRECOMPILED.is_empty()
        && adapter.get_info().backend == wgpu::Backend::Dx12
        && adapter
            .features()
            .contains(wgpu::Features::PASSTHROUGH_SHADERS);
    if usable {
        wgpu::Features::PASSTHROUGH_SHADERS
    } else {
        wgpu::Features::empty()
    }
}

/// The vertex and fragment modules of a precompiled pipeline, or `None` to
/// compile `shader` through wgpu as usual.
pub(crate) fn modules(
    device: &wgpu::Device,
    shader: &[u8],
    resources: ResourceSet,
    vertex: &str,
    fragment: &str,
) -> Option<(wgpu::ShaderModule, wgpu::ShaderModule)> {
    if !device
        .features()
        .contains(wgpu::Features::PASSTHROUGH_SHADERS)
    {
        return None;
    }
    let found = PRECOMPILED.iter().find(|entry| {
        entry.resources == resources
            && entry.vertex == vertex
            && entry.fragment == fragment
            && entry.shader == shader
    });
    debug_assert!(
        found.is_some(),
        "no precompiled DX12 stages for {vertex}/{fragment} with {resources:?}: update `SHADERS` in dxil.rs"
    );
    let found = found?;
    let module = |entry: &str, dxil: &'static [u8]| {
        let entry_points = [wgpu::PassthroughShaderEntryPoint {
            name: Cow::Owned(entry.to_owned()),
            workgroup_size: (0, 0, 0),
        }];
        // SAFETY: the build compiled `dxil` from the HLSL wgpu itself writes
        // for this pipeline's layout (checked by the `dx12_shaders` test),
        // so its registers, signature and entry point match what wgpu binds.
        unsafe {
            device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
                label: Some(entry),
                entry_points: Cow::Owned(entry_points.to_vec()),
                dxil: Some(Cow::Borrowed(dxil)),
                ..Default::default()
            })
        }
    };
    Some((
        module(vertex, found.vertex_dxil),
        module(fragment, found.fragment_dxil),
    ))
}
