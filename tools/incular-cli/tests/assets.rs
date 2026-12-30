//! `cargo incular assets`, and the directory of files every package gets.

use incular_assets::{AppFiles, AssetManifestFormat, INDEX_KEY, PACKAGE_DIRECTORY};
use incular_cli::{assets, process};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const CONFIG: &str = "[app]\nid = \"com.example.demo\"\n[fonts]\nInter = \"fonts/Inter.ttf\"\n";

fn app() -> TempDir {
    let app = tempfile::tempdir().unwrap();
    for (file, contents) in [
        (
            "Cargo.toml",
            "[package]\nname = \"demo\"\nedition = \"2024\"\n",
        ),
        ("src/main.rs", "fn main() {}\n"),
        ("Incular.toml", CONFIG),
        ("assets/a.png", "a"),
        ("assets/2.0x/a.png", "aa"),
        ("assets/data/words.txt", "words"),
        ("fonts/Inter.ttf", "OTTOfont"),
    ] {
        write(&app.path().join(file), contents);
    }
    app
}

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn files(app: &TempDir) -> AppFiles {
    AppFiles::read(app.path()).unwrap().unwrap()
}

/// The files under `directory`, relative to it.
fn listing(directory: &Path) -> BTreeSet<String> {
    fn add(root: &Path, directory: &Path, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path: PathBuf = entry.unwrap().path();
            if path.is_dir() {
                add(root, &path, found);
            } else {
                let path = path.strip_prefix(root).unwrap();
                found.insert(path.to_str().unwrap().replace('\\', "/"));
            }
        }
    }
    let mut found = BTreeSet::new();
    add(directory, directory, &mut found);
    found
}

fn cargo_incular(app: &TempDir, arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .args(arguments)
        .current_dir(app.path())
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap();
    let text = if output.status.success() {
        output.stdout
    } else {
        output.stderr
    };
    (output.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn a_package_follows_the_app() {
    let app = app();
    let out = tempfile::tempdir().unwrap();
    let package = out.path().join(PACKAGE_DIRECTORY);
    let update = || assets::package(&files(&app), out.path(), &[AssetManifestFormat::Binary]);
    update().unwrap();
    let expected = [
        "AssetManifest.bin",
        INDEX_KEY,
        "assets/2.0x/a.png",
        "assets/a.png",
        "assets/data/words.txt",
        "fonts/Inter.ttf",
    ];
    assert_eq!(listing(&package), expected.map(str::to_owned).into());

    // A removed file leaves the package, and a file can replace a directory.
    fs::remove_dir_all(app.path().join("assets")).unwrap();
    write(&app.path().join("assets/data"), "new");
    update().unwrap();
    let expected = [
        "AssetManifest.bin",
        INDEX_KEY,
        "assets/data",
        "fonts/Inter.ttf",
    ];
    assert_eq!(listing(&package), expected.map(str::to_owned).into());

    fs::remove_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("Incular.toml"), "").unwrap();
    update().unwrap();
    assert!(!package.exists());
}

#[test]
fn a_directory_of_someone_else_is_left_alone() {
    let app = app();
    let out = tempfile::tempdir().unwrap();
    let mine = out.path().join(PACKAGE_DIRECTORY).join("mine.txt");
    write(&mine, "mine");
    let error = assets::package(&files(&app), out.path(), &[]).unwrap_err();
    assert!(error.to_string().contains("move it away"), "{error}");
    assert_eq!(fs::read_to_string(mine).unwrap(), "mine");
}

#[test]
fn the_command_lists_and_copies() {
    let app = app();
    let (_, listed) = cargo_incular(&app, &["assets"]);
    assert!(listed.contains("fonts/Inter.ttf  (font Inter)"), "{listed}");
    assert!(listed.contains("in 4 files"), "{listed}");
    let (_, info) = cargo_incular(&app, &["info"]);
    assert!(info.contains("4, with the fonts Inter"), "{info}");

    let (copied, _) = cargo_incular(&app, &["assets", "--out", "dist"]);
    assert!(copied);
    let page = listing(&app.path().join("dist").join(PACKAGE_DIRECTORY));
    assert!(page.contains("AssetManifest.bin.json"), "{page:?}");
    assert!(page.contains("assets/data/words.txt"), "{page:?}");
}

#[test]
fn a_mistake_in_the_list_names_the_file() {
    let app = app();
    let config = format!("{CONFIG}Other = \"fonts/Other.ttf\"\n");
    fs::write(app.path().join("Incular.toml"), config).unwrap();
    let (succeeded, error) = cargo_incular(&app, &["assets"]);
    assert!(!succeeded);
    assert!(error.contains("Incular.toml"), "{error}");
    assert!(error.contains("\"fonts/Other.ttf\" matches no"), "{error}");
}

/// The program and its files end up in one directory.
#[test]
fn a_desktop_build_with_files_is_a_directory() {
    let app = app();
    let (_, built) = cargo_incular(&app, &["build"]);
    let program = Path::new(built.trim());
    assert!(program.is_file(), "{built}");
    let directory = program.parent().unwrap();
    assert!(
        directory.ends_with("target/incular/demo/desktop"),
        "{built}"
    );
    assert!(
        directory
            .join(PACKAGE_DIRECTORY)
            .join("assets/a.png")
            .is_file()
    );
}

/// What runs from a copy, or maps it, keeps what it opened.
#[test]
fn a_new_copy_takes_the_place_of_the_old_one() {
    let directory = tempfile::tempdir().unwrap();
    let (from, to) = (directory.path().join("from"), directory.path().join("to"));
    let copy = || {
        process::copy_if_changed(&from, &to).unwrap();
        fs::read_to_string(&to).unwrap()
    };
    write(&from, "one");
    assert_eq!(copy(), "one");
    let mut opened = fs::File::open(&to).unwrap();
    write(&from, "two");
    // An older file of the same length is a change too.
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let file = fs::File::options().write(true).open(&from).unwrap();
    file.set_modified(old).unwrap();
    // Windows does not let a file go that is open.
    if cfg!(unix) {
        assert_eq!(copy(), "two");
        let mut before = String::new();
        std::io::Read::read_to_string(&mut opened, &mut before).unwrap();
        assert_eq!(before, "one");
    } else {
        drop(opened);
        assert_eq!(copy(), "two");
    }
    // Nothing is written when nothing changed.
    let copied = fs::metadata(&to).unwrap().modified().unwrap();
    assert_eq!(copied, old);
    write(&to, "tw0");
    fs::File::options()
        .write(true)
        .open(&to)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(copy(), "tw0");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}
