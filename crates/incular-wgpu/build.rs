#[allow(
    dead_code,
    unexpected_cfgs,
    reason = "the renderer reads more of these tables, and sets `incular_d3d11` only for itself"
)]
#[path = "src/bind_layouts.rs"]
mod bind_layouts;
#[cfg(feature = "dx12")]
mod dxil;
#[cfg(feature = "metal")]
mod metallib;
#[cfg(any(feature = "dx12", feature = "metal"))]
mod precompile;
#[path = "src/shader_dictionary.rs"]
mod shader_dictionary;
mod shader_source;

use std::fmt::Write as _;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(incular_d3d11)");
    println!("cargo:rustc-check-cfg=cfg(incular_runtime_fxc)");
    println!("cargo:rustc-check-cfg=cfg(incular_precompiled)");
    let web = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32");
    let native = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var_os("CARGO_FEATURE_D3D11").is_some()
        && ["DX12", "VULKAN", "GL", "GPU_PROFILING"]
            .iter()
            .all(|name| env::var_os(format!("CARGO_FEATURE_{name}")).is_none());
    if native {
        println!("cargo:rustc-cfg=incular_d3d11");
        // Only a build host without FXC leaves compiling to the app.
        if cfg!(not(windows)) {
            println!("cargo:rustc-cfg=incular_runtime_fxc");
        }
    }
    // wgpu's DX12 backend runs on Windows unless native Direct3D 11 replaces it.
    #[cfg(feature = "dx12")]
    let mut dx12 = (env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && !native)
        .then(dxil::Precompiler::new);
    // wgpu's Metal backend runs on Apple platforms.
    #[cfg(feature = "metal")]
    let mut metal = (env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple"))
        .then(metallib::Precompiler::new);
    // The renderer looks precompiled pipelines up when a backend has them.
    #[cfg(feature = "dx12")]
    let precompiled = dx12.is_some();
    #[cfg(not(feature = "dx12"))]
    let precompiled = false;
    #[cfg(feature = "metal")]
    let precompiled = precompiled || metal.is_some();
    if precompiled {
        println!("cargo:rustc-cfg=incular_precompiled");
    }
    // Read by dependents as `DEP_INCULAR_WGPU_D3D11` and `DEP_INCULAR_WGPU_OUT_DIR`.
    println!("cargo::metadata=d3d11={}", u8::from(native));
    let source_dir = PathBuf::from("src/shaders");
    println!("cargo:rerun-if-changed={}", source_dir.display());
    println!("cargo:rerun-if-changed=src/soft_clip.wgsl");
    println!("cargo:rerun-if-changed=src/slot_table.wgsl");
    println!("cargo:rerun-if-changed=src/clip_math.wgsl");
    println!("cargo:rerun-if-changed=src/artistic_blend.wgsl");
    println!("cargo:rerun-if-changed=src/image_mitchell.wgsl");
    println!("cargo:rerun-if-changed=src/image_sampling.wgsl");
    println!("cargo:rerun-if-changed=src/path_color.wgsl");
    println!("cargo:rerun-if-changed=src/gradient_sample.wgsl");
    println!("cargo:rerun-if-changed=src/gradient_geometry.wgsl");
    println!("cargo:rerun-if-changed=src/gradient_dither.wgsl");
    println!("cargo:rerun-if-changed=src/convex_scan_coverage.wgsl");
    println!("cargo:rerun-if-changed=src/color_filter_math.wgsl");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR"));
    println!("cargo::metadata=out_dir={}", output.display());
    let mut paths: Vec<_> = fs::read_dir(&source_dir)
        .expect("built-in shader directory")
        .map(|entry| entry.expect("shader directory entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "wgsl")
        })
        .collect();
    paths.sort();
    println!("cargo:rerun-if-changed=src/image_single.wgsl");
    let mut modules = Vec::new();
    if !native {
        println!("cargo:rerun-if-changed=src/renderer/indirect_glyphs.wgsl");
        println!("cargo:rerun-if-changed=src/tile_raster.wgsl");
        for (name, source) in [
            ("IMAGE_INDEXED", shader_source::image_table(true, web)),
            ("IMAGE_FIXED", shader_source::image_table(false, web)),
            (
                "INDIRECT_GLYPHS",
                include_str!("src/renderer/indirect_glyphs.wgsl").to_owned(),
            ),
            (
                "TILE_RASTER",
                include_str!("src/tile_raster.wgsl").to_owned(),
            ),
        ] {
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
            modules.push((
                name.to_owned(),
                postcard::to_allocvec(&module).expect("serialize shader"),
            ));
        }
    }
    #[cfg(feature = "d3d11")]
    let mut native_bindings = String::new();
    // Every entry point's FXC bytecode, so apps skip runtime compiles.
    #[cfg(feature = "d3d11")]
    let mut native_test_bindings = String::new();
    for path in paths {
        let base = fs::read_to_string(&path).expect("read built-in shader");
        let name = path
            .file_stem()
            .expect("shader stem")
            .to_str()
            .expect("UTF-8 shader name");
        let base = shader_source::with_slots(
            name,
            shader_source::with_shared_functions(name, base),
            native,
        );
        #[cfg(feature = "d3d11")]
        if native && !matches!(name, "bootstrap_shader" | "raw_image_mip_shader") {
            let (hlsl, entries) = direct3d_shader(&base);
            fs::write(output.join(format!("{name}.hlsl")), &hlsl).expect("write D3D11 shader");
            write_payload(&output, &format!("{name}.hlsl"), hlsl.as_bytes());
            let mut precompiled = String::new();
            precompile(&output, name, &hlsl, &entries, &mut precompiled);
            let binding = name.to_ascii_uppercase();
            writeln!(
                native_bindings,
                r#"pub(crate) const {binding}: Shader = Shader::new(
    include_bytes!(concat!(env!("OUT_DIR"), "/{name}.hlsl.deflate")),
    &[
{precompiled}    ],
);"#
            )
            .expect("write D3D11 shader binding");
            writeln!(native_test_bindings, r#"    ("{name}", {binding}),"#)
                .expect("write D3D11 test shader binding");
        }
        let source = shader_source::with_soft_clip(name, base, native, web);
        let module = naga::front::wgsl::parse_str(&source).unwrap_or_else(|error| {
            panic!("{}: {}", path.display(), error.emit_to_string(&source))
        });
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        #[cfg(feature = "dx12")]
        if let Some(dx12) = &mut dx12 {
            dx12.add(&output, name, &module, &info);
        }
        #[cfg(feature = "metal")]
        if let Some(metal) = &mut metal {
            metal.add(&output, name, &module, &info);
        }
        #[cfg(not(any(feature = "dx12", feature = "metal")))]
        let _ = info;
        modules.push((
            name.to_owned(),
            postcard::to_allocvec(&module).expect("serialize shader"),
        ));
    }
    #[cfg(feature = "d3d11")]
    if native {
        fs::write(
            output.join("d3d11_shader_manifest.rs"),
            format!(
                "pub(crate) const HAS_FXC: bool = {};\npub(crate) const ALL_SHADERS: &[(&str, Shader)] = &[\n{native_test_bindings}];",
                cfg!(windows)
            ),
        )
        .expect("write D3D11 shader manifest");
        fs::write(output.join("d3d11_shaders.rs"), native_bindings)
            .expect("write D3D11 shader bindings");
    }
    #[cfg(feature = "dx12")]
    if let Some(dx12) = dx12 {
        dx12.finish(&output);
    }
    #[cfg(feature = "metal")]
    if let Some(metal) = metal {
        metal.finish(&output);
    }
    embed_modules(&output, &modules);
}

/// Encode modules independently with one immutable history where it helps.
/// This never changes the native bytecode or requires eager inflation.
fn embed_modules(output: &Path, modules: &[(String, Vec<u8>)]) {
    use shader_dictionary::{MAX_DICTIONARY, MAX_MODULE, PLAIN_V1, SEEDED_V1};
    let seed = &modules
        .iter()
        .find(|(name, _)| name == "composite_shader")
        .expect("composite shader supplies a portable dictionary")
        .1;
    // Leave 8 KiB of the DEFLATE window for differing preambles before
    // the shared shader functions. Keeping the entire composite module
    // pushes those matches out of reach in the larger image/path modules.
    const SEED_PREFIX: usize = MAX_DICTIONARY - 8 * 1024;
    let dictionary = &seed[..seed.len().min(SEED_PREFIX)];
    let choices: Vec<_> = modules
        .iter()
        .map(|(name, raw)| {
            assert!(
                !raw.is_empty() && raw.len() <= MAX_MODULE,
                "{name}: serialized shader must fit the bounded decoder"
            );
            let plain = miniz_oxide::deflate::compress_to_vec(raw, 9);
            let seeded = encode_with_history(raw, dictionary);
            (plain, seeded)
        })
        .collect();
    let plain_size = choices.iter().map(|(plain, _)| plain.len()).sum::<usize>();
    let mixed_size = dictionary.len()
        + choices
            .iter()
            .map(|(plain, seeded)| plain.len().min(seeded.len()))
            .sum::<usize>();
    let dictionary = if mixed_size < plain_size {
        dictionary
    } else {
        &[]
    };
    fs::write(output.join("shader_dictionary.bin"), dictionary).expect("write shader dictionary");
    let mut bindings = String::from(
        "const NAGA_DICTIONARY: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/shader_dictionary.bin\"));\n",
    );
    for ((name, raw), (plain, seeded)) in modules.iter().zip(choices) {
        let (tag, stream) = if !dictionary.is_empty() && seeded.len() < plain.len() {
            (SEEDED_V1, seeded)
        } else {
            (PLAIN_V1, plain)
        };
        let mut payload = Vec::with_capacity(9 + stream.len());
        payload.push(tag);
        payload.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        payload.extend_from_slice(&miniz_oxide::mz_adler32_oxide(1, raw).to_le_bytes());
        payload.extend_from_slice(&stream);
        let (decoded, offset) =
            shader_dictionary::inflate(&payload, dictionary).expect("inflate generated shader");
        assert_eq!(&decoded[offset..], raw, "{name}: shader payload changed");
        fs::write(output.join(format!("{name}.naga.deflate")), payload)
            .expect("write shader payload");
        writeln!(
            bindings,
            "pub(crate) const {}: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.naga.deflate\"));",
            name.to_ascii_uppercase()
        )
        .expect("write shader binding");
    }
    fs::write(output.join("built_in_shaders.rs"), bindings).expect("write shader bindings");
}

fn encode_with_history(raw: &[u8], dictionary: &[u8]) -> Vec<u8> {
    use miniz_oxide::deflate::core::{
        CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
    };
    let mut encoder = CompressorOxide::new(create_comp_flags_from_zip_params(9, -15, 0));
    let mut prefix = vec![0; dictionary.len() + 1024];
    let (status, read, written) = compress(&mut encoder, dictionary, &mut prefix, TDEFLFlush::Sync);
    assert_eq!((status, read), (TDEFLStatus::Okay, dictionary.len()));
    // The documented sync flush emits an empty byte-aligned stored block
    // without clearing the history (full flush would clear the history).
    // Discard the prefix and embed just the aligned continuation block(s).
    assert!(prefix[..written].ends_with(&[0, 0, 0xff, 0xff]));
    let mut output = vec![0; raw.len() + 1024];
    let (status, read, written) = compress(&mut encoder, raw, &mut output, TDEFLFlush::Finish);
    assert_eq!((status, read), (TDEFLStatus::Done, raw.len()));
    output.truncate(written);
    output
}

#[cfg(feature = "d3d11")]
fn write_payload(output: &Path, name: &str, raw: &[u8]) {
    let size = u32::try_from(raw.len()).expect("built-in shader size fits u32");
    let compressed = miniz_oxide::deflate::compress_to_vec(raw, 9);
    assert_eq!(
        miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, raw.len())
            .expect("inflate generated shader"),
        raw,
        "{name}: shader payload must round-trip"
    );
    let mut payload = Vec::with_capacity(4 + compressed.len());
    payload.extend_from_slice(&size.to_le_bytes());
    payload.extend_from_slice(&compressed);
    fs::write(output.join(format!("{name}.deflate")), payload)
        .expect("write compressed shader payload");
}

/// The Shader Model 5 HLSL of `source`, and each entry point with whether
/// it is a vertex stage.
#[cfg(feature = "d3d11")]
fn direct3d_shader(source: &str) -> (String, Vec<(String, bool)>) {
    use naga_d3d11::{
        back::hlsl,
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };
    let module = wgsl::parse_str(source).expect("shader is compatible with Shader Model 5");
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .expect("valid Shader Model 5 module");
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V5_0,
        ..Default::default()
    };
    let mut output = String::new();
    let reflection = hlsl::Writer::new(&mut output, &options)
        .write(&module, &info, None)
        .expect("translate built-in shader to HLSL");
    for (entry, name) in module.entry_points.iter().zip(reflection.entry_point_names) {
        assert_eq!(
            name.as_deref().ok(),
            Some(entry.name.as_str()),
            "stable shader entry point"
        );
    }
    let entries = module
        .entry_points
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                entry.stage == naga_d3d11::ShaderStage::Vertex,
            )
        })
        .collect();
    (output, entries)
}

/// Compiles every entry point of `hlsl` with FXC, exactly as the renderer
/// would at runtime (same profiles and flags, so the bytecode and pixels are
/// identical), and lists the results in `table`. FXC ships only with
/// Windows: on other build hosts nothing is listed and the renderer
/// compiles at runtime as before.
#[cfg(feature = "d3d11")]
fn precompile(
    output: &std::path::Path,
    name: &str,
    hlsl: &str,
    entries: &[(String, bool)],
    table: &mut String,
) {
    #[cfg(windows)]
    for (entry, vertex) in entries {
        let profile = if *vertex { "vs_5_0" } else { "ps_5_0" };
        let fxc_profile = std::ffi::CString::new(profile).expect("shader profile");
        let entry_name = std::ffi::CString::new(entry.as_str()).expect("entry point name");
        let code = fxc::compile(hlsl.as_bytes(), &entry_name, &fxc_profile)
            .unwrap_or_else(|error| panic!("{name}::{entry}: {error}"));
        let file = format!("{name}.{entry}.dxbc");
        write_payload(output, &file, &code);
        writeln!(
            table,
            r#"        (c"{entry}", c"{profile}", include_bytes!(concat!(env!("OUT_DIR"), "/{file}.deflate"))),"#
        )
        .expect("write to String");
    }
    #[cfg(not(windows))]
    let _ = (output, name, hlsl, entries, table);
}

/// A minimal binding to the system FXC (`d3dcompiler_47.dll`), the same
/// compiler the renderer calls at runtime.
#[cfg(all(windows, feature = "d3d11"))]
mod fxc {
    use std::ffi::{CStr, c_void};

    #[repr(C)]
    struct BlobVtbl {
        _query_interface: usize,
        _add_ref: usize,
        release: unsafe extern "system" fn(*mut Blob) -> u32,
        buffer_pointer: unsafe extern "system" fn(*mut Blob) -> *mut c_void,
        buffer_size: unsafe extern "system" fn(*mut Blob) -> usize,
    }
    #[repr(C)]
    struct Blob {
        vtbl: *const BlobVtbl,
    }

    #[link(name = "d3dcompiler")]
    unsafe extern "system" {
        #[allow(clippy::too_many_arguments)]
        fn D3DCompile(
            source: *const c_void,
            source_len: usize,
            source_name: *const i8,
            defines: *const c_void,
            include: *mut c_void,
            entry: *const i8,
            target: *const i8,
            flags1: u32,
            flags2: u32,
            code: *mut *mut Blob,
            errors: *mut *mut Blob,
        ) -> i32;
    }

    /// Copies a blob's bytes and releases it.
    fn take(blob: *mut Blob) -> Vec<u8> {
        // SAFETY: `blob` is a live ID3DBlob returned by D3DCompile; its
        // buffer stays valid until the Release below.
        unsafe {
            let vtbl = &*(*blob).vtbl;
            let data = (vtbl.buffer_pointer)(blob).cast::<u8>();
            let bytes = std::slice::from_raw_parts(data, (vtbl.buffer_size)(blob)).to_vec();
            (vtbl.release)(blob);
            bytes
        }
    }

    pub(crate) fn compile(source: &[u8], entry: &CStr, profile: &CStr) -> Result<Vec<u8>, String> {
        let (mut code, mut errors) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: the source slice and C strings outlive the call, and the
        // out pointers are valid. Flags are 0, as in the renderer.
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                entry.as_ptr(),
                profile.as_ptr(),
                0,
                0,
                &mut code,
                &mut errors,
            )
        };
        let messages = (!errors.is_null()).then(|| take(errors));
        if result < 0 || code.is_null() {
            let text = messages.map(|m| String::from_utf8_lossy(&m).into_owned());
            return Err(format!(
                "D3DCompile failed ({result:#x}): {}",
                text.unwrap_or_default()
            ));
        }
        Ok(take(code))
    }
}
