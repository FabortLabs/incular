//! What the build precompiles for wgpu backends that take native shader
//! bytecode (DX12 DXIL in `dxil.rs`, Metal libraries in `metallib.rs`), the
//! way Impeller compiles its shaders offline: the pipelines, their layouts,
//! the table the renderer includes and the compiler runs.

use crate::bind_layouts::{Layout, ResourceSet, SOFT_CLIP};
use std::fmt::Write as _;
use std::path::Path;
use std::{fs, process::Command};

/// The group-0 resources and fragment entry points of every shader wgpu
/// pipelines use, as the renderer pairs them. `fs_clipped` also binds the
/// soft-clip group. A wrong entry only costs a runtime compile: the renderer
/// looks code up by shader, entry points and resources, and debug builds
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

/// One pipeline the renderer creates from a built-in shader.
pub struct Pipeline<'a> {
    /// `shader.vertex.fragment`, naming the files the build writes.
    pub name: String,
    pub shader: &'a str,
    pub resources: ResourceSet,
    pub vertex: &'a str,
    pub fragment: &'a str,
    /// The bind groups, as the renderer lays them out: none for a pipeline
    /// that binds nothing, the soft-clip group last.
    pub groups: Vec<Option<Layout>>,
}

/// Every pipeline built from shader `name`: each of its fragment entries
/// paired with each vertex entry point.
pub fn pipelines<'a>(name: &'a str, module: &'a naga::Module) -> Vec<Pipeline<'a>> {
    let Some(&(_, resources, fragments)) = SHADERS.iter().find(|(shader, ..)| *shader == name)
    else {
        return Vec::new();
    };
    let vertices = module
        .entry_points
        .iter()
        .filter(|entry| entry.stage == naga::ShaderStage::Vertex);
    vertices
        .flat_map(|vertex| {
            fragments.iter().map(move |&fragment| {
                let mut groups = vec![resources.layout()];
                if fragment == "fs_clipped" {
                    groups.push(Some(SOFT_CLIP));
                } else if groups == [None] {
                    groups.clear();
                }
                Pipeline {
                    name: format!("{name}.{}.{fragment}", vertex.name),
                    shader: name,
                    resources,
                    vertex: &vertex.name,
                    fragment,
                    groups,
                }
            })
        })
        .collect()
}

/// Collects the renderer's table of precompiled pipelines and the compiler
/// runs that produce their code.
#[derive(Default)]
pub struct Table {
    /// Each stage's commands, run in order; stages compile in parallel.
    jobs: Vec<Vec<Command>>,
    rows: String,
}

impl Table {
    /// Adds `pipeline`, whose stages the build writes to
    /// `{name}.vs.{extension}` and `{name}.fs.{extension}` with `jobs`.
    pub fn add(&mut self, pipeline: &Pipeline<'_>, extension: &str, jobs: [Vec<Command>; 2]) {
        self.jobs.extend(jobs);
        let file = |stage| {
            format!(
                r#"include_bytes!(concat!(env!("OUT_DIR"), "/{}.{stage}.{extension}"))"#,
                pipeline.name
            )
        };
        writeln!(
            self.rows,
            r#"    Precompiled {{ pipeline: "{}", shader: super::built_in_shaders::{}, resources: super::bind_layouts::ResourceSet::{:?}, vertex: "{}", fragment: "{}", vertex_code: {}, fragment_code: {} }},"#,
            pipeline.name,
            pipeline.shader.to_ascii_uppercase(),
            pipeline.resources,
            pipeline.vertex,
            pipeline.fragment,
            file("vs"),
            file("fs"),
        )
        .expect("write to String");
    }

    /// Runs every compile when `compile` is set and writes `file`, the table
    /// the renderer includes; otherwise the table is empty and the backend
    /// compiles at runtime.
    pub fn finish(self, output: &Path, file: &str, compile: bool) {
        let rows = if compile {
            run(&self.jobs);
            self.rows
        } else {
            String::new()
        };
        fs::write(
            output.join(file),
            format!(
                "/// Pipelines whose stages were compiled at build time.\npub(crate) const PRECOMPILED: &[Precompiled] = &[\n{rows}];\n"
            ),
        )
        .expect("write precompiled shader table");
    }
}

/// Runs every job, a few at a time; each job's commands run in order.
fn run(jobs: &[Vec<Command>]) {
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get());
    let chunk = jobs.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        for jobs in jobs.chunks(chunk) {
            scope.spawn(move || {
                for command in jobs.iter().flatten() {
                    let result = Command::new(command.get_program())
                        .args(command.get_args())
                        .output()
                        .unwrap_or_else(|error| panic!("run {command:?}: {error}"));
                    assert!(
                        result.status.success(),
                        "{command:?} failed: {}",
                        String::from_utf8_lossy(&result.stderr)
                    );
                }
            });
        }
    });
}

/// `stage`'s entry point with its pipeline constants applied, written with
/// `writer`, which returns the source and the entry point's name in it.
pub fn stage_source(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: naga::ShaderStage,
    entry: &str,
    writer: impl FnOnce(&naga::Module, &naga::valid::ModuleInfo) -> (String, String),
) -> (String, String) {
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((stage, entry)),
        &Default::default(),
    )
    .expect("built-in shaders have no overrides");
    writer(&module, &info)
}
