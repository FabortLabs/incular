//! The code the build precompiles must come from exactly the source wgpu
//! writes for the same pipelines; otherwise its registers or slots would not
//! match what wgpu binds. Builds each precompiled pipeline through wgpu's
//! own compile path and compares the source wgpu-hal logs with the build's:
//! HLSL on DX12 (Shader Model 6.0) and MSL on Metal.
#![cfg(any(all(windows, not(incular_d3d11)), target_vendor = "apple"))]

use std::path::PathBuf;
use std::sync::Mutex;
use wgpu::naga;

#[allow(dead_code, reason = "the check reads only the shader IR")]
#[path = "../src/built_in_shaders.rs"]
mod built_in_shaders;

#[allow(dead_code, reason = "a build without a compiler has an empty table")]
#[path = "../src/bind_layouts.rs"]
mod bind_layouts;

#[allow(dead_code, reason = "the check reads only the table")]
#[path = "../src/precompiled_shaders.rs"]
mod precompiled_shaders;

use bind_layouts::{BindingKind, Layout, SOFT_CLIP};

/// The sources wgpu-hal reported generating for the current pipeline.
static GENERATED: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Capture;
impl log::Log for Capture {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("wgpu_hal")
    }
    fn log(&self, record: &log::Record) {
        let message = record.args().to_string();
        if message.starts_with("Naga generated shader")
            && let Some((_, source)) = message.split_once('\n')
        {
            GENERATED.lock().unwrap().push(source.to_owned());
        }
    }
    fn flush(&self) {}
}

/// The newest Windows SDK's DXC, which wgpu needs for Shader Model 6.
#[cfg(windows)]
fn sdk_dxc() -> Option<PathBuf> {
    let root = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from)
        .join(r"Windows Kits\10\bin");
    std::fs::read_dir(root)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let dll = entry.path().join("x64").join("dxcompiler.dll");
            dll.is_file().then_some(dll)
        })
        .max()
}

/// An instance for the backend this build precompiles for, configured the
/// way the build compiles, or `None` when this machine cannot match it.
#[cfg(windows)]
fn instance() -> Option<wgpu::Instance> {
    let Some(dxc) = sdk_dxc() else {
        eprintln!("skipped: no Windows SDK DXC for wgpu's own compile");
        return None;
    };
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = wgpu::Backends::DX12;
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::DynamicDxc {
        dxc_path: dxc.to_string_lossy().into_owned(),
    };
    // SAFETY: every DX12 device with a DXC compiler supports Shader Model 6.0.
    descriptor.backend_options.dx12.force_shader_model =
        unsafe { wgpu::ForceShaderModelToken::with_shader_model(wgpu::DxcShaderModel::V6_0) };
    Some(wgpu::Instance::new(descriptor))
}

#[cfg(target_vendor = "apple")]
fn instance() -> Option<wgpu::Instance> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = wgpu::Backends::METAL;
    Some(wgpu::Instance::new(descriptor))
}

/// The build's source for `stage` ("vs" or "fs") of `pipeline`, and whether
/// `generated` (wgpu's source for the same stage) matches it.
#[cfg(windows)]
fn matches(pipeline: &str, stage: &str, generated: &[String]) -> (PathBuf, bool) {
    let path = PathBuf::from(env!("OUT_DIR")).join(format!("{pipeline}.{stage}.hlsl"));
    let expected = std::fs::read_to_string(&path).expect("build HLSL");
    let found = generated.contains(&expected);
    (path, found)
}

/// Fragment stages must match exactly but for the MSL version comment, which
/// follows the device. Vertex stages differ by design (wgpu fetches vertex
/// attributes in the shader; the build reads them as stage inputs), so they
/// must bind every resource at the same slot under the same name.
#[cfg(target_vendor = "apple")]
fn matches(pipeline: &str, stage: &str, generated: &[String]) -> (PathBuf, bool) {
    let path = PathBuf::from(env!("OUT_DIR")).join(format!("{pipeline}.{stage}.metal"));
    let expected = std::fs::read_to_string(&path).expect("build MSL");
    let body = |source: &str| source.split_once('\n').map(|(_, body)| body.to_owned());
    let found = if stage == "fs" {
        generated
            .iter()
            .any(|source| body(source) == body(&expected))
    } else {
        let bindings = resource_bindings(&expected);
        generated.iter().any(|source| {
            let theirs = resource_bindings(source);
            bindings.iter().all(|binding| theirs.contains(binding))
        })
    };
    (path, found)
}

/// Every `name [[buffer(n)]]`, `[[texture(n)]]` and `[[sampler(n)]]`
/// argument in an MSL source.
#[cfg(target_vendor = "apple")]
fn resource_bindings(source: &str) -> Vec<String> {
    let mut bindings = Vec::new();
    for kind in ["[[buffer(", "[[texture(", "[[sampler("] {
        for (at, _) in source.match_indices(kind) {
            let name = source[..at]
                .trim_end()
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
            let attribute = &source[at..];
            let attribute = &attribute[..attribute.find("]]").expect("closed attribute") + 2];
            bindings.push(format!("{name} {attribute}"));
        }
    }
    bindings
}

fn layout_entry(binding: u32, kind: BindingKind) -> wgpu::BindGroupLayoutEntry {
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let uniform = |has_dynamic_offset| wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset,
        min_binding_size: None,
    };
    let ty = match kind {
        BindingKind::FloatTexture => texture(wgpu::TextureSampleType::Float { filterable: true }),
        BindingKind::UnfilterableTexture => {
            texture(wgpu::TextureSampleType::Float { filterable: false })
        }
        BindingKind::UintTexture | BindingKind::SlotPage => texture(wgpu::TextureSampleType::Uint),
        BindingKind::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        BindingKind::Uniform | BindingKind::SizedUniform(_) | BindingKind::SlotTable => {
            uniform(false)
        }
        BindingKind::ClipState | BindingKind::EffectParams => uniform(true),
    };
    wgpu::BindGroupLayoutEntry {
        binding,
        // As the renderer binds it: Metal numbers each stage's slots apart.
        visibility: if kind.vertex_visible() {
            wgpu::ShaderStages::VERTEX
        } else {
            wgpu::ShaderStages::FRAGMENT
        },
        ty,
        count: None,
    }
}

/// One vertex buffer feeding every location `entry` reads.
fn vertex_attributes(module: &naga::Module, entry: &str) -> Vec<wgpu::VertexAttribute> {
    let function = &module
        .entry_points
        .iter()
        .find(|point| point.name == entry)
        .expect("vertex entry point")
        .function;
    let mut inputs = Vec::new();
    for argument in &function.arguments {
        match (&argument.binding, &module.types[argument.ty].inner) {
            (Some(naga::Binding::Location { location, .. }), inner) => {
                inputs.push((*location, inner.clone()));
            }
            (None, naga::TypeInner::Struct { members, .. }) => {
                for member in members {
                    if let Some(naga::Binding::Location { location, .. }) = member.binding {
                        inputs.push((location, module.types[member.ty].inner.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    let mut offset = 0;
    inputs
        .into_iter()
        .map(|(location, inner)| {
            let (scalar, size) = match inner {
                naga::TypeInner::Scalar(scalar) => (scalar, 1),
                naga::TypeInner::Vector { scalar, size } => (scalar, size as u32),
                other => panic!("vertex input type {other:?}"),
            };
            use wgpu::VertexFormat as F;
            let formats = match scalar.kind {
                naga::ScalarKind::Float => [F::Float32, F::Float32x2, F::Float32x3, F::Float32x4],
                naga::ScalarKind::Uint => [F::Uint32, F::Uint32x2, F::Uint32x3, F::Uint32x4],
                naga::ScalarKind::Sint => [F::Sint32, F::Sint32x2, F::Sint32x3, F::Sint32x4],
                other => panic!("vertex input {other:?}"),
            };
            let format = formats[size as usize - 1];
            let attribute = wgpu::VertexAttribute {
                format,
                offset,
                shader_location: location,
            };
            offset += format.size();
            attribute
        })
        .collect()
}

#[test]
#[cfg(target_vendor = "apple")]
fn metal_image_mips_share_only_the_identical_vertex_stage() {
    let table = precompiled_shaders::PRECOMPILED;
    if table.is_empty() {
        return; // No Xcode shader compiler on this build host.
    }
    let entry = |name| table.iter().find(|stage| stage.pipeline == name).unwrap();
    let first = entry("raw_image_mip_shader.vs_main.fs_base");
    let next = entry("raw_image_mip_shader.vs_main.fs_mip");
    assert!(std::ptr::eq(first.vertex_code, next.vertex_code));
    assert_ne!(first.fragment_code, next.fragment_code);
}

#[test]
fn precompiled_stages_match_the_source_wgpu_generates() {
    if precompiled_shaders::PRECOMPILED.is_empty() {
        eprintln!("skipped: this build had no compiler to precompile with");
        return;
    }
    let Some(instance) = instance() else { return };
    log::set_logger(&Capture).expect("first logger");
    log::set_max_level(log::LevelFilter::Debug);
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no adapter for the precompiled backend");
        return;
    };
    let (device, _) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("device");
    let bind_group_layout = |layout: Layout| {
        let entries: Vec<_> = layout
            .iter()
            .map(|&(binding, kind)| layout_entry(binding, kind))
            .collect();
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        })
    };
    for entry in precompiled_shaders::PRECOMPILED {
        let group0 = entry.resources.layout().map(bind_group_layout);
        let clip = (entry.fragment == "fs_clipped").then(|| bind_group_layout(SOFT_CLIP));
        // As the renderer lays them out: soft clips in group 1, and no
        // groups at all for a pipeline that binds nothing.
        let groups = [group0.as_ref(), clip.as_ref()];
        let used = match (&group0, &clip) {
            (_, Some(_)) => 2,
            (Some(_), None) => 1,
            (None, None) => 0,
        };
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &groups[..used],
            immediate_size: 0,
        });
        let source = built_in_shaders::decode(entry.shader);
        let wgpu::ShaderSource::Naga(module) = &source else {
            unreachable!("built-in shaders are Naga IR")
        };
        let attributes = vertex_attributes(module, entry.vertex);
        let stride = attributes.iter().map(|a| a.offset + a.format.size()).max();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(entry.pipeline),
            source: source.clone(),
        });
        GENERATED.lock().unwrap().clear();
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry.pipeline),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(entry.vertex),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: stride.unwrap_or(0),
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry.fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            panic!("{}: {error}", entry.pipeline);
        }
        let generated = GENERATED.lock().unwrap();
        for stage in ["vs", "fs"] {
            let (path, found) = matches(entry.pipeline, stage, &generated);
            assert!(
                found,
                "{} differs from the source wgpu generates for the same pipeline: \
                 update dxil.rs or metallib.rs to match wgpu-hal's binding layout",
                path.display()
            );
        }
    }
}
