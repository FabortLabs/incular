use std::path::Path;

#[allow(dead_code)]
#[path = "../src/built_in_shaders.rs"]
mod built_in_shaders;

#[cfg(incular_d3d11)]
#[allow(
    dead_code,
    reason = "the integration test reads shader records through ALL_SHADERS"
)]
#[path = "../src/d3d11/shaders.rs"]
mod native_shaders;

#[allow(dead_code, reason = "shader_source reads only the slot table binding")]
#[path = "../src/bind_layouts.rs"]
mod bind_layouts;
#[path = "../shader_source.rs"]
mod shader_source;

#[test]
fn embedded_modules_match_sources_and_validate_on_gpu() {
    #[cfg(not(incular_d3d11))]
    let device = {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()));
        let device = adapter.ok().map(|adapter| {
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("test device")
                .0
        });
        if std::env::var("INCULAR_WGPU_REQUIRE_GPU").as_deref() == Ok("1") {
            assert!(device.is_some(), "GPU validation required");
        }
        device
    };
    let shaders =
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-wgpu")).join("src/shaders");
    let mut count = 0;
    // Count the shared history once, even when only one shader uses it.
    let history = include_bytes!(concat!(env!("OUT_DIR"), "/shader_dictionary.bin"));
    let mut sizes = (0, history.len());
    for entry in std::fs::read_dir(shaders).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "wgsl") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let base = std::fs::read_to_string(&path).unwrap();
        let expanded = shader_source::with_slots(
            stem,
            shader_source::with_shared_functions(stem, base),
            cfg!(incular_d3d11),
        );
        let source = shader_source::with_soft_clip(
            stem,
            expanded,
            cfg!(incular_d3d11),
            cfg!(target_arch = "wasm32"),
        );
        let parsed = naga::front::wgsl::parse_str(&source).unwrap();
        let bytes =
            std::fs::read(Path::new(env!("OUT_DIR")).join(format!("{stem}.naga.deflate"))).unwrap();
        let decoded = built_in_shaders::decode_module(&bytes);
        let original = postcard::to_allocvec(&parsed).unwrap();
        sizes.0 += original.len();
        sizes.1 += bytes.len();
        assert!(
            original == postcard::to_allocvec(&decoded).unwrap(),
            "{stem}: embedded IR must retain the full assembled source module"
        );
        #[cfg(incular_d3d11)]
        if !matches!(stem, "bootstrap_shader" | "raw_image_mip_shader") {
            validate_shader_model_5(stem, &decoded);
        }
        #[cfg(not(incular_d3d11))]
        if let Some(device) = &device {
            validate_on_gpu(device, stem, decoded);
        }
        count += 1;
    }
    assert_eq!(count, 21, "all renderer and bootstrap shaders are covered");
    #[cfg(not(incular_d3d11))]
    {
        use built_in_shaders::{IMAGE_FIXED, IMAGE_INDEXED, INDIRECT_GLYPHS, TILE_RASTER};
        for bytes in [IMAGE_FIXED, IMAGE_INDEXED, INDIRECT_GLYPHS, TILE_RASTER] {
            let decoded = built_in_shaders::decode_module(bytes);
            sizes.0 += postcard::to_allocvec(&decoded).unwrap().len();
            sizes.1 += bytes.len();
        }
        // Allow slack as the shaders evolve, but catch losing the common
        // functions from the DEFLATE window. D3D11 has a different layout.
        assert!(
            sizes.1 * 8 <= sizes.0 * 3,
            "portable shaders exceeded 37.5% of their original size: {sizes:?}"
        );
    }
    assert!(
        sizes.1 < sizes.0,
        "compressed payload must be smaller: {sizes:?}"
    );
    eprintln!(
        "built-in shader IR bytes: {} raw, {} embedded",
        sizes.0, sizes.1
    );
    // Exercise the production decoder as well as the file-by-file checks.
    assert!(matches!(
        built_in_shaders::decode(built_in_shaders::BOOTSTRAP_SHADER),
        wgpu::ShaderSource::Naga(_)
    ));
}

#[cfg(not(incular_d3d11))]
#[test]
fn generated_image_and_compute_payloads_match_sources_and_device_contracts() {
    use built_in_shaders::{IMAGE_FIXED, IMAGE_INDEXED, INDIRECT_GLYPHS, TILE_RASTER};
    let web = cfg!(target_arch = "wasm32");
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()));
    let array_features = wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING;
    let device = adapter.ok().map(|adapter| {
        let required_features = adapter.features() & array_features;
        let descriptor = wgpu::DeviceDescriptor {
            required_features,
            ..Default::default()
        };
        pollster::block_on(adapter.request_device(&descriptor))
            .expect("test device")
            .0
    });
    if std::env::var("INCULAR_WGPU_REQUIRE_GPU").as_deref() == Ok("1") {
        assert!(device.is_some(), "GPU validation required");
    }
    for (name, source, encoded) in [
        (
            "indexed images",
            shader_source::image_table(true, web),
            IMAGE_INDEXED,
        ),
        (
            "fixed images",
            shader_source::image_table(false, web),
            IMAGE_FIXED,
        ),
        (
            "indirect glyphs",
            include_str!("../src/renderer/indirect_glyphs.wgsl").to_owned(),
            INDIRECT_GLYPHS,
        ),
        (
            "tile raster",
            include_str!("../src/tile_raster.wgsl").to_owned(),
            TILE_RASTER,
        ),
    ] {
        let parsed = naga::front::wgsl::parse_str(&source).unwrap();
        let decoded = built_in_shaders::decode_module(encoded);
        assert!(
            postcard::to_allocvec(&parsed).unwrap() == postcard::to_allocvec(&decoded).unwrap(),
            "{name}: embedded IR must match the full generated source"
        );
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&decoded)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        if let Some(device) = &device
            && (encoded != IMAGE_INDEXED || device.features().contains(array_features))
        {
            validate_on_gpu(device, name, decoded);
        }
    }
}

#[cfg(not(incular_d3d11))]
fn validate_on_gpu(device: &wgpu::Device, name: &str, module: naga::Module) {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(name),
        source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(module)),
    });
    if let Some(error) = pollster::block_on(scope.pop()) {
        panic!("{name}: {error}");
    }
}

/// The bytecode the app holds for one stage; none where it compiles its own.
#[cfg(incular_d3d11)]
fn embedded(
    shader: native_shaders::Shader,
    entry: &std::ffi::CStr,
    profile: &std::ffi::CStr,
) -> Option<Vec<u8>> {
    #[cfg(not(incular_runtime_fxc))]
    return shader.precompiled(entry, profile);
    #[cfg(incular_runtime_fxc)]
    {
        let _ = (shader, entry, profile);
        None
    }
}

#[cfg(incular_d3d11)]
fn validate_shader_model_5(stem: &str, module: &naga::Module) {
    use native_shaders::tests;

    let shader = tests::ALL_SHADERS
        .iter()
        .find(|(name, _)| *name == stem)
        .unwrap_or_else(|| panic!("missing native shader record: {stem}"))
        .1;
    let source = tests::fallback_source(stem);
    for entry in &module.entry_points {
        let profile = match entry.stage {
            naga::ShaderStage::Vertex => c"vs_5_0",
            naga::ShaderStage::Fragment => c"ps_5_0",
            naga::ShaderStage::Compute => c"cs_5_0",
            stage => panic!("unsupported native shader stage {stage:?}"),
        };
        let name = std::ffi::CString::new(entry.name.as_str()).unwrap();
        let fresh = tests::fxc::compile(&source, &name, profile)
            .unwrap_or_else(|error| panic!("{stem}.{}: {error}", entry.name));
        let embedded = embedded(shader, &name, profile);
        assert_eq!(
            embedded.is_some(),
            cfg!(not(incular_runtime_fxc)),
            "{stem}.{}: shader must include its FXC artifact exactly when built on Windows",
            entry.name
        );
        if let Some(embedded) = embedded {
            assert!(
                fresh == embedded,
                "{stem}.{}: precompiled vs fallback FXC mismatch",
                entry.name
            );
        }
    }
}
