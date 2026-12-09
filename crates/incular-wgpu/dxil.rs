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

use crate::bind_layouts::{BindingKind, Layout, ResourceSet, SOFT_CLIP};
use naga::back::hlsl;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, process::Command};

/// The group-0 resources and fragment entry points of every shader DX12
/// pipelines use, as the renderer pairs them. `fs_clipped` also binds the
/// soft-clip group. A wrong entry only costs a runtime compile: the renderer
/// looks DXIL up by shader, entry points and resources, and debug builds
/// assert that every lookup hits.
const SHADERS: &[(&str, ResourceSet, &[&str])] = {
    use ResourceSet::*;
    const CLIPPED: &[&str] = &["fs_clipped"];
    const MAIN: &[&str] = &["fs_main"];
    &[
        ("blend_shader", DestinationBlend, CLIPPED),
        ("blur_shader", BlurUniforms, MAIN),
        ("bootstrap_shader", None, MAIN),
        ("color_matrix_shader", ColorMatrixUniforms, MAIN),
        ("composite_shader", Composite, CLIPPED),
        ("convex_path_shader", Gradients, CLIPPED),
        ("filtered_image_shader", ColorMatrixUniforms, CLIPPED),
        ("filtered_path_shader", ColorMatrixUniforms, CLIPPED),
        ("fixed_blend_shader", Composite, MAIN),
        ("image_shader", Images, CLIPPED),
        ("path_clip_mask_shader", Gradients, MAIN),
        ("path_shader", Gradients, CLIPPED),
        ("raw_image_mip_shader", RawImageMip, &["fs_base", "fs_mip"]),
        ("rect_shader", None, CLIPPED),
        ("resample_shader", BlurUniforms, MAIN),
        ("rrect_clip_mask_shader", Gradients, MAIN),
        ("rrect_shader", Gradients, CLIPPED),
        ("square_rect_shader", Gradients, CLIPPED),
        ("straight_alpha_present_shader", Composite, MAIN),
        ("text_shader", GlyphAtlas, CLIPPED),
        ("vertex_mesh_shader", Gradients, CLIPPED),
    ]
};

/// One shader stage to compile.
struct Job {
    hlsl: PathBuf,
    dxil: PathBuf,
    entry: String,
    profile: &'static str,
}

/// Collects the pipelines to precompile while the build walks the shaders.
#[derive(Default)]
pub struct Precompiler {
    jobs: Vec<Job>,
    table: String,
}

impl Precompiler {
    /// Writes the HLSL of every pipeline `name` takes part in.
    pub fn add(
        &mut self,
        output: &Path,
        name: &str,
        module: &naga::Module,
        info: &naga::valid::ModuleInfo,
    ) {
        let Some(&(_, resources, fragments)) = SHADERS.iter().find(|(shader, ..)| *shader == name)
        else {
            return;
        };
        for fragment in fragments {
            self.add_pipelines(output, name, module, info, resources, fragment);
        }
    }

    /// Writes the HLSL of `fragment` paired with each vertex entry point.
    fn add_pipelines(
        &mut self,
        output: &Path,
        name: &str,
        module: &naga::Module,
        info: &naga::valid::ModuleInfo,
        resources: ResourceSet,
        fragment: &str,
    ) {
        let clip = (fragment == "fs_clipped").then_some(SOFT_CLIP);
        let options = options(&[resources.layout(), clip]);
        let fragment_point = hlsl::FragmentEntryPoint::new(module, fragment)
            .unwrap_or_else(|| panic!("{name} has no {fragment}"));
        let vertices = module
            .entry_points
            .iter()
            .filter(|entry| entry.stage == naga::ShaderStage::Vertex);
        for vertex in vertices {
            let pipeline = format!("{name}.{}.{fragment}", vertex.name);
            let mut stage = |stage, entry: &str, fragment: Option<&hlsl::FragmentEntryPoint>| {
                let (source, hlsl_entry) = write(module, info, &options, stage, entry, fragment);
                let suffix = if stage == naga::ShaderStage::Vertex {
                    "vs"
                } else {
                    "ps"
                };
                let hlsl = output.join(format!("{pipeline}.{suffix}.hlsl"));
                fs::write(&hlsl, source).expect("write DX12 HLSL");
                self.jobs.push(Job {
                    dxil: hlsl.with_extension("dxil"),
                    hlsl,
                    entry: hlsl_entry,
                    profile: if stage == naga::ShaderStage::Vertex {
                        "vs_6_0"
                    } else {
                        "ps_6_0"
                    },
                });
            };
            stage(
                naga::ShaderStage::Vertex,
                &vertex.name,
                Some(&fragment_point),
            );
            stage(naga::ShaderStage::Fragment, fragment, None);
            writeln!(
                self.table,
                r#"    Precompiled {{ pipeline: "{pipeline}", shader: super::built_in_shaders::{}, resources: super::bind_layouts::ResourceSet::{resources:?}, vertex: "{}", fragment: "{fragment}", vertex_dxil: include_bytes!(concat!(env!("OUT_DIR"), "/{pipeline}.vs.dxil")), fragment_dxil: include_bytes!(concat!(env!("OUT_DIR"), "/{pipeline}.ps.dxil")) }},"#,
                name.to_ascii_uppercase(),
                vertex.name,
            )
            .expect("write to String");
        }
    }

    /// Compiles every stage with DXC in parallel and writes the table the
    /// renderer includes. Without DXC the table is empty.
    pub fn finish(self, output: &Path) {
        let table = match dxc() {
            Some(dxc) => {
                compile(&dxc, &self.jobs);
                self.table
            }
            None => {
                if !self.jobs.is_empty() {
                    println!(
                        "cargo::warning=no DXC found (set INCULAR_DXC or install the Windows SDK): DX12 will compile shaders at runtime"
                    );
                }
                String::new()
            }
        };
        fs::write(
            output.join("dx12_shaders.rs"),
            format!(
                "/// Pipelines whose DX12 stages were compiled at build time.\npub(crate) const PRECOMPILED: &[Precompiled] = &[\n{table}];\n"
            ),
        )
        .expect("write DX12 shader table");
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
                | BindingKind::UintTexture => &mut srv,
                BindingKind::Uniform | BindingKind::SlotTable => &mut cbv,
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

/// One stage's HLSL, as wgpu writes it, and its HLSL entry point name.
fn write(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    options: &hlsl::Options,
    stage: naga::ShaderStage,
    entry: &str,
    fragment: Option<&hlsl::FragmentEntryPoint>,
) -> (String, String) {
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((stage, entry)),
        &Default::default(),
    )
    .expect("built-in shaders have no overrides");
    let pipeline_options = hlsl::PipelineOptions {
        entry_point: Some((stage, entry.to_owned())),
    };
    let mut source = String::new();
    let mut reflection = hlsl::Writer::new(&mut source, options, &pipeline_options)
        .write(&module, &info, fragment)
        .unwrap_or_else(|error| panic!("DX12 HLSL for {entry}: {error}"));
    let name = reflection
        .entry_point_names
        .pop()
        .expect("one entry point")
        .expect("valid entry point");
    (source, name)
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

/// Runs DXC on every job with wgpu's arguments, a few at a time.
fn compile(dxc: &Path, jobs: &[Job]) {
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
    let chunk = jobs.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        for jobs in jobs.chunks(chunk) {
            scope.spawn(move || {
                for job in jobs {
                    let result = Command::new(dxc)
                        .args(["-E", &job.entry, "-T", job.profile])
                        .args(["-HV", "2018", "-no-warnings", "-Ges", "-Fo"])
                        .arg(&job.dxil)
                        .arg(&job.hlsl)
                        .output()
                        .unwrap_or_else(|error| panic!("run {}: {error}", dxc.display()));
                    assert!(
                        result.status.success(),
                        "DXC failed on {}: {}",
                        job.hlsl.display(),
                        String::from_utf8_lossy(&result.stderr)
                    );
                }
            });
        }
    });
}
