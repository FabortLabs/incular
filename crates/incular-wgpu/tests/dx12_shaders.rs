//! The DXIL the build precompiles for DX12 must come from exactly the HLSL
//! wgpu writes for the same pipelines; otherwise its registers would not
//! match the root signatures wgpu binds. Builds each precompiled pipeline
//! through wgpu's own DX12 compile path at Shader Model 6.0 and compares
//! the HLSL wgpu-hal logs with the build's.
#![cfg(all(windows, not(incular_d3d11)))]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use wgpu::naga;

#[allow(dead_code, reason = "the check reads only the shader IR")]
#[path = "../src/built_in_shaders.rs"]
mod built_in_shaders;

#[path = "../src/bind_layouts.rs"]
mod bind_layouts;

#[allow(dead_code, reason = "the check reads only the table")]
#[path = "../src/dx12_shaders.rs"]
mod dx12_shaders;

use bind_layouts::{BindingKind, Layout, SOFT_CLIP};

/// Every HLSL source wgpu-hal reported generating.
static GENERATED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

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
            GENERATED
                .get_or_init(Default::default)
                .lock()
                .unwrap()
                .insert(source.to_owned());
        }
    }
    fn flush(&self) {}
}

/// The newest Windows SDK's DXC, which wgpu needs for Shader Model 6.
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
        BindingKind::UintTexture => texture(wgpu::TextureSampleType::Uint),
        BindingKind::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        BindingKind::Uniform | BindingKind::SlotTable => uniform(false),
        BindingKind::ClipState | BindingKind::EffectParams => uniform(true),
    };
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
fn precompiled_dx12_stages_match_the_hlsl_wgpu_generates() {
    if dx12_shaders::PRECOMPILED.is_empty() {
        eprintln!("skipped: this build found no DXC to precompile with");
        return;
    }
    let Some(dxc) = sdk_dxc() else {
        eprintln!("skipped: no Windows SDK DXC for wgpu's own compile");
        return;
    };
    log::set_logger(&Capture).expect("first logger");
    log::set_max_level(log::LevelFilter::Debug);
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = wgpu::Backends::DX12;
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::DynamicDxc {
        dxc_path: dxc.to_string_lossy().into_owned(),
    };
    // SAFETY: every DX12 device with a DXC compiler supports Shader Model 6.0.
    descriptor.backend_options.dx12.force_shader_model =
        unsafe { wgpu::ForceShaderModelToken::with_shader_model(wgpu::DxcShaderModel::V6_0) };
    let instance = wgpu::Instance::new(descriptor);
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no DX12 adapter");
        return;
    };
    let (device, _) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("DX12 device");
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
    let out_dir = PathBuf::from(env!("OUT_DIR"));
    for entry in dx12_shaders::PRECOMPILED {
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
        let generated = GENERATED.get_or_init(Default::default).lock().unwrap();
        for stage in ["vs", "ps"] {
            let path = out_dir.join(format!("{}.{stage}.hlsl", entry.pipeline));
            let expected = std::fs::read_to_string(&path).expect("build HLSL");
            assert!(
                generated.contains(&expected),
                "{} differs from the HLSL wgpu generates for the same pipeline: \
                 update dxil.rs to match wgpu-hal's register layout",
                path.display()
            );
        }
    }
}
