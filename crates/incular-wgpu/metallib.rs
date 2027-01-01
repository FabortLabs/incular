//! Compiles the built-in shaders to Metal libraries at build time, the way
//! Impeller ships `.metallib` files, so Metal windows create pipelines
//! without compiling Metal Shading Language source.
//!
//! wgpu translates each pipeline stage to MSL for the buffer, texture and
//! sampler slots it assigns each stage from the pipeline layout, then
//! compiles the source when the pipeline is created. This module assigns
//! the same slots for Incular's layouts (`src/bind_layouts.rs`), writes the
//! MSL with the same naga version and options, and compiles it with Xcode's
//! `metal` and `metallib` for MSL 2.3 and the systems that brought it
//! (macOS 11, iOS 14), whatever system the SDK is for. The renderer
//! passes the libraries through to wgpu. `incular_wgpu::metal_shaders` (a
//! test, on Apple hosts) checks the MSL against what wgpu itself generates.
//!
//! One difference is deliberate: wgpu fetches vertex attributes in the
//! shader for the pipeline's vertex buffer layout, while these vertex
//! stages read them as `[[stage_in]]` attributes through the vertex
//! descriptor wgpu also sets, so the libraries do not depend on vertex
//! buffer layouts.
//!
//! The MSL is always written; compiling needs a macOS build host with Xcode
//! (`xcrun`), and since Xcode 26 its separately downloaded Metal toolchain.
//! Elsewhere the table is empty and Metal compiles at runtime.

use crate::bind_layouts::{BindingKind, Layout};
use crate::precompile::{self, Table};
use naga::back::msl;
use std::path::Path;
use std::{env, fs, process::Command};

/// The MSL version the libraries target. naga writes the same MSL for every
/// version from 2.1 on, except for ray tracing, mesh shaders and per-vertex
/// fragment inputs, which built-in shaders do not use.
pub const LANGUAGE_VERSION: (u8, u8) = (2, 3);

/// Collects the Metal pipelines to precompile while the build walks the
/// shaders.
pub struct Precompiler {
    table: Table,
    /// The `xcrun` SDK for the target and the `metal` flags that name the
    /// language and the oldest system, when it is an Apple platform and the
    /// build host has Xcode's Metal compiler.
    sdk: Option<(&'static str, [String; 2])>,
}

impl Precompiler {
    pub fn new() -> Self {
        let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        let simulator = env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim")
            || (os == "ios" && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64"));
        // Without the oldest system `metal` compiles for the SDK's own, and
        // older ones refuse the library. `precompiled_shaders.rs` checks for
        // these versions at runtime.
        let sdk = match os.as_str() {
            "macos" => Some(("macosx", "macos", "-mmacos-version-min=11.0")),
            "ios" if simulator => Some((
                "iphonesimulator",
                "ios",
                "-miphonesimulator-version-min=14.0",
            )),
            "ios" => Some(("iphoneos", "ios", "-mios-version-min=14.0")),
            _ => None,
        };
        // Runs it: without the Metal toolchain Xcode 26 still has a `metal`
        // for `xcrun --find`, which only prints how to get the toolchain.
        let compiles = |sdk: &str| {
            cfg!(target_os = "macos")
                && Command::new("xcrun")
                    .args(["-sdk", sdk, "metal", "--version"])
                    .output()
                    .is_ok_and(|output| output.status.success())
        };
        let (major, minor) = LANGUAGE_VERSION;
        let sdk = sdk.and_then(|(sdk, platform, oldest)| {
            if compiles(sdk) {
                let std = format!("-std={platform}-metal{major}.{minor}");
                return Some((sdk, [std, oldest.to_owned()]));
            }
            println!(
                "cargo::warning=no Xcode Metal compiler found (Xcode 26 gets it with `xcodebuild -downloadComponent MetalToolchain`): Metal will compile shaders at runtime"
            );
            None
        });
        Self {
            table: Table::default(),
            sdk,
        }
    }

    /// Writes the MSL of every pipeline `name` takes part in and queues its
    /// compiles.
    pub fn add(
        &mut self,
        output: &Path,
        name: &str,
        module: &naga::Module,
        info: &naga::valid::ModuleInfo,
    ) {
        for pipeline in precompile::pipelines(name, module) {
            let stages = [
                (naga::ShaderStage::Vertex, pipeline.vertex, "vs"),
                (naga::ShaderStage::Fragment, pipeline.fragment, "fs"),
            ];
            let compiled = stages.map(|(stage, entry, suffix)| {
                let options = options(&pipeline.groups, stage, entry);
                let pipeline_options = msl::PipelineOptions {
                    entry_point: Some((stage, entry.to_owned())),
                    allow_and_force_point_size: false,
                    vertex_pulling_transform: false,
                    vertex_buffer_mappings: Vec::new(),
                    binding_array_length_map: Default::default(),
                };
                let (source, msl_entry) =
                    precompile::stage_source(module, info, stage, entry, |module, info| {
                        let (source, info) =
                            msl::write_string(module, info, &options, &pipeline_options)
                                .unwrap_or_else(|error| panic!("MSL for {entry}: {error}"));
                        let name = info.entry_point_names[0]
                            .clone()
                            .expect("valid entry point");
                        (source, name)
                    });
                // Pipelines name the library's function by its WGSL name.
                assert_eq!(msl_entry, entry, "MSL renamed {name}'s {entry}");
                let stem = format!("{}.{suffix}", pipeline.name);
                let metal = output.join(format!("{stem}.metal"));
                fs::write(&metal, &source).expect("write MSL");
                self.table.stage(stem, source, &msl_entry, suffix, || {
                    let Some((sdk, ref flags)) = self.sdk else {
                        return Vec::new();
                    };
                    let air = metal.with_extension("air");
                    let mut compile = Command::new("xcrun");
                    compile
                        .args(["-sdk", sdk, "metal", "-fpreserve-invariance"])
                        .args(flags)
                        .arg("-c")
                        .arg(&metal)
                        .arg("-o")
                        .arg(&air);
                    let mut link = Command::new("xcrun");
                    link.args(["-sdk", sdk, "metallib"])
                        .arg(&air)
                        .arg("-o")
                        .arg(metal.with_extension("metallib"));
                    vec![compile, link]
                })
            });
            self.table.add(&pipeline, compiled);
        }
    }

    /// Compiles every stage with Xcode and writes the table the renderer
    /// includes. Without Xcode the table is empty.
    pub fn finish(self, output: &Path) {
        self.table
            .finish(output, "metal_shaders.rs", "metallib", self.sdk.is_some());
    }
}

/// The MSL options wgpu's Metal backend uses for `entry` of `stage`, with
/// the slots it assigns that stage from a pipeline layout of `groups`
/// (`wgpu-hal` `create_pipeline_layout` and `load_shader`).
fn options(groups: &[Option<Layout>], stage: naga::ShaderStage, entry: &str) -> msl::Options {
    let vertex = stage == naga::ShaderStage::Vertex;
    let (mut buffers, mut textures, mut samplers) = (0, 0, 0);
    let mut resources = msl::BindingMap::default();
    for (group, layout) in groups.iter().enumerate() {
        let Some(layout) = layout else { continue };
        for &(binding, kind) in *layout {
            if kind.vertex_visible() != vertex {
                continue;
            }
            let next = |counter: &mut u8| {
                *counter += 1;
                Some(*counter - 1)
            };
            let target = match kind {
                BindingKind::FloatTexture
                | BindingKind::UnfilterableTexture
                | BindingKind::UintTexture
                | BindingKind::SlotPage => msl::BindTarget {
                    texture: next(&mut textures),
                    ..Default::default()
                },
                BindingKind::Sampler => msl::BindTarget {
                    sampler: next(&mut samplers).map(msl::BindSamplerTarget::Resource),
                    ..Default::default()
                },
                BindingKind::Uniform
                | BindingKind::SizedUniform(_)
                | BindingKind::ClipState
                | BindingKind::EffectParams
                | BindingKind::SlotTable => msl::BindTarget {
                    buffer: next(&mut buffers),
                    ..Default::default()
                },
            };
            let key = naga::ResourceBinding {
                group: group as u32,
                binding,
            };
            resources.insert(key, target);
        }
    }
    // Vertex stages always reserve the next buffer for the sizes buffer.
    let sizes_buffer = vertex.then_some(buffers);
    let resources = msl::EntryPointResources {
        resources,
        immediates_buffer: None,
        sizes_buffer,
    };
    // wgpu's default runtime checks (`ShaderRuntimeChecks::checked`).
    let checked = naga::proc::BoundsCheckPolicy::Restrict;
    msl::Options {
        lang_version: LANGUAGE_VERSION,
        inline_samplers: Default::default(),
        spirv_cross_compatibility: false,
        fake_missing_bindings: false,
        per_entry_point_map: msl::EntryPointResourceMap::from([(entry.to_owned(), resources)]),
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: checked,
            buffer: checked,
            image_load: checked,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        zero_initialize_workgroup_memory: true,
        force_loop_bounding: true,
        // Only task shaders read these; Incular has none.
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        emit_int_div_checks: true,
        ray_query_initialization_tracking: true,
    }
}
