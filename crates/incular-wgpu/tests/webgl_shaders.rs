//! Every built-in shader translates to GLSL ES 3.00, the language WebGL2
//! runs. A feature WebGL2 lacks (storage buffers in fragment shaders,
//! `textureNumLevels`, `noperspective` varyings, ...) otherwise only shows
//! up as a panic when a page first builds the pipeline in a browser.
//!
//! CPU only: this runs the same naga GLSL writer wgpu's GL backend uses.
#![cfg(not(incular_d3d11))]

use std::path::Path;

#[path = "../shader_source.rs"]
mod shader_source;

#[test]
fn built_in_shaders_translate_to_webgl2_glsl() {
    let shaders =
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-wgpu")).join("src/shaders");
    let options = naga::back::glsl::Options {
        version: naga::back::glsl::Version::Embedded {
            version: 300,
            is_webgl: true,
        },
        ..Default::default()
    };
    let mut failures = Vec::new();
    let mut entry_points = 0;
    for entry in std::fs::read_dir(shaders).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "wgsl") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let base = std::fs::read_to_string(&path).unwrap();
        let source = shader_source::with_soft_clip(
            stem,
            shader_source::with_slots(
                stem,
                shader_source::with_shared_functions(stem, base),
                false,
            ),
            false,
            true,
        );
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        for entry_point in &module.entry_points {
            let pipeline = naga::back::glsl::PipelineOptions {
                shader_stage: entry_point.stage,
                entry_point: entry_point.name.clone(),
                multiview: None,
            };
            let mut glsl = String::new();
            let result = naga::back::glsl::Writer::new(
                &mut glsl,
                &module,
                &info,
                &options,
                &pipeline,
                naga::proc::BoundsCheckPolicies::default(),
            )
            .and_then(|mut writer| writer.write().map(drop));
            if let Err(error) = result {
                failures.push(format!("{stem}::{}: {error}", entry_point.name));
            }
            entry_points += 1;
        }
    }
    assert!(entry_points > 30, "only {entry_points} entry points found");
    assert!(
        failures.is_empty(),
        "shaders WebGL2 cannot run:\n{}",
        failures.join("\n")
    );
}
