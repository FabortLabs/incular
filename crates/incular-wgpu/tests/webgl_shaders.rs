//! Every built-in shader translates to GLSL ES 3.00, the language WebGL2
//! runs. A feature WebGL2 lacks (storage buffers in fragment shaders,
//! `textureNumLevels`, `noperspective` varyings, `mix` over integer
//! vectors, ...) otherwise only shows up as a panic when a page first builds
//! the pipeline in a browser.
//!
//! CPU only: this runs the same naga GLSL writer wgpu's GL backend uses.
#![cfg(not(incular_d3d11))]

use std::path::Path;

#[allow(dead_code, reason = "shader_source reads only the slot table binding")]
#[path = "../src/bind_layouts.rs"]
mod bind_layouts;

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
    let mut sources = vec![(
        "image_fixed".to_owned(),
        shader_source::image_table(false, true),
    )];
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
        sources.push((stem.to_owned(), source));
    }
    for (stem, source) in sources {
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        failures.extend(
            integer_vector_masks(&module, &info)
                .into_iter()
                .map(|function| format!("{stem}::{function}: {INTEGER_MASK}")),
        );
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

const INTEGER_MASK: &str = "`select` with a vector condition over integers or booleans \
    writes `mix(ivec, ivec, bvec)`, which GLSL ES 3.00 lacks; select on a scalar condition instead";

/// Functions that `select` integer or boolean vectors with a vector
/// condition. naga writes that as `mix`, which GLSL ES 3.00 only defines
/// for floats, so the GLSL writer succeeds and the browser rejects it.
fn integer_vector_masks(module: &naga::Module, info: &naga::valid::ModuleInfo) -> Vec<String> {
    let functions = module
        .functions
        .iter()
        .map(|(handle, function)| (function, &info[handle]))
        .chain(
            module
                .entry_points
                .iter()
                .enumerate()
                .map(|(index, entry)| (&entry.function, info.get_entry_point(index))),
        );
    let mut found = Vec::new();
    for (function, function_info) in functions {
        let kind = |expression: naga::Handle<naga::Expression>| match function_info[expression]
            .ty
            .inner_with(&module.types)
        {
            naga::TypeInner::Vector { scalar, .. } => Some(scalar.kind),
            _ => None,
        };
        let masks_integers = function.expressions.iter().any(|(_, expression)| {
            matches!(
                expression,
                naga::Expression::Select { condition, accept, .. }
                    if kind(*condition).is_some()
                        && kind(*accept).is_some_and(|kind| kind != naga::ScalarKind::Float)
            )
        });
        if masks_integers {
            found.push(function.name.clone().unwrap_or_default());
        }
    }
    found
}
