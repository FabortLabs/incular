//! `cargo incular size`: what a program, a package and a folder are made of.

use flate2::{Compression, write::DeflateEncoder};
use incular_cli::size::{self, EmbeddedFiles, LinkerMap, PARTS, Report, crate_of};
use object::{
    Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind, SymbolScope,
    write::{Object, Symbol, SymbolSection},
};
use std::{fs, io::Write as _, path::Path};

const LAYOUT: &str = "_ZN11incular_app6layout17h0123456789abcdefE";
const DROP: &str = "_ZN4core3ptr4drop17h0123456789abcdefE";

/// A program of two Rust functions, one of C, a debug section, and a static
/// named the way `wasm-bindgen` does.
fn program(format: BinaryFormat) -> Vec<u8> {
    let mut object = Object::new(format, Architecture::Aarch64, Endianness::Little);
    let text = object.section_id(object::write::StandardSection::Text);
    object.append_section_data(text, &[1; 1000], 4);
    let data = object.section_id(object::write::StandardSection::ReadOnlyData);
    object.append_section_data(data, &[2; 300], 4);
    let debug = object.add_section(
        b"__DWARF".to_vec(),
        b".debug_info".to_vec(),
        SectionKind::Debug,
    );
    object.append_section_data(debug, &[3; 5000], 1);
    let symbols = [
        (LAYOUT, text, SymbolKind::Text, 0, 600),
        (DROP, text, SymbolKind::Text, 600, 300),
        ("memcpy", text, SymbolKind::Text, 900, 100),
        (
            "incular_app[123456789abcdef]::TABLE",
            data,
            SymbolKind::Data,
            0,
            200,
        ),
    ];
    for (name, section, kind, value, size) in symbols {
        object.add_symbol(Symbol {
            name: name.into(),
            value,
            size,
            kind,
            scope: SymbolScope::Linkage,
            weak: false,
            section: SymbolSection::Section(section),
            flags: SymbolFlags::None,
        });
    }
    object.write().unwrap()
}

/// A zip file of `(path, contents, packed)`.
fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let (mut archive, mut list) = (Vec::new(), Vec::new());
    for (path, contents, packed) in files {
        let mut data = contents.to_vec();
        if *packed {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(contents).unwrap();
            data = encoder.finish().unwrap();
        }
        let offset = archive.len() as u32;
        // Method, time and date, checksum, sizes, and the lengths of the name
        // and of what may follow it.
        let mut about = vec![if *packed { 8 } else { 0 }, 0];
        about.extend([0; 8]);
        about.extend((data.len() as u32).to_le_bytes());
        about.extend((contents.len() as u32).to_le_bytes());
        about.extend((path.len() as u16).to_le_bytes());
        about.extend([0; 2]);
        archive.extend(b"PK\x03\x04\x14\0\0\0");
        archive.extend(&about);
        archive.extend(path.as_bytes());
        archive.extend(data);
        list.extend(b"PK\x01\x02\x14\0\x14\0\0\0");
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(offset.to_le_bytes());
        list.extend(path.as_bytes());
    }
    let (start, length) = (archive.len() as u32, list.len() as u32);
    archive.extend(list);
    archive.extend(b"PK\x05\x06\0\0\0\0");
    archive.extend([(files.len() as u16).to_le_bytes(); 2].concat());
    archive.extend(length.to_le_bytes());
    archive.extend(start.to_le_bytes());
    archive.extend([0; 2]);
    archive
}

fn save(dir: &Path, name: &str, contents: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, contents).unwrap();
    path
}

#[test]
fn functions_count_for_the_crate_that_wrote_them() {
    for (function, crate_name) in [
        ("incular_text::engine::Engine::shape", "incular_text"),
        (
            "<incular_text::Engine as core::fmt::Debug>::fmt",
            "incular_text",
        ),
        ("<&mut [gif::Frame]>::first", "gif"),
        ("<u8 as image::Primitive>::max", "image"),
        ("<u8>::to_ascii_lowercase", "std"),
        ("<[u8]>::sort::<app::main::{closure#0}>", "std"),
        ("core::ptr::drop_in_place::<app::State>", "std"),
        ("alloc::vec::from_elem", "std"),
        ("memcpy", "C and assembly"),
    ] {
        assert_eq!(crate_of(function), crate_name, "{function}");
    }
}

#[test]
fn a_program_is_counted_by_section_crate_and_function() {
    let dir = tempfile::tempdir().unwrap();
    // Linux says how long a function is. macOS leaves that to the distance to
    // the next one, which says nothing about data.
    for (format, data) in [(BinaryFormat::Elf, 200), (BinaryFormat::MachO, 0)] {
        let path = save(dir.path(), "app", &program(format));
        let report = size::inspect(&path).unwrap();
        let program = report.program.as_ref().unwrap();
        assert_eq!((report.size, program.size), (1300, 1300), "{format:?}");
        assert!(report.compressed < 100, "the sections repeat one byte");
        assert!(program.names >= 5000, "debug info is kept apart");
        let crates: Vec<_> = program
            .crates
            .iter()
            .map(|of| (of.name.as_str(), of.code, of.data))
            .collect();
        let expected = [
            ("incular_app", 600, data),
            ("std", 300, 0),
            ("C and assembly", 100, 0),
        ];
        assert_eq!(crates, expected, "{format:?}");
        assert_eq!(program.functions[0].name, "incular_app::layout");
        let text = report.to_string();
        assert!(text.contains("incular_app::layout"), "{text}");
    }
}

#[test]
fn a_package_lists_its_files_and_looks_into_its_program() {
    let dir = tempfile::tempdir().unwrap();
    let program = program(BinaryFormat::Elf);
    for packed in [true, false] {
        let apk = zip(&[
            ("classes.dex", &[7; 900], packed),
            ("lib/arm64-v8a/libsmall.so", b"not a program", false),
            ("lib/arm64-v8a/libincular_app.so", &program, packed),
        ]);
        let report = size::inspect(&save(dir.path(), "app.apk", &apk)).unwrap();
        assert_eq!(report.compressed, apk.len() as u64);
        assert_eq!(report.size, 913 + program.len() as u64);
        assert_eq!(report.entries[0].path, "lib/arm64-v8a/libincular_app.so");
        let inside = report.program.unwrap();
        assert_eq!(inside.name, "lib/arm64-v8a/libincular_app.so");
        assert_eq!(inside.size, 1300);
    }
    let apk = zip(&[("classes.dex", &[7; 900], true)]);
    let cut = save(dir.path(), "cut.apk", &apk[..apk.len() - 30]);
    let error = format!("{:#}", size::inspect(&cut).unwrap_err());
    assert!(error.contains("damaged"), "{error}");
}

#[test]
fn a_folder_counts_what_a_server_would_send() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), "site/index.html", &[b' '; 2000]);
    // A module with one type of function and a section of 4 bytes, `x`.
    save(
        dir.path(),
        "site/pkg/app.wasm",
        b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\0\x06\x01x1234",
    );
    let report = size::inspect(&dir.path().join("site")).unwrap();
    assert_eq!(report.name, "site");
    assert_eq!(report.size, 2022);
    assert!(report.compressed < 100);
    let program = report.program.as_ref().unwrap();
    assert_eq!(program.name, "pkg/app.wasm");
    assert_eq!((program.size, program.names), (8, 0));
    assert!(report.to_string().contains("holds no function names"));
}

#[test]
fn two_reports_are_compared_row_by_row() {
    let dir = tempfile::tempdir().unwrap();
    let apk = |dex: &[u8]| {
        let program = program(BinaryFormat::Elf);
        let apk = zip(&[
            ("classes.dex", dex, false),
            ("lib/x/libapp.so", &program, false),
        ]);
        size::inspect(&save(dir.path(), "app.apk", &apk)).unwrap()
    };
    let (before, after) = (apk(&[7; 900]), apk(&[7; 2900]));
    let json = save(
        dir.path(),
        "size.json",
        &serde_json::to_vec(&before).unwrap(),
    );
    let before = Report::read(&json).unwrap();
    let changes = after.since(&before, "size.json");
    assert_eq!(
        changes,
        "Since size.json: +2.0 kB (+2.0 kB compressed)\n\n    Change        Now  File\n   \
         +2.0 kB     2.9 kB  classes.dex\n"
    );
    let other = save(dir.path(), "other.json", b"{\"format\": 99}");
    let error = Report::read(&other).unwrap_err().to_string();
    assert!(error.contains("make that report again"), "{error}");
}

#[test]
fn the_linker_map_of_windows_names_functions() {
    let map = "\
 app

 Timestamp is 0

 Preferred load address is 0000000140000000

 Start         Length     Name                   Class
 0001:00000000 00005c34H .text$mn                CODE

  Address         Publics by Value              Rva+Base               Lib:Object

 0000:00000000       __guard_fids_count         0000000000000000     <absolute>
 0001:00000010       _RNvC3app4main             0000000140001010 f   app.o

 entry point at        0001:00000000

 Static symbols

 0001:00000400       _RNvC3app4draw             0000000140001400 f   app.o
";
    let functions = [
        (0x1_4000_1010, "_RNvC3app4main"),
        (0x1_4000_1400, "_RNvC3app4draw"),
    ];
    assert_eq!(
        LinkerMap::parse(map).functions,
        functions.map(|(address, name)| (address, name.to_owned()))
    );
}

#[test]
fn the_compiler_lists_the_files_that_a_crate_embeds() {
    let list = "/t/libapp.rlib: src/lib.rs fonts/My\\ Font.ttf /t/out/words.bin\n\nsrc/lib.rs:\n";
    let files: Vec<_> = EmbeddedFiles::listed(list).collect();
    assert_eq!(
        files,
        [
            Path::new("fonts/My Font.ttf"),
            Path::new("/t/out/words.bin")
        ]
    );
}

#[test]
fn embedded_files_are_found_in_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let words: Vec<u8> = (0..6000_u32).map(|n| (n * 31 % 251) as u8).collect();
    for (name, contents) in [
        ("fonts/words.bin", words.as_slice()),
        ("fonts/unused.bin", &[9; 6000]),
        ("fonts/small.bin", b"few"),
    ] {
        save(dir.path(), name, contents);
    }
    let list = b"lib.rlib: src/lib.rs fonts/words.bin fonts/unused.bin fonts/small.bin\n";
    save(dir.path(), "dist/build/app-text/1f/out/app_text-1f.d", list);
    // Its build script puts nothing in the app.
    let script = "dist/build/app-text/2e/out/build_script_build-2e.d";
    save(dir.path(), script, b"run: fonts/words.bin\n");
    let program = [b"few".as_slice(), &words, b"end"].concat();
    let found = EmbeddedFiles::find(&dir.path().join("dist"), dir.path()).in_program(&program);
    let [(start, file)] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert_eq!((*start, file.size), (3, 6000));
    assert_eq!(
        (file.crate_name.as_str(), file.name.as_str()),
        ("app_text", "words.bin")
    );
}

/// A feature that is renamed would leave the report with bad advice.
#[test]
fn every_part_names_a_feature_of_incular() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/incular/Cargo.toml");
    let manifest: toml::Table = fs::read_to_string(manifest).unwrap().parse().unwrap();
    for part in PARTS {
        assert!(
            manifest["features"].get(part.feature).is_some(),
            "{}",
            part.feature
        );
    }
}
