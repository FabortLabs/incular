//! Compiles the built-in shaders to DXIL for wgpu's DX12 backend at build
//! time, the way Impeller compiles its shaders offline, so DX12 windows
//! create pipelines without running a shader compiler.
//!
//! wgpu translates each pipeline stage to HLSL for registers it assigns from
//! the pipeline layout, then compiles that HLSL. This module assigns the same
//! registers for Incular's layouts (`src/bind_layouts.rs`), writes the HLSL
//! with the same naga version and options, and compiles it with DXC at
//! Shader Model 6.0. The renderer passes the bytecode through to wgpu.
//! `incular_wgpu::dx12_shaders` (a test) checks the HLSL against what wgpu
//! itself generates for the same pipelines.
//!
//! DXC comes from `INCULAR_DXC` (a path to `dxc.exe`) or the newest Windows
//! SDK. Without one the table is empty and DX12 compiles at runtime.

use crate::bind_layouts::{BindingKind, Layout};
use crate::precompile::{self, Table};
use naga::back::hlsl;
use std::path::{Path, PathBuf};
use std::{env, fs, process::Command};

/// Collects the DX12 pipelines to precompile while the build walks the
/// shaders.
pub struct Precompiler {
    table: Table,
    dxc: Option<PathBuf>,
}

impl Precompiler {
    pub fn new() -> Self {
        Self {
            table: Table::default(),
            dxc: dxc(),
        }
    }

    /// Writes the HLSL of every pipeline `name` takes part in and queues its
    /// DXC compiles.
    pub fn add(
        &mut self,
        output: &Path,
        name: &str,
        module: &naga::Module,
        info: &naga::valid::ModuleInfo,
    ) {
        for pipeline in precompile::pipelines(name, module) {
            let options = options(&pipeline.groups);
            let fragment = hlsl::FragmentEntryPoint::new(module, pipeline.fragment)
                .unwrap_or_else(|| panic!("{name} has no {}", pipeline.fragment));
            let stages = [
                (naga::ShaderStage::Vertex, pipeline.vertex, "vs", "vs_6_0"),
                (
                    naga::ShaderStage::Fragment,
                    pipeline.fragment,
                    "fs",
                    "ps_6_0",
                ),
            ];
            let compiled = stages.map(|(stage, entry, suffix, profile)| {
                let (source, hlsl_entry) =
                    precompile::stage_source(module, info, stage, entry, |module, info| {
                        let pipeline_options = hlsl::PipelineOptions {
                            entry_point: Some((stage, entry.to_owned())),
                        };
                        let mut source = String::new();
                        let fragment = (stage == naga::ShaderStage::Vertex).then_some(&fragment);
                        let mut reflection =
                            hlsl::Writer::new(&mut source, &options, &pipeline_options)
                                .write(module, info, fragment)
                                .unwrap_or_else(|error| panic!("DX12 HLSL for {entry}: {error}"));
                        let name = reflection
                            .entry_point_names
                            .pop()
                            .expect("one entry point")
                            .expect("valid entry point");
                        (source, name)
                    });
                let stem = format!("{}.{suffix}", pipeline.name);
                let hlsl = output.join(format!("{stem}.hlsl"));
                fs::write(&hlsl, &source).expect("write DX12 HLSL");
                self.table.stage(stem, source, &hlsl_entry, profile, || {
                    let Some(dxc) = &self.dxc else {
                        return Vec::new();
                    };
                    // wgpu-hal's DXC arguments.
                    let mut command = Command::new(dxc);
                    command
                        .args(["-E", &hlsl_entry, "-T", profile])
                        .args(["-HV", "2018", "-no-warnings", "-Ges", "-Fo"])
                        .arg(hlsl.with_extension("dxil"))
                        .arg(&hlsl);
                    vec![command]
                })
            });
            self.table.add(&pipeline, compiled);
        }
    }

    /// Compiles every stage with DXC and writes the table the renderer
    /// includes. Without DXC the table is empty.
    pub fn finish(self, output: &Path) {
        if self.dxc.is_none() {
            println!(
                "cargo::warning=no DXC found (set INCULAR_DXC or install the Windows SDK): DX12 will compile shaders at runtime"
            );
        }
        self.table
            .finish(output, "dx12_shaders.rs", "dxil", self.dxc.is_some());
    }
}

/// The HLSL options wgpu's DX12 backend derives from a pipeline layout
/// (`wgpu-hal` `create_pipeline_layout`), for `groups` at Shader Model 6.0.
fn options(groups: &[Option<Layout>]) -> hlsl::Options {
    let mut binding_map = hlsl::BindingMap::default();
    let mut sampler_buffer_binding_map = hlsl::SamplerIndexBufferBindingMap::default();
    let (mut cbv, mut srv) = (hlsl::BindTarget::default(), hlsl::BindTarget::default());
    for (group, layout) in groups.iter().enumerate() {
        let Some(layout) = layout else { continue };
        let group = group as u32;
        let key = |binding| naga::ResourceBinding { group, binding };
        // Views fill the group's descriptor table in binding order.
        for &(binding, kind) in *layout {
            let target = match kind {
                BindingKind::FloatTexture
                | BindingKind::UnfilterableTexture
                | BindingKind::UintTexture
                | BindingKind::SlotPage => &mut srv,
                BindingKind::Uniform | BindingKind::SizedUniform(_) | BindingKind::SlotTable => {
                    &mut cbv
                }
                BindingKind::Sampler | BindingKind::ClipState | BindingKind::EffectParams => {
                    continue;
                }
            };
            binding_map.insert(key(binding), *target);
            target.register += 1;
        }
        // Samplers index the sampler heap through the group's index buffer,
        // which takes the next view register.
        let mut samplers = 0;
        for &(binding, kind) in *layout {
            if kind == BindingKind::Sampler {
                binding_map.insert(
                    key(binding),
                    hlsl::BindTarget {
                        space: 255,
                        register: samplers,
                        ..Default::default()
                    },
                );
                samplers += 1;
            }
        }
        if samplers != 0 {
            sampler_buffer_binding_map.insert(hlsl::SamplerIndexBufferKey { group }, srv);
            srv.register += 1;
        }
        // Dynamic uniform buffers are root descriptors.
        for &(binding, kind) in *layout {
            if matches!(kind, BindingKind::ClipState | BindingKind::EffectParams) {
                binding_map.insert(
                    key(binding),
                    hlsl::BindTarget {
                        restrict_indexing: true,
                        ..cbv
                    },
                );
                cbv.register += 1;
            }
        }
    }
    let heap = |register| hlsl::BindTarget {
        register,
        ..Default::default()
    };
    hlsl::Options {
        shader_model: hlsl::ShaderModel::V6_0,
        binding_map,
        fake_missing_bindings: false,
        // wgpu-core gives every application layout the first-vertex and
        // first-instance constants, after all groups.
        special_constants_binding: Some(cbv),
        immediates_target: None,
        sampler_heap_target: hlsl::SamplerHeapBindTargets {
            standard_samplers: heap(0),
            comparison_samplers: heap(2048),
        },
        sampler_buffer_binding_map,
        dynamic_storage_buffer_offsets_targets: Default::default(),
        external_texture_binding_map: Default::default(),
        zero_initialize_workgroup_memory: true,
        restrict_indexing: true,
        force_loop_bounding: true,
        // Only task shaders read these; Incular has none.
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        ray_query_initialization_tracking: true,
    }
}

/// `INCULAR_DXC`, or the newest Windows SDK's `dxc.exe` for the build host.
fn dxc() -> Option<PathBuf> {
    println!("cargo::rerun-if-env-changed=INCULAR_DXC");
    if let Some(path) = env::var_os("INCULAR_DXC") {
        return Some(PathBuf::from(path));
    }
    if !cfg!(windows) {
        return None;
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let root = env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from)
        .join(r"Windows Kits\10\bin");
    fs::read_dir(root)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let version: Vec<u32> = name
                .split('.')
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?;
            let dxc = entry.path().join(arch).join("dxc.exe");
            dxc.is_file().then_some((version, dxc))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, dxc)| dxc)
}
