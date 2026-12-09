use std::path::Path;

#[allow(dead_code)]
#[path = "../src/built_in_shaders.rs"]
mod built_in_shaders;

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
        let bytes = std::fs::read(Path::new(env!("OUT_DIR")).join(format!("{stem}.naga"))).unwrap();
        let decoded: naga::Module = postcard::from_bytes(&bytes).unwrap();
        assert!(
            postcard::to_allocvec(&parsed).unwrap() == postcard::to_allocvec(&decoded).unwrap(),
            "{stem}: embedded IR must retain the full assembled source module"
        );
        #[cfg(incular_d3d11)]
        if !matches!(stem, "bootstrap_shader" | "raw_image_mip_shader") {
            validate_shader_model_5(stem, &decoded);
        }
        #[cfg(not(incular_d3d11))]
        if let Some(device) = &device {
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(stem),
                source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(decoded)),
            });
            assert!(pollster::block_on(scope.pop()).is_none(), "{stem}");
        }
        count += 1;
    }
    assert_eq!(count, 21, "all renderer and bootstrap shaders are covered");
    // Exercise the production decoder as well as the file-by-file checks.
    assert!(matches!(
        built_in_shaders::decode(built_in_shaders::BOOTSTRAP_SHADER),
        wgpu::ShaderSource::Naga(_)
    ));
}

#[cfg(incular_d3d11)]
fn validate_shader_model_5(stem: &str, module: &naga::Module) {
    use std::ffi::CString;
    use windows::{Win32::Graphics::Direct3D::Fxc::D3DCompile, core::PCSTR};

    let path = Path::new(env!("OUT_DIR")).join(format!("{stem}.hlsl"));
    let source = std::fs::read(path).unwrap();
    for entry in &module.entry_points {
        let profile = match entry.stage {
            naga::ShaderStage::Vertex => c"vs_5_0",
            naga::ShaderStage::Fragment => c"ps_5_0",
            naga::ShaderStage::Compute => c"cs_5_0",
            stage => panic!("unsupported native shader stage {stage:?}"),
        };
        let name = CString::new(entry.name.as_str()).unwrap();
        let mut bytecode = None;
        let mut diagnostics = None;
        // SAFETY: The source and C strings outlive the call. Both output
        // pointers reference valid local COM option slots.
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                PCSTR(name.as_ptr().cast()),
                PCSTR(profile.as_ptr().cast()),
                0,
                0,
                &mut bytecode,
                Some(&mut diagnostics),
            )
        };
        if let Err(error) = result {
            let message = diagnostics.as_ref().map(|blob| {
                // SAFETY: This COM blob owns the complete diagnostic byte
                // buffer and stays alive until the diagnostic is reported.
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        blob.GetBufferPointer().cast::<u8>(),
                        blob.GetBufferSize(),
                    )
                };
                String::from_utf8_lossy(bytes)
            });
            panic!("{stem}.{}: {error} {message:?}", entry.name);
        }
        assert!(
            bytecode.is_some(),
            "{stem}.{} returned no bytecode",
            entry.name
        );
    }
}
