//! Real (small) linked program fixtures. Cross link no_std objects with
//! rust-lld; no Apple SDK, Windows SDK, Android NDK or device is needed for
//! these *file-format* checks. Set INCULAR_REQUIRE_SYMBOL_FIXTURES=1 to make
//! missing fixture toolchains a failure instead of a reported skip.
use incular_cli::symbols::{self, Strip, archive, report};
use object::{Object, ObjectSymbol};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const SOURCE: &str = r#"#![no_std]
#[unsafe(no_mangle)]
pub extern "C" fn crash_fixture(n: i32) -> i32 {
    core::hint::black_box(n + 7)
}
"#;

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn required() -> bool {
    std::env::var_os("INCULAR_REQUIRE_SYMBOL_FIXTURES").is_some()
}
fn available(command: &mut Command) -> bool {
    let usable = command.output().is_ok_and(|out| out.status.success());
    if !usable {
        assert!(
            !required(),
            "required fixture tool unavailable: {command:?}"
        );
        eprintln!("skip fixture: missing tool {command:?}");
    }
    usable
}

fn tool(name: &str) -> PathBuf {
    std::env::var_os(format!(
        "INCULAR_{}",
        name.replace('-', "_").to_ascii_uppercase()
    ))
    .map(PathBuf::from)
    .unwrap_or_else(|| name.into())
}

fn run(command: &mut Command) {
    let out = command
        .output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        out.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn text(command: &mut Command) -> String {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn target_available(target: &str) -> bool {
    let out = Command::new("rustc")
        .args(["--print", "target-libdir", "--target", target])
        .output()
        .unwrap();
    let exists =
        out.status.success() && Path::new(String::from_utf8_lossy(&out.stdout).trim()).is_dir();
    assert!(exists || !required(), "missing Rust target {target}");
    if !exists {
        eprintln!("skip fixture: rustup target add {target}");
    }
    exists
}

fn lld() -> PathBuf {
    let root = text(Command::new("rustc").args(["--print", "sysroot"]));
    let version = text(Command::new("rustc").arg("-vV"));
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    Path::new(&root)
        .join("lib/rustlib")
        .join(host)
        .join("bin")
        .join(format!("rust-lld{}", std::env::consts::EXE_SUFFIX))
}

fn object(dir: &Path, target: &str, name: &str, source: &str) -> PathBuf {
    object_with_debug(dir, target, name, source, "2")
}

fn object_with_debug(dir: &Path, target: &str, name: &str, source: &str, debug: &str) -> PathBuf {
    let src = dir.join("fixture.rs");
    fs::write(&src, source).unwrap();
    let output = dir.join(name);
    run(Command::new("rustc")
        .args([
            "--crate-type",
            "lib",
            "--target",
            target,
            "--emit=obj",
            "-C",
            &format!("debuginfo={debug}"),
            "-C",
            "panic=abort",
            "-C",
            "opt-level=1",
        ])
        .arg(format!(
            "--remap-path-prefix={}=/incular-symbol-fixture",
            dir.display()
        ))
        .arg(src)
        .arg("-o")
        .arg(&output));
    output
}

fn elf(dir: &Path, target: &str) -> PathBuf {
    let obj = object(dir, target, "fixture.o", SOURCE);
    let image = dir.join("libincular_app.so");
    run(Command::new(lld())
        .args([
            "-flavor",
            "gnu",
            "-shared",
            "--build-id=sha1",
            "-soname",
            "libincular_app.so",
            "-o",
        ])
        .arg(&image)
        .arg(obj));
    image
}

fn function_offset(image: &Path, base: u64) -> u64 {
    let bytes = fs::read(image).unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    file.symbols()
        .find(|symbol| matches!(symbol.name(), Ok("crash_fixture" | "_crash_fixture")))
        .map_or_else(|| file.entry(), |symbol| symbol.address())
        - base
}

fn resolve(root: &Path, archive: &archive::Archive, offset: u64) -> String {
    let input = format!(
        "version {}\nbuild-id {}\npc 0x{offset:x}\n",
        archive.version(),
        archive.id()
    );
    let result = report::symbolize(root, &report::parse(&input).unwrap());
    assert_eq!(result.unresolved, 0, "{}", result.text);
    assert!(result.text.contains("crash_fixture"), "{}", result.text);
    assert!(
        result.text.contains("fixture.rs:3:") || result.text.contains("fixture.rs:4:"),
        "{}",
        result.text
    );
    result.text
}

#[test]
fn real_elf_split_symbols_and_exact_version_identity() {
    if !target_available("x86_64-unknown-linux-gnu")
        || !available(Command::new(tool("llvm-symbolizer")).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let image = elf(dir.path(), "x86_64-unknown-linux-gnu");
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    assert!(archived.id().starts_with("elf-"));
    let original = fs::read(&image).unwrap();
    let shipped = archive::stripped_copy(
        &image,
        &dir.path().join("output"),
        &archived,
        Strip::Symbols,
        None,
    )
    .unwrap();
    assert_eq!(fs::read(&image).unwrap(), original);
    assert_eq!(symbols::build_id(&shipped).unwrap(), archived.id());
    assert!(
        !object::File::parse(fs::read(shipped).unwrap().as_slice())
            .unwrap()
            .has_debug_symbols()
    );
    let pc = function_offset(&image, archived.base());
    resolve(&root, &archived, pc);
    let alongside = dir.path().join("sibling.so");
    fs::copy(&image, &alongside).unwrap();
    fs::write(dir.path().join("not-a-library.dll"), "do not copy").unwrap();
    let shipped = archive::stripped_copy(
        &image,
        &dir.path().join("output"),
        &archived,
        Strip::Symbols,
        None,
    )
    .unwrap();
    symbols::copy_runtime_libraries(&image, &shipped).unwrap();
    assert_eq!(
        fs::read(shipped.with_file_name("sibling.so")).unwrap(),
        original
    );
    assert!(!shipped.with_file_name("not-a-library.dll").exists());
    assert!(
        !object::File::parse(fs::read(&shipped).unwrap().as_slice())
            .unwrap()
            .has_debug_symbols()
    );

    let repeated = archive::store(&root, "1.0.0", &image, None).unwrap();
    assert_eq!(archived.directory(), repeated.directory());
    archive::store(&root, "2.0.0", &image, None).unwrap();
    assert!(
        archive::find(&root, None, archived.id())
            .unwrap_err()
            .to_string()
            .contains("several versions")
    );
    assert!(archive::find(&root, Some("3.0.0"), archived.id()).is_err());
    assert!(archive::find(&root, Some("1.0.0"), "elf-00000000").is_err());
    assert!(archive::find(&root, Some("../2.0.0"), archived.id()).is_err());
    assert!(report::parse("build-id elf-../../secret\npc 0x1").is_err());

    let path = archived.directory().join("manifest.json");
    let original_manifest = fs::read(&path).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&original_manifest).unwrap();
    manifest["base"] = serde_json::json!(12345);
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(archive::find(&root, Some("1.0.0"), archived.id()).is_err());
    manifest["symbol"] = serde_json::json!("../outside.debug");
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(archive::find(&root, Some("1.0.0"), archived.id()).is_err());
    fs::write(&path, original_manifest).unwrap();
    fs::write(archived.symbol(), b"corrupted").unwrap();
    assert!(archive::find(&root, Some("1.0.0"), archived.id()).is_err());
    assert!(
        archive::store(&root, "1.0.0", &image, None).is_err(),
        "never overwrite corrupted existing archive"
    );
    assert_eq!(fs::read(archived.symbol()).unwrap(), b"corrupted");
}

#[cfg(unix)]
#[test]
fn archive_rejects_version_and_symbol_symlinks() {
    use std::os::unix::fs::symlink;
    if !target_available("x86_64-unknown-linux-gnu") {
        return;
    }
    let dir = temp();
    let image = elf(dir.path(), "x86_64-unknown-linux-gnu");
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    symlink(root.join("1.0.0"), root.join("2.0.0")).unwrap();
    assert!(archive::find(&root, Some("2.0.0"), archived.id()).is_err());
    let external = dir.path().join("outside.debug");
    fs::rename(archived.symbol(), &external).unwrap();
    symlink(&external, archived.symbol()).unwrap();
    assert!(archive::find(&root, Some("1.0.0"), archived.id()).is_err());
    assert!(external.exists());
}

#[test]
fn real_android_elf_and_aab_zip_symbol_entries() {
    if !target_available("aarch64-linux-android")
        || !available(Command::new(tool("llvm-symbolizer")).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let image = elf(dir.path(), "aarch64-linux-android");
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.2.0", &image, None).unwrap();
    let pc = function_offset(&image, archived.base());
    let tombstone = format!(
        "#00 pc {pc:016x} /data/app/base/lib/arm64/libincular_app.so (BuildId: {})",
        archived.id().strip_prefix("elf-").unwrap()
    );
    let result = report::symbolize(&root, &report::parse(&tombstone).unwrap());
    assert_eq!(result.unresolved, 0, "{}", result.text);
    assert!(
        result.text.contains("fixture.rs:3:") || result.text.contains("fixture.rs:4:"),
        "{}",
        result.text
    );
    let shipped = archive::stripped_copy(
        &image,
        &dir.path().join("output"),
        &archived,
        Strip::Symbols,
        None,
    )
    .unwrap();
    let aab = dir.path().join("example.aab");
    let make = |symbols: Option<&Path>, binary: &Path| {
        let mut zip = ZipWriter::new(fs::File::create(&aab).unwrap());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("base/lib/arm64-v8a/libincular_app.so", options)
            .unwrap();
        zip.write_all(&fs::read(binary).unwrap()).unwrap();
        if let Some(symbols) = symbols {
            zip.start_file("BUNDLE-METADATA/com.android.tools.build.debugsymbols/arm64-v8a/libincular_app.so.dbg", options).unwrap();
            zip.write_all(&fs::read(symbols).unwrap()).unwrap();
        }
        zip.finish().unwrap();
    };
    let ids = [("arm64-v8a".to_owned(), archived.id().to_owned())];
    make(Some(&archived.symbol()), &shipped);
    symbols::verify_android_bundle(&aab, "libincular_app.so", &ids).unwrap();
    make(None, &shipped);
    assert!(symbols::verify_android_bundle(&aab, "libincular_app.so", &ids).is_err());
    // Fallback when symbol extraction was unavailable still validates the
    // actual AAB and the linked identity, without needing Play metadata.
    let fallback = [(
        "arm64-v8a".to_owned(),
        Some(archived.id().to_owned()),
        false,
    )];
    symbols::verify_android_bundle_outputs(&aab, "libincular_app.so", &fallback).unwrap();
    let wrong_fallback = [(
        "arm64-v8a".to_owned(),
        Some("elf-00000000".to_owned()),
        false,
    )];
    assert!(
        symbols::verify_android_bundle_outputs(&aab, "libincular_app.so", &wrong_fallback).is_err()
    );
    let missing = [("x86_64".to_owned(), None, false)];
    assert!(symbols::verify_android_bundle_outputs(&aab, "libincular_app.so", &missing).is_err());
    make(Some(&archived.symbol()), &image);
    assert!(symbols::verify_android_bundle(&aab, "libincular_app.so", &ids).is_err());
    let wrong = [("arm64-v8a".to_owned(), "elf-00000000".to_owned())];
    make(Some(&archived.symbol()), &shipped);
    assert!(symbols::verify_android_bundle(&aab, "libincular_app.so", &wrong).is_err());
}

#[test]
fn real_macho_dsym_uuid_and_apple_ips_image_offsets() {
    if !target_available("aarch64-apple-darwin")
        || !available(Command::new(tool("dsymutil")).arg("--version"))
        || !available(Command::new(tool("llvm-symbolizer")).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let obj = object(dir.path(), "aarch64-apple-darwin", "fixture.o", SOURCE);
    let image = dir.path().join("fixture");
    run(Command::new(lld())
        .args([
            "-flavor",
            "darwin",
            "-arch",
            "arm64",
            "-platform_version",
            "macos",
            "11.0",
            "11.0",
            "-e",
            "_crash_fixture",
            "-o",
        ])
        .arg(&image)
        .arg(obj));
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    assert!(archived.id().starts_with("macho-"));
    assert!(
        archived
            .directory()
            .join("symbols.dSYM/Contents/Info.plist")
            .is_file()
    );
    let pc = function_offset(&image, archived.base());
    resolve(&root, &archived, pc);
    let ips = serde_json::json!({"usedImages":[{"uuid":archived.id().strip_prefix("macho-").unwrap()}],
        "faultingThread":0,"threads":[{"frames":[{"imageIndex":0,"imageOffset":pc}]}]});
    let result = report::symbolize(
        &root,
        &report::parse(&format!("{{\"app_name\":\"fixture\"}}\n{ips}")).unwrap(),
    );
    assert_eq!(result.unresolved, 0, "{}", result.text);
    assert!(
        result.text.contains("fixture.rs:3:") || result.text.contains("fixture.rs:4:"),
        "{}",
        result.text
    );
    let shipped = archive::stripped_copy(
        &image,
        &dir.path().join("output"),
        &archived,
        Strip::Symbols,
        None,
    )
    .unwrap();
    assert_eq!(symbols::build_id(&shipped).unwrap(), archived.id());
}

#[test]
fn real_pe_pdb_guid_age_matches_moved_symbols() {
    if !target_available("x86_64-pc-windows-msvc")
        || !available(Command::new(tool("llvm-symbolizer")).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let image = dir.path().join("fixture.exe");
    let pdb = dir.path().join("fixture.pdb");
    let link = |source: &str| {
        let obj = object_with_debug(
            dir.path(),
            "x86_64-pc-windows-msvc",
            "fixture.obj",
            source,
            "line-tables-only",
        );
        run(Command::new(lld())
            .args([
                "-flavor",
                "link",
                "/entry:crash_fixture",
                "/subsystem:console",
                "/nodefaultlib",
                "/debug:full",
            ])
            .arg(format!("/pdb:{}", pdb.display()))
            .arg(format!("/out:{}", image.display()))
            .arg(obj));
    };
    link(SOURCE);
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    assert!(archived.id().starts_with("pdb-"));
    assert_eq!(archive::pdb_id(&pdb).unwrap(), archived.id());
    let pc = function_offset(&image, archived.base());
    resolve(&root, &archived, pc);
    // Cargo may copy a hashed deps executable/PDB to a friendly app.exe/app.pdb.
    let copied_image = image.with_file_name("app.exe");
    let copied_pdb = image.with_file_name("app.pdb");
    fs::copy(&image, &copied_image).unwrap();
    fs::rename(&pdb, &copied_pdb).unwrap();
    let copied = archive::store(&root, "1.0.1", &copied_image, None).unwrap();
    resolve(&root, &copied, pc);
    fs::rename(&copied_pdb, &pdb).unwrap();
    // Relink the original program and replace its PDB; the archived image
    // must no longer follow the embedded old absolute path.
    link(&SOURCE.replace("n + 7", "n + 23"));
    assert_ne!(symbols::build_id(&image).unwrap(), archived.id());
    resolve(&root, &archived, pc);
    // Wrong sibling PDB cannot be used to archive a new PE.
    fs::copy(archived.symbol(), &pdb).unwrap();
    assert!(archive::store(&root, "2.0.0", &image, None).is_err());
}

fn wasm_index(bytes: &[u8], named: impl Fn(&str) -> bool) -> u32 {
    wasmparser::Parser::new(0)
        .parse_all(bytes)
        .find_map(|payload| {
            if let wasmparser::Payload::CustomSection(section) = payload.unwrap()
                && let wasmparser::KnownCustom::Name(reader) = section.as_known()
            {
                return reader.into_iter().find_map(|part| {
                    if let wasmparser::Name::Function(map) = part.unwrap() {
                        return map.into_iter().find_map(|name| {
                            let name = name.unwrap();
                            named(name.name).then_some(name.index)
                        });
                    }
                    None
                });
            }
            None
        })
        .expect("actual wasm name section contains fixture function")
}

#[test]
fn real_wasm_names_and_exact_content_hash() {
    if !target_available("wasm32-unknown-unknown") {
        return;
    }
    let dir = temp();
    let src = dir.path().join("fixture.rs");
    fs::write(&src, SOURCE.replace("#![no_std]\n", "")).unwrap();
    let image = dir.path().join("fixture.wasm");
    run(Command::new("rustc")
        .args([
            "--crate-type",
            "cdylib",
            "--target",
            "wasm32-unknown-unknown",
            "-C",
            "strip=none",
            "-C",
            "opt-level=1",
        ])
        .arg(&src)
        .arg("-o")
        .arg(&image));
    let bytes = fs::read(&image).unwrap();
    let original_names = wasm_index(&bytes, |name| name == "crash_fixture");
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    assert!(archived.id().starts_with("wasm-"));
    let input = format!(
        "build-id {}\n at wasm-function[{original_names}]:0x123",
        archived.id()
    );
    let output = report::symbolize(&root, &report::parse(&input).unwrap());
    assert_eq!(output.unresolved, 0, "{}", output.text);
    assert!(output.text.contains("crash_fixture"));
    fs::write(archived.symbol(), b"\0asmwrong").unwrap();
    assert!(archive::find(&root, None, archived.id()).is_err());
    assert!(report::parse("at wasm-function[5]:0x123").is_err());
}

#[test]
fn actual_bindgen_output_uses_published_function_indices() {
    let bindgen = std::env::var_os("INCULAR_WASM_BINDGEN")
        .map(PathBuf::from)
        .unwrap_or_else(|| "wasm-bindgen".into());
    if !target_available("wasm32-unknown-unknown")
        || !available(Command::new(&bindgen).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let src = dir.path().join("src");
    fs::create_dir(&src).unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"
[package]
name = "symbol-wasm-fixture"
version = "1.0.0"
edition = "2024"
[workspace]
[lib]
crate-type = ["cdylib"]
[dependencies]
wasm-bindgen = "=0.2.126"
"#,
    )
    .unwrap();
    fs::write(
        src.join("lib.rs"),
        r#"
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
pub fn crash_fixture(n: i32) -> i32 { std::hint::black_box(n + 7) }
"#,
    )
    .unwrap();
    let target = dir.path().join("target");
    run(Command::new("cargo")
        .current_dir(dir.path())
        .env("CARGO_TARGET_DIR", &target)
        .args([
            "build",
            "--offline",
            "-j1",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
        ]));
    let original = target.join("wasm32-unknown-unknown/release/symbol_wasm_fixture.wasm");
    let site = dir.path().join("site");
    run(Command::new(bindgen)
        .args([
            "--target",
            "web",
            "--out-name",
            "fixture",
            "--no-typescript",
            "--remove-producers-section",
            "--out-dir",
        ])
        .arg(&site)
        .arg(&original));
    let module = site.join("fixture_bg.wasm");
    let raw_id = symbols::build_id(&original).unwrap();
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &module, None).unwrap();
    assert_ne!(archived.id(), raw_id);
    let bytes = fs::read(&module).unwrap();
    let index = wasm_index(&bytes, |name| name.contains("crash_fixture"));
    let input = format!(
        "build-id {}\n at wasm-function[{index}]:0x123",
        archived.id()
    );
    let decoded = report::symbolize(&root, &report::parse(&input).unwrap());
    assert_eq!(decoded.unresolved, 0, "{}", decoded.text);
    assert!(decoded.text.contains("crash_fixture"));
    assert!(archive::find(&root, None, &raw_id).is_err());
}

#[test]
fn malformed_and_bounded_reports_are_rejected() {
    assert!(report::parse(&"x".repeat(1024 * 1024 + 1)).is_err());
    assert!(report::parse("pc 0x1234").is_err());
    assert!(report::parse("build-id elf-00000000\nwasm-function 5").is_err());
    assert!(report::parse("build-id elf-00000000\npc 0x10000000000000000").is_err());
    assert!(report::parse("#00 pc 00000010 /system/lib64/libc.so").is_err());
    let many = format!("build-id elf-00000000\n{}", "pc 0x01\n".repeat(257));
    assert!(report::parse(&many).is_err());
    let cli = incular_cli::cli::Cli::from_args([
        "cargo-incular",
        "symbolize",
        "report.txt",
        "--package",
        "app",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        incular_cli::cli::Command::Symbolize(_)
    ));
}

#[test]
fn native_pdb_information_reader_rejects_bad_msf_layouts() {
    const BLOCK: usize = 512;
    let dir = temp();
    let path = dir.path().join("fixture.pdb");
    let mut valid = vec![0; BLOCK * 7];
    valid[..32].copy_from_slice(b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0");
    let put = |bytes: &mut [u8], at: usize, value: u32| {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    };
    // Superblock, free page maps, directory map, directory, info, DBI.
    for (offset, value) in [(32, 512), (36, 1), (40, 7), (44, 28), (52, 3)] {
        put(&mut valid, offset, value);
    }
    put(&mut valid, BLOCK * 3, 4);
    let directory = [4, 0, 28, u32::MAX, 64, 5, 6];
    for (index, word) in directory.into_iter().enumerate() {
        put(&mut valid, BLOCK * 4 + index * 4, word);
    }
    put(&mut valid, BLOCK * 5, 20000404);
    put(&mut valid, BLOCK * 5 + 8, 7);
    valid[BLOCK * 5 + 12..BLOCK * 5 + 28].copy_from_slice(&[
        0x12, 0x34, 0x56, 0x78, 0x01, 0x02, 0x03, 0x04, 5, 6, 7, 8, 9, 10, 11, 12,
    ]);
    fs::write(&path, &valid).unwrap();
    assert_eq!(
        archive::pdb_id(&path).unwrap(),
        "pdb-785634120201040305060708090a0b0c-7"
    );
    for (offset, bad) in [
        (32, 0),
        (32, 513),
        (40, u32::MAX),
        (44, u32::MAX),
        (44, 24),
        (52, 7),
        (BLOCK * 3, 8),
        (BLOCK * 3, 3),
        (BLOCK * 4, u32::MAX),
        (BLOCK * 4 + 8, u32::MAX),
        (BLOCK * 4 + 8, u32::MAX - 1),
        (BLOCK * 4 + 20, 7),
        (BLOCK * 4 + 24, 5),
        (BLOCK * 5 + 8, 0),
    ] {
        let mut altered = valid.clone();
        put(&mut altered, offset, bad);
        fs::write(&path, altered).unwrap();
        assert!(
            archive::pdb_id(&path).is_err(),
            "accepted invalid word {offset} = {bad}"
        );
    }
    for length in [31, 55, BLOCK * 5, valid.len() - 1] {
        fs::write(&path, &valid[..length]).unwrap();
        assert!(
            archive::pdb_id(&path).is_err(),
            "accepted truncated PDB at {length}"
        );
    }
}

/// A real Cargo compiler/linker, with a PATH containing only the tools it
/// needs. Rust's sysroot probe sees a model of a toolchain without the
/// optional LLVM component, while Cargo uses the actual rustc executable.
/// The Cargo shim only records the received environment and delegates.
#[cfg(target_os = "linux")]
struct ReleaseCli {
    dir: tempfile::TempDir,
    bin: PathBuf,
    cargo: PathBuf,
    rustc: PathBuf,
    log: PathBuf,
}

#[cfg(target_os = "linux")]
impl ReleaseCli {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(dir.path().join("src")).unwrap();
        let sysroot = text(Command::new("rustc").args(["--print", "sysroot"]));
        let rustc = Path::new(&sysroot).join("bin/rustc");
        let real_cargo = Path::new(&sysroot).join("bin/cargo");
        let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
        let script = |name: &str, body: &str| {
            let path = bin.join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        // Real compiler driver and linker, not fake Cargo artifacts.
        for name in ["cc", "gcc", "as", "ld", "ar", "strip"] {
            let found = Command::new("sh")
                .args(["-c", &format!("command -v {name}")])
                .output()
                .unwrap();
            if found.status.success() {
                let executable = String::from_utf8(found.stdout).unwrap();
                script(
                    name,
                    &format!("exec {} \"$@\"", quote(Path::new(executable.trim()))),
                );
            }
        }
        script(
            "rustc",
            &format!(
                "if [ \"$*\" = '--print sysroot' ]; then printf '%s\\n' {}; else exec {} \"$@\"; fi",
                quote(&dir.path().join("without-llvm-tools")),
                quote(&rustc)
            ),
        );
        let log = dir.path().join("cargo.log");
        let cargo = script(
            "cargo",
            &format!(
                "printf '%s|%s|%s|%s|%s\\n' \"$*\" \"${{CARGO_PROFILE_RELEASE_DEBUG-unset}}\" \"${{CARGO_PROFILE_RELEASE_STRIP-unset}}\" \"${{CARGO_PROFILE_DIST_DEBUG-unset}}\" \"${{CARGO_PROFILE_DIST_STRIP-unset}}\" >> {}\nexec {} \"$@\"",
                quote(&log),
                quote(&real_cargo)
            ),
        );
        fs::write(
            dir.path().join("Cargo.toml"),
            r#"[package]
name = "symbol_cli_fixture"
version = "1.0.0"
edition = "2024"
[workspace]
[profile.release]
strip = "debuginfo"
[profile.dist]
inherits = "release"
strip = "symbols"
opt-level = "s"
lto = "fat"
codegen-units = 1
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("Incular.toml"),
            "[app]\nname = \"Symbols fixture\"\nid = \"com.example.symbols\"\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("src/main.rs"),
            include_str!("fixtures/line_tables_example.rs"),
        )
        .unwrap();
        Self {
            dir,
            bin,
            cargo,
            rustc,
            log,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-incular"));
        command
            .args(args)
            .current_dir(self.dir.path())
            .env("PATH", &self.bin)
            .env("CARGO", &self.cargo)
            .env("RUSTC", &self.rustc)
            .env("CARGO_TARGET_DIR", self.dir.path().join("target"))
            .env("CARGO_BUILD_JOBS", "1")
            .env_remove("INCULAR_SYMBOLS")
            .env_remove("INCULAR_LLVM_OBJCOPY")
            .env_remove("CARGO_PROFILE_RELEASE_DEBUG")
            .env_remove("CARGO_PROFILE_RELEASE_STRIP")
            .env_remove("CARGO_PROFILE_DIST_DEBUG")
            .env_remove("CARGO_PROFILE_DIST_STRIP")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RUSTC_WRAPPER")
            .env_remove("RUSTC_WORKSPACE_WRAPPER");
        command
    }

    fn verify_normal_output(&self, profile: &str) {
        let executable = self
            .dir
            .path()
            .join(format!("target/{profile}/symbol_cli_fixture"));
        assert!(executable.is_file());
        assert!(
            !object::File::parse(fs::read(executable).unwrap().as_slice())
                .unwrap()
                .has_debug_symbols()
        );
        assert!(!self.dir.path().join("target/incular/.symbols").exists());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn actual_dist_cli_without_llvm_tools_warns_and_keeps_normal_build() {
    let cli = ReleaseCli::new();
    let output = cli
        .command(&["build", "--dist", "--offline"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr
            .matches("warning: crash symbols not archived")
            .count(),
        1,
        "{stderr}"
    );
    assert!(
        stderr.contains("llvm-objcopy unavailable")
            && stderr.contains("rustup component add llvm-tools-preview"),
        "{stderr}"
    );
    let log = fs::read_to_string(&cli.log).unwrap();
    let builds = log
        .lines()
        .filter(|line| line.starts_with("build "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 1, "{log}");
    assert!(
        builds[0].contains("--profile dist") && builds[0].ends_with("|unset|unset|unset|unset"),
        "{log}"
    );
    cli.verify_normal_output("dist");
}

#[cfg(target_os = "linux")]
#[test]
fn actual_plain_release_cli_build_and_run_pass_no_symbol_environment() {
    let cli = ReleaseCli::new();
    for args in [
        ["build", "--release", "--offline"],
        ["run", "--release", "--offline"],
    ] {
        let output = cli.command(&args).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!String::from_utf8_lossy(&output.stderr).contains("crash symbols not archived"));
        if args[0] == "run" {
            assert!(String::from_utf8_lossy(&output.stdout).contains("symbol fixture ran"));
        }
    }
    let log = fs::read_to_string(&cli.log).unwrap();
    let builds = log
        .lines()
        .filter(|line| line.starts_with("build ") || line.starts_with("run "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 2, "{log}");
    assert!(
        builds
            .iter()
            .all(|line| line.contains("--release") && line.ends_with("|unset|unset|unset|unset")),
        "{log}"
    );
    cli.verify_normal_output("release");
}

#[cfg(target_os = "linux")]
#[test]
fn actual_dist_cli_missing_elf_identity_falls_back_to_original_strip_policy() {
    let tool = tool("llvm-objcopy");
    if !available(Command::new(&tool).arg("--version")) {
        return;
    }
    // Resolve tools supplied via PATH before hiding them in this fixture.
    let tool = if tool.is_absolute() {
        tool
    } else {
        PathBuf::from(text(
            Command::new("sh").args(["-c", "command -v llvm-objcopy"]),
        ))
    };
    let cli = ReleaseCli::new();
    let output = cli
        .command(&["build", "--dist", "--offline"])
        .env("INCULAR_LLVM_OBJCOPY", tool)
        .env("RUSTFLAGS", "-C link-arg=-Wl,--build-id=none")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        stderr
            .matches("warning: crash symbols not archived")
            .count(),
        1,
        "{stderr}"
    );
    assert!(stderr.contains("ELF has no GNU build ID"), "{stderr}");
    let log = fs::read_to_string(&cli.log).unwrap();
    let builds = log
        .lines()
        .filter(|line| line.starts_with("build "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 2, "{log}");
    assert!(
        builds[0].ends_with("|unset|unset|line-tables-only|none"),
        "{log}"
    );
    assert!(builds[1].ends_with("|unset|unset|unset|unset"), "{log}");
    cli.verify_normal_output("dist");
}

#[test]
fn line_tables_retain_functions_inline_sites_and_file_lines() {
    if !target_available("x86_64-unknown-linux-gnu")
        || !available(Command::new(tool("llvm-symbolizer")).arg("--version"))
    {
        return;
    }
    let dir = temp();
    let source = r#"#![no_std]
#[inline(always)]
fn inlined(value: i32) -> i32 {
    core::hint::black_box(value) + 7
}
#[unsafe(no_mangle)]
pub extern "C" fn crash_fixture(n: i32) -> i32 {
    inlined(n)
}
"#;
    let object = object_with_debug(
        dir.path(),
        "x86_64-unknown-linux-gnu",
        "line.o",
        source,
        "line-tables-only",
    );
    let image = dir.path().join("line");
    run(Command::new(lld())
        .args(["-flavor", "gnu", "--build-id=sha1", "-e", "crash_fixture"])
        .arg("-o")
        .arg(&image)
        .arg(object));
    let root = dir.path().join("archives");
    let archived = archive::store(&root, "1.0.0", &image, None).unwrap();
    let bytes = fs::read(&image).unwrap();
    let binary = object::File::parse(bytes.as_slice()).unwrap();
    let function = binary
        .symbols()
        .find(|symbol| symbol.name() == Ok("crash_fixture"))
        .unwrap();
    let start = function.address() - archived.base();
    // Inline locations need not begin at byte zero. Check the PCs of the
    // actual linked function, not an assumed instruction offset.
    let offsets = (0..function.size().min(128))
        .map(|offset| format!("pc 0x{:x}\n", start + offset))
        .collect::<String>();
    let result = report::symbolize(
        &root,
        &report::parse(&format!(
            "version 1.0.0\nbuild-id {}\n{offsets}",
            archived.id()
        ))
        .unwrap(),
    );
    assert!(result.text.contains("inlined"), "{}", result.text);
    assert!(result.text.contains("crash_fixture"), "{}", result.text);
    assert!(
        result.text.contains("fixture.rs:4:") && result.text.contains("fixture.rs:8:"),
        "{}",
        result.text
    );
}

#[cfg(target_os = "linux")]
#[test]
fn actual_shipping_cli_uses_line_tables_and_keeps_the_exact_shipped_image() {
    let chosen = tool("llvm-objcopy");
    if !available(Command::new(&chosen).arg("--version")) {
        return;
    }
    let chosen = if chosen.is_absolute() {
        chosen
    } else {
        PathBuf::from(text(
            Command::new("sh").args(["-c", "command -v llvm-objcopy"]),
        ))
    };
    let cli = ReleaseCli::new();
    let output = cli
        .command(&["build", "--dist", "--offline"])
        .env("INCULAR_LLVM_OBJCOPY", chosen)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("note: symbols elf-"), "{stderr}");
    let shipped = PathBuf::from(
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    );
    let original = cli.dir.path().join("target/dist/symbol_cli_fixture");
    let id = symbols::build_id(&original).unwrap();
    assert_eq!(symbols::build_id(&shipped).unwrap(), id);
    let bytes = fs::read(&shipped).unwrap();
    assert!(
        !object::File::parse(bytes.as_slice())
            .unwrap()
            .has_debug_symbols()
    );
    let log = fs::read_to_string(&cli.log).unwrap();
    let builds = log
        .lines()
        .filter(|line| line.starts_with("build "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 1, "{log}");
    assert!(
        builds[0].ends_with("|unset|unset|line-tables-only|none"),
        "{log}"
    );
}
