//! The files `Incular.toml` lists: finding them, reading them in place and
//! reading them from a package.

use std::{fs, path::Path, sync::Arc};

use incular_assets::{
    AppFiles, AssetBundle, AssetError, AssetManifest, AssetManifestFormat, INDEX_KEY,
    PACKAGE_DIRECTORY, StartupFiles, app_fonts, open_packaged, set_app_asset_bundle, startup_keys,
};
use tempfile::TempDir;

/// An app directory with `files`, each holding its own name. A font starts as
/// fonts do.
fn app(config: &str, files: &[&str]) -> TempDir {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("Incular.toml"), config).unwrap();
    for file in files {
        let font = file.ends_with("tf");
        let start = if font { "OTTO" } else { "" };
        write(app.path(), file, format!("{start}{file}").as_bytes());
    }
    app
}

fn write(directory: &Path, file: &str, bytes: &[u8]) {
    let path = directory.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn read(app: &TempDir) -> AppFiles {
    AppFiles::read(app.path()).unwrap().unwrap()
}

fn keys(config: &str, files: &[&str]) -> Vec<String> {
    read(&app(config, files))
        .keys()
        .map(str::to_owned)
        .collect()
}

fn error(config: &str, files: &[&str]) -> String {
    AppFiles::read(app(config, files).path())
        .expect_err("the list can't ship")
        .to_string()
}

#[test]
fn everything_in_the_assets_directory_ships_by_default() {
    let files = [
        "assets/logo.png",
        "assets/data/words.txt",
        "assets/.DS_Store",
        "assets/.git/config",
        "src/main.rs",
        "target/assets/old.png",
    ];
    assert_eq!(
        keys("[app]\nid = \"a.b\"\n", &files),
        ["assets/data/words.txt", "assets/logo.png"]
    );
    assert!(read(&app("", &["src/main.rs"])).is_empty());
    assert!(
        AppFiles::read(tempfile::tempdir().unwrap().path())
            .unwrap()
            .is_none()
    );
}

#[test]
fn patterns_choose_what_ships() {
    let files = [
        "art/a.png",
        "art/a.psd",
        "art/2.0x/a.png",
        "art/deep/er/b.png",
        "assets/unlisted.png",
        "words.txt",
    ];
    let config = "[assets]\ninclude = [\"art\", \"words.txt\"]\nexclude = [\"**/*.psd\"]\n";
    assert_eq!(
        keys(config, &files),
        [
            "art/2.0x/a.png",
            "art/a.png",
            "art/deep/er/b.png",
            "words.txt"
        ]
    );
    // One picture brings its resolution variants, but nothing beside it.
    let config = "[assets]\ninclude = [\"art/a.png\"]\n";
    assert_eq!(keys(config, &files), ["art/2.0x/a.png", "art/a.png"]);
    let config = "[assets]\ninclude = [\"**/?.png\"]\n";
    assert_eq!(
        keys(config, &files),
        ["art/2.0x/a.png", "art/a.png", "art/deep/er/b.png"]
    );
}

#[test]
fn mistakes_in_the_list_name_the_key() {
    let include = |pattern: &str| format!("[assets]\ninclude = [{pattern:?}]\n");
    for outside in ["../shared", "/etc/hosts", "C:/art", "art//a.png", ""] {
        let message = error(&include(outside), &[]);
        assert!(message.contains("assets.include"), "{message}");
        assert!(message.contains("inside the app's directory"), "{message}");
    }
    let message = error(&include("art/*.png"), &["art/a.jpg"]);
    assert!(
        message.contains("\"art/*.png\" matches no file"),
        "{message}"
    );
    let message = error(
        "[fonts]\nInter = \"assets/Inter.woff2\"\n",
        &["assets/Inter.woff2"],
    );
    assert!(message.contains("fonts.\"Inter\""), "{message}");
    assert!(message.contains(".ttf"), "{message}");
    let message = error("[assets]\npreload = [\"assets/b\"]\n", &["assets/a"]);
    assert!(message.contains("assets.preload"), "{message}");
    let message = error("[assets]\nincludes = []\n", &[]);
    assert!(message.contains("includes"), "{message}");
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_other_systems_cannot_hold_are_refused() {
    let message = error("", &["assets/what?.txt"]);
    assert!(message.contains("rename the file"), "{message}");
    for device in [
        "assets/con.png",
        "assets/Aux/a.png",
        "assets/com1",
        "assets/NUL.txt",
    ] {
        let message = error("", &[device]);
        assert!(message.contains("rename the file"), "{message}");
    }
    assert_eq!(keys("", &["assets/console.png", "assets/com10"]).len(), 2);
    let message = error("", &["assets/words.json.gz"]);
    assert!(message.contains("another ending"), "{message}");
    let message = error("", &["assets/Logo.png", "assets/logo.png"]);
    assert!(message.contains("differ only in case"), "{message}");
}

#[test]
fn a_family_takes_its_font_files_from_anywhere() {
    let config = "[fonts]\n\"Brand Sans\" = [\"fonts/Brand-*\", \"assets/icons.ttf\"]\n";
    let files = read(&app(
        config,
        &[
            "fonts/Brand-Bold.otf",
            "fonts/Brand-License.txt",
            "assets/icons.ttf",
        ],
    ));
    let fonts: Vec<_> = files.fonts().collect();
    let brand = [
        "fonts/Brand-Bold.otf".to_owned(),
        "assets/icons.ttf".to_owned(),
    ];
    assert_eq!(fonts, [("Brand Sans", &brand[..])]);
    assert_eq!(files.keys().len(), 2);
}

#[test]
fn families_keep_the_order_they_are_written_in() {
    let config = "[fonts]\nInter = \"b.ttf\"\n\"A Family\" = \"a.ttf\"\nCode = \"c.ttf\"\n";
    let files = read(&app(config, &["a.ttf", "b.ttf", "c.ttf"]));
    let families: Vec<_> = files.fonts().map(|(family, _)| family).collect();
    assert_eq!(families, ["Inter", "A Family", "Code"]);
    let [(_, index), _] = files.metadata(AssetManifestFormat::Binary);
    let mut startup = StartupFiles::from_index(&index).unwrap();
    for key in startup.keys() {
        startup.settle(&key);
    }
    let families = startup.settled_families();
    let families: Vec<_> = families.iter().map(|family| &*family.name).collect();
    assert_eq!(families, ["Inter", "A Family", "Code"]);
}

#[test]
fn a_file_that_is_no_font_says_what_it_is() {
    let config = "[fonts]\nInter = \"assets/f.ttf\"\n";
    for (start, problem) in [
        ("version https://git-lfs", "git lfs pull"),
        ("wOF2", "WOFF"),
        ("<!DOCTYPE html>", "not a TrueType"),
        ("", "not a TrueType"),
    ] {
        let app = app(config, &[]);
        write(app.path(), "assets/f.ttf", start.as_bytes());
        let error = AppFiles::read(app.path()).unwrap_err().to_string();
        assert!(error.contains("\"assets/f.ttf\" is"), "{error}");
        assert!(error.contains(problem), "{error}");
    }
}

#[test]
fn a_pattern_does_not_find_a_package_made_from_it() {
    let app = app(
        "[assets]\ninclude = [\"**/*.png\"]\n",
        &["art/a.png", "dist/b.png"],
    );
    package(&read(&app), &app.path().join("dist"));
    let files = read(&app);
    let keys: Vec<_> = files.keys().collect();
    assert_eq!(keys, ["art/a.png", "dist/b.png"]);
}

#[cfg(unix)]
#[test]
fn links_in_a_circle_end() {
    use std::os::unix::fs::symlink;

    let app = app("", &["assets/a.txt", "shared/b.txt"]);
    symlink(app.path().join("shared"), app.path().join("assets/shared")).unwrap();
    symlink(app.path(), app.path().join("shared/back")).unwrap();
    symlink(app.path().join("assets"), app.path().join("assets/again")).unwrap();
    let files = read(&app);
    let keys: Vec<_> = files.keys().collect();
    assert_eq!(keys, ["assets/a.txt", "assets/shared/b.txt"]);
}

#[test]
fn reading_in_place_has_what_a_package_would() {
    let app = app(
        "[assets]\nexclude = [\"assets/draft\"]\n",
        &["assets/a.txt", "assets/draft/b.txt"],
    );
    let bundle = read(&app).into_bundle();
    assert_eq!(&*bundle.load("assets/a.txt").unwrap(), b"assets/a.txt");
    // Not shipped, wrong case, outside, and a file that isn't there.
    for key in [
        "assets/draft/b.txt",
        "assets/A.txt",
        "Incular.toml",
        "assets/c.txt",
    ] {
        assert_eq!(
            bundle.load(key),
            Err(AssetError::NotFound(key.into())),
            "{key}"
        );
    }
    // Files added while the app runs are found too.
    write(app.path(), "assets/new.txt", b"new");
    assert_eq!(&*bundle.load("assets/new.txt").unwrap(), b"new");
}

#[test]
fn the_manifest_lists_variants_under_the_main_file() {
    let app = app(
        "",
        &[
            "assets/a.png",
            "assets/2.0x/a.png",
            "assets/1.5x/a.png",
            "assets/3x/only.png",
        ],
    );
    let files = read(&app);
    for format in [AssetManifestFormat::Binary, AssetManifestFormat::WebJson] {
        let [_, (key, bytes)] = files.metadata(format);
        assert_eq!(key, format.asset_key());
        let manifest = AssetManifest::from_bytes(&bytes, format).unwrap();
        let mut logical = manifest.list_assets();
        logical.sort_unstable();
        assert_eq!(
            logical,
            ["assets/a.png".into(), Arc::<str>::from("assets/only.png")]
        );
        let variants = manifest
            .get_asset_variants("assets/a.png")
            .unwrap()
            .unwrap();
        let variants: Vec<_> = variants
            .iter()
            .map(|variant| {
                (
                    variant.key.as_str(),
                    variant.target_device_pixel_ratio,
                    variant.main,
                )
            })
            .collect();
        assert_eq!(
            variants,
            [
                ("assets/a.png", None, true),
                ("assets/1.5x/a.png", Some(1.5), false),
                ("assets/2.0x/a.png", Some(2.0), false),
            ]
        );
    }
}

/// Writes `files` the way `cargo incular` packages them.
fn package(files: &AppFiles, directory: &Path) {
    let directory = directory.join(PACKAGE_DIRECTORY);
    for (name, bytes) in files.metadata(AssetManifestFormat::Binary) {
        write(&directory, name, &bytes);
    }
    for key in files.keys() {
        write(&directory, key, &fs::read(files.path(key)).unwrap());
    }
}

#[test]
fn a_package_is_found_from_the_executable() {
    let app = app(
        "[fonts]\nInter = \"assets/f.ttf\"\n",
        &["assets/a.txt", "assets/f.ttf"],
    );
    let files = read(&app);
    for (place, executable) in [
        ("bin", "bin/demo"),
        (
            "Demo.app/Contents/Resources",
            "Demo.app/Contents/MacOS/demo",
        ),
        ("usr/share/demo", "usr/bin/demo"),
    ] {
        let install = tempfile::tempdir().unwrap();
        write(install.path(), executable, b"");
        let executable = install.path().join(executable);
        assert!(open_packaged(&executable).is_none(), "{place}");
        package(&files, &install.path().join(place));
        let bundle = open_packaged(&executable).expect(place);
        assert_eq!(&*bundle.load("assets/a.txt").unwrap(), b"assets/a.txt");
        assert_eq!(
            &*bundle.load_font("assets/f.ttf").unwrap(),
            b"OTTOassets/f.ttf"
        );
        assert!(bundle.load_font("assets/g.ttf").is_err());
    }
}

#[test]
fn a_page_loads_fonts_and_preloaded_files_first() {
    let app = app(
        "[assets]\npreload = [\"assets/data\"]\n[fonts]\nInter = \"assets/f.ttf\"\n",
        &["assets/a.png", "assets/data/words.txt", "assets/f.ttf"],
    );
    let [(key, index), _] = read(&app).metadata(AssetManifestFormat::WebJson);
    assert_eq!(key, INDEX_KEY);
    assert_eq!(
        startup_keys(&index).unwrap(),
        ["assets/data/words.txt", "assets/f.ttf"]
    );
    assert!(startup_keys(b"<html>").is_err());
}

#[test]
fn a_family_is_ready_when_all_its_files_have_settled() {
    let app = app(
        "[assets]\npreload = [\"assets/words.txt\"]\n[fonts]\n\
         Inter = [\"assets/r.ttf\", \"assets/b.ttf\"]\nIcons = \"assets/i.ttf\"\n",
        &[
            "assets/words.txt",
            "assets/r.ttf",
            "assets/b.ttf",
            "assets/i.ttf",
        ],
    );
    let [(_, index), _] = read(&app).metadata(AssetManifestFormat::WebJson);
    let mut startup = StartupFiles::from_index(&index).unwrap();
    // The app waits for the preloaded file however slow it is, and for fonts
    // only a while.
    assert!(startup.is_required("assets/words.txt"));
    assert!(!startup.is_required("assets/r.ttf"));

    let mut settle = |key: &str| -> Vec<String> {
        let ready = startup.settle(key).into_iter();
        ready.map(|family| family.name.to_string()).collect()
    };
    assert!(settle("assets/words.txt").is_empty());
    assert!(settle("assets/r.ttf").is_empty());
    assert_eq!(settle("assets/i.ttf"), ["Icons"]);
    assert_eq!(settle("assets/b.ttf"), ["Inter"]);
    assert!(settle("assets/b.ttf").is_empty());
    let ready = startup.settled_families();
    assert_eq!(&*ready[0].name, "Inter");
    assert_eq!(ready[0].keys, ["assets/r.ttf", "assets/b.ttf"]);
}

/// The app's bundle is chosen once a process, so nextest runs this alone.
#[test]
fn the_app_bundle_is_the_root_bundle() {
    let app = app(
        "[fonts]\nInter = \"assets/f.ttf\"\n",
        &["assets/a.txt", "assets/f.ttf"],
    );
    assert!(set_app_asset_bundle(read(&app).into_bundle()));
    assert!(!set_app_asset_bundle(read(&app).into_bundle()));
    let root = incular_assets::root_asset_bundle();
    assert_eq!(&*root.load("assets/a.txt").unwrap(), b"assets/a.txt");
    let [font] = app_fonts() else {
        panic!("one font is listed");
    };
    assert_eq!(&*font.family, "Inter");
    assert_eq!(&*font.bytes, b"OTTOassets/f.ttf");
}
