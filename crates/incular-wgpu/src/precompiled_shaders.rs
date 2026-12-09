//! Pipeline stages compiled at build time, passed straight to the driver so
//! windows never wait for a shader compiler: DXIL on DX12 (`dxil.rs`) and
//! Metal libraries on Apple platforms (`metallib.rs`).

use super::bind_layouts::ResourceSet;
use std::borrow::Cow;

/// One pipeline's precompiled stages, found by the shader, resources and
/// entry points its contract names.
pub(crate) struct Precompiled {
    /// `shader.vertex.fragment`, naming the build's source and code files.
    #[allow(dead_code, reason = "only the source checks read it")]
    pub(crate) pipeline: &'static str,
    pub(crate) shader: &'static [u8],
    pub(crate) resources: ResourceSet,
    pub(crate) vertex: &'static str,
    pub(crate) fragment: &'static str,
    pub(crate) vertex_code: &'static [u8],
    pub(crate) fragment_code: &'static [u8],
}

#[cfg(windows)]
include!(concat!(env!("OUT_DIR"), "/dx12_shaders.rs"));
#[cfg(target_vendor = "apple")]
include!(concat!(env!("OUT_DIR"), "/metal_shaders.rs"));

/// The backend this build precompiles for.
const BACKEND: wgpu::Backend = if cfg!(windows) {
    wgpu::Backend::Dx12
} else {
    wgpu::Backend::Metal
};

/// The device feature precompiled stages need, when `adapter` runs the
/// backend this build has them for.
pub(crate) fn required_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let usable = !PRECOMPILED.is_empty()
        && adapter.get_info().backend == BACKEND
        && runs_precompiled_code()
        && adapter
            .features()
            .contains(wgpu::Features::PASSTHROUGH_SHADERS);
    if usable {
        wgpu::Features::PASSTHROUGH_SHADERS
    } else {
        wgpu::Features::empty()
    }
}

/// Whether this OS loads the build's code. The Metal libraries target MSL
/// 2.3, which needs macOS 11 or iOS 14.
fn runs_precompiled_code() -> bool {
    #[cfg(target_vendor = "apple")]
    return objc2::available!(macos = 11.0, ios = 14.0, tvos = 14.0, visionos = 1.0);
    #[cfg(not(target_vendor = "apple"))]
    true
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
        "no precompiled stages for {vertex}/{fragment} with {resources:?}: update `SHADERS` in precompile.rs"
    );
    let found = found?;
    let module = |entry: &str, code: &'static [u8]| {
        let entry_points = [wgpu::PassthroughShaderEntryPoint {
            name: Cow::Owned(entry.to_owned()),
            workgroup_size: (0, 0, 0),
        }];
        let mut descriptor = wgpu::ShaderModuleDescriptorPassthrough {
            label: Some(entry),
            entry_points: Cow::Owned(entry_points.to_vec()),
            ..Default::default()
        };
        if cfg!(windows) {
            descriptor.dxil = Some(Cow::Borrowed(code));
        } else {
            descriptor.metallib = Some(Cow::Borrowed(code));
        }
        // SAFETY: the build compiled `code` from the source wgpu itself
        // writes for this pipeline's layout (checked by the `dx12_shaders`
        // and `metal_shaders` tests), so its registers or slots, signature
        // and entry point match what wgpu binds.
        unsafe { device.create_shader_module_passthrough(descriptor) }
    };
    Some((
        module(vertex, found.vertex_code),
        module(fragment, found.fragment_code),
    ))
}
