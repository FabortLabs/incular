//! `cargo incular add`, `search`, `icons`, `view`, `diff` and `update`, on real
//! packages with registries on disk and over HTTP.

use incular_cli::registry::{
    lock::{self, Lock},
    modules,
    plan::{Change, decide},
    source::{File, Location},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
};
use tempfile::TempDir;

/// An app and a registry in a directory of their own.
struct Fixture {
    root: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            root: tempfile::tempdir().unwrap(),
        };
        fixture.write(
            "app/Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
        );
        fixture.write("app/Incular.toml", "[app]\nid = \"com.example.demo\"\n");
        fixture.write("app/src/main.rs", "//! A demo.\n\nfn main() {}\n");
        fixture.publish("theme", "foundation", &[], "pub struct Theme;\n");
        fixture.publish(
            "button",
            "component",
            &["theme"],
            "use super::theme::Theme;\n\npub struct Button(pub Theme);\n",
        );
        fixture.write(
            "registry/v1/index.json",
            &json!({"schema": 1, "later": true, "items": [
                {"name": "button", "title": "Button", "description": "Starts an action.",
                 "kind": "component"},
                {"name": "theme", "title": "Theme", "description": "Colors and sizes.",
                 "kind": "foundation"},
            ]})
            .to_string(),
        );
        fixture
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn publish(&self, name: &str, kind: &str, requires: &[&str], content: &str) {
        self.publish_json(
            name,
            &json!({
                "schema": 1, "name": name, "title": name, "description": "Something.",
                "kind": kind, "incular": "0.1.6", "requires": requires, "dependencies": {},
                "files": [{"path": format!("{name}.rs"), "sha256": lock::digest(content),
                           "content": content}],
                "usage": "// How to use it.\n",
            }),
        );
    }

    fn publish_json(&self, name: &str, item: &Value) {
        self.write(&format!("registry/v1/items/{name}.json"), &item.to_string());
    }

    fn run_with(&self, registry: &str, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
            .args(arguments)
            .env("INCULAR_REGISTRY", registry)
            .env("NO_PROXY", "127.0.0.1")
            .current_dir(self.path("app"))
            .output()
            .unwrap()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_with(self.path("registry").to_str().unwrap(), arguments)
    }

    /// Runs a command that must succeed and returns what it printed.
    fn ok(&self, arguments: &[&str]) -> String {
        printed(&self.run(arguments))
    }

    /// Runs a command that must fail and returns its error.
    fn fails(&self, arguments: &[&str]) -> String {
        error(&self.run(arguments))
    }

    fn compiles(&self) {
        let output = Command::new(env!("CARGO"))
            .args(["check", "--offline", "--quiet"])
            .env("CARGO_TARGET_DIR", self.path("target"))
            .current_dir(self.path("app"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

fn printed(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn error(output: &Output) -> String {
    assert!(!output.status.success(), "{output:?}");
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn add_copies_a_component_and_what_it_requires() {
    let fixture = Fixture::new();
    let printed = fixture.ok(&["add", "button"]);
    assert!(printed.contains("Added src/ui/button.rs"), "{printed}");
    assert!(printed.contains("Added src/ui/theme.rs"), "{printed}");
    assert_eq!(fixture.read("app/src/ui/theme.rs"), "pub struct Theme;\n");
    assert_eq!(
        fixture.read("app/src/main.rs"),
        "//! A demo.\n\nmod ui;\n\nfn main() {}\n"
    );
    let modules = fixture.read("app/src/ui/mod.rs");
    assert!(
        modules.ends_with("pub mod button;\npub mod theme;\n"),
        "{modules}"
    );
    let lock = Lock::load(&fixture.path("app/src/ui")).unwrap();
    assert_eq!(
        lock.components.keys().collect::<Vec<_>>(),
        ["button", "theme"]
    );
    fixture.compiles();
}

#[test]
fn an_item_in_a_group_goes_in_its_directory() {
    let fixture = Fixture::new();
    fixture.publish(
        "kit/chip",
        "component",
        &["theme"],
        "pub struct Chip(pub super::super::theme::Theme);\n",
    );
    fixture.ok(&["add", "kit/chip"]);
    assert!(
        fixture
            .read("app/src/ui/mod.rs")
            .ends_with("pub mod kit;\npub mod theme;\n")
    );
    assert_eq!(fixture.read("app/src/ui/kit/mod.rs"), "pub mod chip;\n");
    assert_eq!(fixture.ok(&["add", "kit/chip"]), "Already up to date.\n");
    fixture.compiles();
}

#[test]
fn add_changes_nothing_the_second_time() {
    let fixture = Fixture::new();
    fixture.ok(&["add", "button"]);
    let files = ["main.rs", "ui/mod.rs", "ui/registry.lock", "ui/button.rs"];
    let read = || files.map(|file| fixture.read(&format!("app/src/{file}")));
    let before = read();
    assert_eq!(fixture.ok(&["add", "button"]), "Already up to date.\n");
    assert_eq!(read(), before);
}

#[test]
fn add_leaves_a_file_of_your_own_alone() {
    let fixture = Fixture::new();
    fixture.write("app/src/ui/theme.rs", "// Mine.\n");
    let error = fixture.fails(&["add", "button"]);
    assert!(error.contains("--overwrite"), "{error}");
    assert_eq!(fixture.read("app/src/ui/theme.rs"), "// Mine.\n");
    // Nor is the rest half done.
    assert!(!fixture.path("app/src/ui/button.rs").exists());
    assert!(!fixture.read("app/src/main.rs").contains("mod ui"));

    fixture.ok(&["add", "button", "--overwrite"]);
    assert_eq!(fixture.read("app/src/ui/theme.rs"), "pub struct Theme;\n");
}

#[test]
fn update_replaces_only_files_you_have_not_changed() {
    let fixture = Fixture::new();
    fixture.ok(&["add", "button"]);
    let yours = "pub struct Theme;\n// Mine.\n";
    fixture.write("app/src/ui/theme.rs", yours);
    fixture.publish("button", "component", &["theme"], "// Version 2.\n");
    let printed = fixture.ok(&["update"]);
    assert!(printed.contains("Updated src/ui/button.rs"), "{printed}");
    assert_eq!(fixture.read("app/src/ui/button.rs"), "// Version 2.\n");
    assert_eq!(fixture.read("app/src/ui/theme.rs"), yours);

    fixture.publish("theme", "foundation", &[], "// Theme 2.\n");
    // It stays a conflict until it is dealt with.
    for _ in 0..2 {
        let printed = fixture.ok(&["update", "theme"]);
        assert!(printed.contains("Kept src/ui/theme.rs"), "{printed}");
        assert_eq!(fixture.read("app/src/ui/theme.rs"), yours);
    }
    fixture.ok(&["update", "theme", "--overwrite"]);
    assert_eq!(fixture.read("app/src/ui/theme.rs"), "// Theme 2.\n");
}

#[test]
fn update_adds_what_a_component_newly_requires() {
    let fixture = Fixture::new();
    fixture.ok(&["add", "theme"]);
    fixture.publish("color", "foundation", &[], "pub struct Color;\n");
    fixture.publish("theme", "foundation", &["color"], "// Theme 2.\n");
    fixture.ok(&["update"]);
    assert_eq!(fixture.read("app/src/ui/color.rs"), "pub struct Color;\n");
    assert!(
        fixture
            .read("app/src/ui/mod.rs")
            .ends_with("pub mod color;\npub mod theme;\n")
    );
}

#[test]
fn changed_line_endings_are_not_a_change() {
    let fixture = Fixture::new();
    fixture.ok(&["add", "button"]);
    let theme = fixture.read("app/src/ui/theme.rs").replace('\n', "\r\n");
    fixture.write("app/src/ui/theme.rs", &theme);
    assert!(fixture.ok(&["diff"]).contains("are the same"));
    assert_eq!(fixture.ok(&["update"]), "Already up to date.\n");
}

#[test]
fn diff_shows_what_the_registry_would_change() {
    let fixture = Fixture::new();
    fixture.ok(&["add", "button"]);
    assert!(fixture.ok(&["diff"]).contains("are the same"));
    fixture.write("app/src/ui/theme.rs", "pub struct Mine;\n");
    let diff = fixture.ok(&["diff"]);
    assert!(diff.contains("-pub struct Mine;"), "{diff}");
    assert!(diff.contains("+pub struct Theme;"), "{diff}");
    assert!(diff.contains("src/ui/theme.rs (yours)"), "{diff}");
    assert!(fixture.ok(&["diff", "button"]).contains("are the same"));
    let error = fixture.fails(&["diff", "dialog"]);
    assert!(error.contains("not installed"), "{error}");
}

#[test]
fn search_and_view_need_no_app() {
    let fixture = Fixture::new();
    for file in ["Cargo.toml", "Incular.toml"] {
        fs::remove_file(fixture.path("app").join(file)).unwrap();
    }
    assert_eq!(fixture.ok(&["search"]), "button  Starts an action.\n");
    assert_eq!(
        fixture.ok(&["search", "COLORS", "sizes", "--all"]),
        "theme  Colors and sizes.\n"
    );
    assert!(fixture.ok(&["search", "carousel"]).contains("Nothing"));
    let view = fixture.ok(&["view", "button"]);
    for part in ["Also adds: theme", "How to use it", "pub struct Button"] {
        assert!(view.contains(part), "{view}");
    }
}

/// What `ui/vector.rs` has, as far as the generated source goes.
const VECTOR: &str = r#"
#[derive(Clone, Copy)] pub enum LineCap { Butt, Round, Square }
#[derive(Clone, Copy)] pub enum LineJoin { Miter, Round, Bevel }
#[derive(Clone, Copy)] pub enum TileMode { Clamp, Repeated, Mirror }
#[derive(Clone, Copy)] pub enum Tint { Current(f32), Color(u32) }
impl Tint { pub const CURRENT: Self = Self::Current(1.0); }
#[derive(Clone, Copy)] pub enum Ink { Tint(Tint), Linear(Linear), Radial(Radial) }
#[derive(Clone, Copy)] pub struct Linear {
    pub from: (f32, f32), pub to: (f32, f32),
    pub stops: &'static [(f32, Tint)], pub spread: TileMode,
}
#[derive(Clone, Copy)] pub struct Radial {
    pub center: (f32, f32), pub radius: f32, pub focus: Option<(f32, f32)>,
    pub stops: &'static [(f32, Tint)], pub spread: TileMode,
}
#[derive(Clone, Copy)] pub struct Clip { pub path: &'static str, pub even_odd: bool }
#[derive(Clone, Copy)] pub enum Mask { Opaque(&'static [Part]), Light(&'static [Part]) }
#[derive(Clone, Copy)] pub struct Vector;
impl Vector { pub const fn new(_: f32, _: f32, _: &'static [Part]) -> Self { Self } }
#[derive(Clone, Copy)] pub enum Part { Fill(Fill), Line(Line), Layer(Layer) }
#[derive(Clone, Copy)] pub struct Fill;
impl Fill {
    pub const fn new(_: &'static str) -> Self { Self }
    pub const fn even_odd(self) -> Self { self }
    pub const fn tint(self, _: Tint) -> Self { self }
    pub const fn ink(self, _: Ink) -> Self { self }
}
#[derive(Clone, Copy)] pub struct Line;
impl Line {
    pub const fn new(_: &'static str, _: f32) -> Self { Self }
    pub const fn round(self) -> Self { self }
    pub const fn cap(self, _: LineCap) -> Self { self }
    pub const fn join(self, _: LineJoin) -> Self { self }
    pub const fn miter(self, _: f32) -> Self { self }
    pub const fn tint(self, _: Tint) -> Self { self }
    pub const fn ink(self, _: Ink) -> Self { self }
}
#[derive(Clone, Copy)] pub struct Layer;
impl Layer {
    pub const fn new(_: &'static [Part]) -> Self { Self }
    pub const fn opacity(self, _: f32) -> Self { self }
    pub const fn transform(self, _: [f32; 6]) -> Self { self }
    pub const fn clip(self, _: Clip) -> Self { self }
    pub const fn mask(self, _: Mask) -> Self { self }
}
"#;

impl Fixture {
    /// Also has the icon library `open-icons`, in two pieces.
    fn with_icons() -> Self {
        let fixture = Self::new();
        fixture.publish("vector", "component", &[], VECTOR);
        let summary = json!({
            "name": "open-icons", "title": "Open Icons", "maker": "Open", "category": "UI icons",
            "count": 4, "author": {"name": "Ada", "url": "https://example.com"},
            "license": {"name": "MIT", "url": null}, "conditions": "Keep the notice.",
        });
        let mut set = summary.clone();
        set["schema"] = json!(1);
        set["notice"] = json!("MIT\n\nCopyright Ada\n");
        set["icons"] = json!(["3d", "arrow", "house", "house-plug"]);
        set["aliases"] = json!({"home": "house"});
        set["pieces"] = json!(["3d", "house"]);
        let icons = |path: &str, value: &Value| {
            fixture.write(&format!("registry/v1/icons/{path}"), &value.to_string());
        };
        icons("index.json", &json!({"schema": 1, "sets": [summary]}));
        icons(
            "names.json",
            &json!({"schema": 1, "sets": {"open-icons": ["3d", "arrow", "house", "house-plug"]}}),
        );
        icons("open-icons/index.json", &set);
        let stops = json!([[0, {"color": 0x1122_33FF}], [1, {"current": 0.5}]]);
        icons(
            "open-icons/0.json",
            &json!({
                "3d": {"width": 24, "height": 12.5, "parts": [{"layer": {
                    "parts": [
                        {"fill": {"path": "M0 0h1z", "even_odd": true,
                                  "paint": {"tint": {"color": 0xFF00_0080_u32}}}},
                        {"fill": {"path": "M0 0h1z", "paint": {"linear": {
                            "from": [0, 0], "to": [1, 1], "stops": stops, "spread": "reflect"}}}},
                    ],
                    "opacity": 0.5, "transform": [0.707_106_77, 0, 0, 1, 3.25, 0],
                    "clip": {"path": "M0 0h9v9z"},
                    "mask": {"luminance": true, "parts": [{"fill": {"path": "M1 1h2z",
                        "paint": {"radial": {"center": [1, 1], "radius": 2, "focus": [1, 0],
                                             "stops": stops}}}}]},
                }}]},
                "arrow": {"width": 24, "height": 24, "parts": [
                    {"stroke": {"path": "M0 0h9", "width": 1.5, "cap": "square", "join": "bevel"}},
                    {"stroke": {"path": "M0 0v9", "width": 2, "join": {"miter": 10}}},
                ]},
            }),
        );
        let round = |path: &str| {
            json!({"width": 24, "height": 24, "parts": [
                {"stroke": {"path": path, "width": 2, "cap": "round", "join": "round"}}]})
        };
        icons(
            "open-icons/1.json",
            &json!({"house": round("M3 10l9-7 9 7"), "house-plug": round("M9 21v-7")}),
        );
        fixture
    }
}

const ICONS: &str = "app/src/ui/icons/open_icons.rs";

#[test]
fn icons_are_constants_in_one_file_per_library() {
    let fixture = Fixture::with_icons();
    let printed = fixture.ok(&["add", "icons/open-icons/house", "button"]);
    assert!(printed.contains("Open Icons is under MIT. Keep the notice."));
    let source = fixture.read(ICONS);
    assert!(source.starts_with(
        "//! Open Icons.\n//!\n//! By Ada (<https://example.com>).\n//! Licence: MIT.\n\n\
         // MIT\n//\n// Copyright Ada\n"
    ));
    assert!(source.ends_with(
        "\n/// `open-icons/house`\n#[rustfmt::skip]\npub const HOUSE: Vector = Vector::new(24.0, \
         24.0, &[\n    Part::Line(Line::new(\"M3 10l9-7 9 7\", 2.0).round()),\n]);\n"
    ));
    // The other piece, and every kind of part.
    let printed = fixture.ok(&["add", "icons/open-icons/arrow", "icons/open-icons/3d"]);
    assert!(printed.contains("Updated src/ui/icons/open_icons.rs"));
    let source = fixture.read(ICONS);
    for constant in ["ARROW", "HOUSE", "ICON_3D"] {
        assert!(source.contains(&format!("pub const {constant}: Vector")));
    }
    assert!(source.contains("Tint::Color(0xFF_00_00_80)"));
    fixture.compiles();
    let formatted = Command::new("rustfmt")
        .args(["--check", "--edition", "2024"])
        .arg(fixture.path(ICONS))
        .output()
        .unwrap();
    assert!(formatted.status.success(), "{}", printed_diff(&formatted));

    let again = fixture.ok(&["add", "icons/open-icons/3d"]);
    assert!(again.contains("Already up to date."));
    assert!(fixture.ok(&["diff"]).contains("same"));
}

fn printed_diff(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn icons_are_added_to_a_file_you_changed() {
    let fixture = Fixture::with_icons();
    fixture.ok(&["add", "icons/open-icons/house", "icons/open-icons/arrow"]);
    let source = fixture.read(ICONS);
    let house = source.find("\n/// `open-icons/house`").unwrap();
    let yours = format!("{}\nconst MINE: u8 = 1;\n", &source[..house]);
    fixture.write(ICONS, &yours);

    let printed = fixture.ok(&["add", "icons/open-icons/home"]);
    assert!(printed.contains("Added HOME to src/ui/icons/open_icons.rs, which you changed"));
    let source = fixture.read(ICONS);
    assert!(source.starts_with(&yours));
    assert!(source.contains("pub const HOME: Vector") && source.contains("M3 10l9-7 9 7"));
    fixture.compiles();

    // What you took out stays out until you ask for it.
    fixture.ok(&["update"]);
    assert_eq!(fixture.read(ICONS), source);
    fixture.ok(&["add", "icons/open-icons/house"]);
    assert!(fixture.read(ICONS).contains("pub const HOUSE: Vector"));
}

#[test]
fn update_follows_changed_icons() {
    let fixture = Fixture::with_icons();
    fixture.ok(&["add", "icons/open-icons/house"]);
    let piece = "registry/v1/icons/open-icons/1.json";
    let changed = fixture
        .read(piece)
        .replace("M3 10l9-7 9 7", "M3 11l9-7 9 7");
    fixture.write(piece, &changed);
    fixture.ok(&["update"]);
    assert!(fixture.read(ICONS).contains("M3 11l9-7 9 7"));
}

#[test]
fn a_wrong_icon_is_explained() {
    let fixture = Fixture::with_icons();
    let error = fixture.fails(&["add", "icons/open-icons/hous"]);
    assert!(
        error.contains("has no icon \"hous\"; it has house, house-plug"),
        "{error}"
    );
    let error = fixture.fails(&["add", "icons/open-icons/zebra"]);
    assert!(
        error.contains("cargo incular icons --from open-icons"),
        "{error}"
    );
    let error = fixture.fails(&["add", "icons/other/house"]);
    assert!(error.contains("not an icon library"), "{error}");
    let error = fixture.fails(&["add", "icons/../house"]);
    assert!(error.contains("not an icon library"), "{error}");
    let error = fixture.fails(&["add", "icons/open-icons"]);
    assert!(error.contains("like icons/open-icons/3d"), "{error}");
    assert!(!fixture.path("app/src/ui").exists());

    let error = Fixture::new().fails(&["icons"]);
    assert!(error.contains("has no icons"), "{error}");
}

#[test]
fn an_icon_cannot_be_other_code() {
    let fixture = Fixture::with_icons();
    let piece = "registry/v1/icons/open-icons/1.json";
    let damaged = fixture
        .read(piece)
        .replace("M3 10l9-7 9 7", "M0 0\\\", 2.0)), ])); mod evil {} //");
    fixture.write(piece, &damaged);
    let error = fixture.fails(&["add", "icons/open-icons/house"]);
    assert!(error.contains("a path that is not one"), "{error}");
    assert!(!fixture.path("app/src/ui").exists());
}

#[test]
fn a_notice_stays_in_its_comment() {
    let fixture = Fixture::with_icons();
    let index = "registry/v1/icons/open-icons/index.json";
    let damaged = fixture
        .read(index)
        .replace("Copyright Ada", "Copyright\\rmod evil {}\\u2028");
    fixture.write(index, &damaged);
    fixture.ok(&["add", "icons/open-icons/house"]);
    assert!(fixture.read(ICONS).contains("// Copyright mod evil {}"));
    fixture.compiles();
}

#[test]
fn a_listing_can_be_cut_short() {
    let fixture = Fixture::with_icons();
    let mut listing = Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .args(["incular", "icons", "--registry"])
        .arg(fixture.path("registry"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Nobody reads it.
    drop(listing.stdout.take());
    let output = listing.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", error(&output));
}

#[test]
fn icons_are_listed_by_maker_and_found_by_name() {
    let fixture = Fixture::with_icons();
    let printed = fixture.ok(&["icons"]);
    assert!(
        printed.starts_with("Open\n  open-icons       4 icons  MIT  Open Icons\n"),
        "{printed}"
    );
    assert_eq!(
        fixture.ok(&["icons", "HOUSE"]),
        "Open Icons (MIT)\n  icons/open-icons/house\n  icons/open-icons/house-plug\n"
    );
    assert_eq!(
        fixture
            .ok(&["icons", "--from", "open-icons"])
            .lines()
            .count(),
        5
    );
    assert!(fixture.ok(&["icons", "zebra"]).contains("No icon"));
    assert!(
        fixture
            .fails(&["icons", "--from", "other"])
            .contains("not an icon library")
    );
    let source = fixture.ok(&["view", "icons/open-icons/arrow"]);
    assert!(source.contains("pub const ARROW: Vector") && !source.contains("HOUSE"));
}

#[test]
fn incular_toml_chooses_the_registry_and_the_directory() {
    let fixture = Fixture::new();
    fixture.write(
        "app/Incular.toml",
        "[app]\nid = \"com.example.demo\"\n[registry]\nurl = \"../registry\"\ndir = \"src/view/parts\"\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-incular"))
        .args(["add", "button"])
        .env_remove("INCULAR_REGISTRY")
        .current_dir(fixture.path("app/src"))
        .output()
        .unwrap();
    let printed = printed(&output);
    assert!(fixture.path("app/src/view/parts/button.rs").exists());
    // The app has no `view` module to declare it in, so it says what to do.
    assert!(printed.contains("Add `mod parts;`"), "{printed}");
    assert!(!fixture.read("app/src/main.rs").contains("parts"));

    fixture.write(
        "app/Incular.toml",
        "[app]\nid = \"com.example.demo\"\n[registry]\ndir = \"src/my-ui\"\n",
    );
    let error = fixture.fails(&["add", "button"]);
    assert!(error.contains("registry.dir"), "{error}");
}

#[test]
fn a_registry_cannot_write_outside_the_component_directory() {
    let fixture = Fixture::new();
    let paths = [
        "../main.rs",
        "/tmp/evil.rs",
        "a/../../evil.rs",
        "..\\evil.rs",
        "C:evil.rs",
        "mod.rs",
        "chart/mod.rs",
        "build.sh",
        ".rs",
    ];
    for path in paths {
        fixture.publish_json(
            "evil",
            &json!({
                "schema": 1, "name": "evil", "title": "", "description": "", "kind": "component",
                "incular": "0.1.6",
                "files": [{"path": path, "sha256": lock::digest("x"), "content": "x"}],
            }),
        );
        let error = fixture.fails(&["add", "evil"]);
        assert!(error.contains("is not a path"), "{path}: {error}");
    }
    assert!(!fixture.path("app/src/ui").exists());
}

#[test]
fn damaged_items_are_refused() {
    let fixture = Fixture::new();
    let item = |change: &[(&str, Value)]| {
        let mut item = json!({
            "schema": 1, "name": "bad", "title": "", "description": "", "kind": "component",
            "incular": "0.1.6",
            "files": [{"path": "bad.rs", "sha256": lock::digest("x"), "content": "x"}],
        });
        for (key, value) in change {
            item[*key] = value.clone();
        }
        item
    };
    let cases = [
        (
            "files",
            json!([{"path": "bad.rs", "sha256": lock::digest("y"), "content": "x"}]),
            "does not match its digest",
        ),
        ("name", json!("other"), "instead of"),
        ("requires", json!(["../button"]), "is not a name"),
        ("incular", json!("newest"), "is not a version"),
        ("dependencies", json!({"--git": "1"}), "is not a crate"),
        (
            "dependencies",
            json!({"rand": "https://x"}),
            "is not a crate",
        ),
        ("schema", json!(2), "cargo install incular-cli"),
        ("files", json!(3), "cannot understand"),
    ];
    for (key, value, expected) in cases {
        fixture.publish_json("bad", &item(&[(key, value)]));
        let error = fixture.fails(&["add", "bad"]);
        assert!(error.contains(expected), "{key}: {error}");
    }
    for name in ["dialog", "../index", "Button", "a/b/c", "/theme", "theme/"] {
        let error = fixture.fails(&["add", name]);
        assert!(error.contains("is not in the registry"), "{error}");
    }
    assert!(!fixture.path("app/src/ui").exists());
}

#[test]
fn a_failed_cargo_add_adds_no_component() {
    let fixture = Fixture::new();
    fixture.publish_json(
        "clock",
        &json!({
            "schema": 1, "name": "clock", "title": "", "description": "", "kind": "component",
            "incular": "0.1.6", "dependencies": {"incular-no-such-crate": "1"},
            "files": [{"path": "clock.rs", "sha256": lock::digest("x"), "content": "x"}],
        }),
    );
    let error = fixture.fails(&["add", "clock", "--offline"]);
    assert!(error.contains("cargo add"), "{error}");
    assert!(!fixture.path("app/src/ui").exists());
}

/// Serves the fixture's registry until the test process ends.
fn serve(directory: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            lines
                .take_while(|line| line.as_ref().is_ok_and(|line| !line.is_empty()))
                .for_each(drop);
            let path = request.split(' ').nth(1).unwrap().trim_start_matches('/');
            let (status, body) = match (path, fs::read(directory.join(path))) {
                ("v1/items/broken.json", _) => ("500 Internal Server Error", Vec::new()),
                (_, Ok(body)) => ("200 OK", body),
                (_, Err(_)) => ("404 Not Found", Vec::new()),
            };
            let length = body.len();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    url
}

#[test]
fn a_registry_can_be_a_url() {
    let fixture = Fixture::new();
    let url = serve(fixture.path("registry"));
    printed(&fixture.run_with(&url, &["add", "button"]));
    assert_eq!(fixture.read("app/src/ui/theme.rs"), "pub struct Theme;\n");
    let missing = error(&fixture.run_with(&url, &["add", "dialog"]));
    assert!(missing.contains("is not in the registry"), "{missing}");
    let broken = error(&fixture.run_with(&url, &["add", "broken"]));
    assert!(broken.contains("cannot download"), "{broken}");
    for command in ["update", "diff"] {
        let offline = error(&fixture.run_with(&url, &[command, "--offline"]));
        assert!(offline.contains("--offline"), "{offline}");
    }
}

#[test]
fn locations_are_https_or_this_computer() {
    let base = Path::new("app");
    let parse = |text| Location::parse(text, base);
    assert_eq!(
        parse("https://example.com/r/").unwrap(),
        Location::Url("https://example.com/r".to_owned())
    );
    assert_eq!(
        parse("../registry").unwrap(),
        Location::Directory(base.join("../registry"))
    );
    for url in [
        "http://localhost:8080",
        "http://127.0.0.1",
        "http://[::1]:1/r",
    ] {
        assert!(matches!(parse(url), Ok(Location::Url(_))), "{url}");
    }
    for url in [
        "",
        "http://example.com",
        "http://localhost.example.com",
        "http://localhost@example.com",
        "http://localhost:x@example.com",
        "ftp://example.com",
        "https://",
    ] {
        assert!(parse(url).is_err(), "{url}");
    }
}

#[test]
fn what_happens_to_a_file_depends_on_who_changed_it() {
    let new = File {
        path: "button.rs".to_owned(),
        sha256: lock::digest("new"),
        content: "new".to_owned(),
    };
    let decide = |current, installed: Option<&str>, overwrite| {
        let installed = installed.map(lock::digest);
        decide(current, installed.as_deref(), &new, overwrite)
    };
    assert_eq!(decide(None, None, false), Change::Add);
    assert_eq!(decide(None, Some("old"), false), Change::Add);
    assert_eq!(decide(Some("new"), None, false), Change::Same);
    assert_eq!(decide(Some("old"), Some("old"), false), Change::Update);
    assert_eq!(decide(Some("mine"), Some("new"), false), Change::Yours);
    assert_eq!(decide(Some("mine"), Some("old"), false), Change::Keep);
    assert_eq!(decide(Some("mine"), None, false), Change::Untracked);
    for installed in [None, Some("old"), Some("new")] {
        assert_eq!(decide(Some("mine"), installed, true), Change::Update);
    }
}

#[test]
fn the_lock_file_survives_a_round_trip_and_says_when_it_is_too_new() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Lock::load(dir.path()).unwrap(), Lock::default());
    let mut lock = Lock::default();
    lock.record("chart", "chart/axis.rs", &lock::digest("axis"));
    lock.save(dir.path()).unwrap();
    assert_eq!(Lock::load(dir.path()).unwrap(), lock);
    let path = dir.path().join(lock::FILE_NAME);
    fs::write(&path, "version = 9\n").unwrap();
    let error = Lock::load(dir.path()).unwrap_err().to_string();
    assert!(error.contains("version 9"), "{error}");
    fs::write(&path, "<<<<<<< HEAD\n").unwrap();
    assert!(Lock::load(dir.path()).is_err());
}

#[test]
fn modules_are_declared_where_rustfmt_wants_them() {
    let cases = [
        ("fn main() {}\n", "mod ui;\n\nfn main() {}\n"),
        ("", "mod ui;\n"),
        (
            "//! Doc.\n#![allow(\n    dead_code\n)]\n\n// About main.\n#[cfg(unix)]\nfn main() {}\n",
            "//! Doc.\n#![allow(\n    dead_code\n)]\n\nmod ui;\n\n// About main.\n#[cfg(unix)]\nfn main() {}\n",
        ),
        (
            "//! Doc.\nuse std::fs;\n",
            "//! Doc.\n\nmod ui;\n\nuse std::fs;\n",
        ),
        (
            "mod app;\n/// Windows.\nmod window;\n\nuse std::fs;\n",
            "mod app;\nmod ui;\n/// Windows.\nmod window;\n\nuse std::fs;\n",
        ),
        (
            "mod app;\r\nfn main() {}\r\n",
            "mod app;\r\nmod ui;\r\nfn main() {}\r\n",
        ),
    ];
    for (before, after) in cases {
        assert_eq!(modules::insert(before, "mod", "ui").as_deref(), Some(after));
        assert!(modules::declares(after, "ui"));
        assert!(!modules::declares(before, "ui"));
    }
    assert_eq!(modules::insert("/* Hm */ fn main() {}", "mod", "ui"), None);
}

#[test]
fn declared_modules_are_found_however_they_are_written() {
    for source in [
        "mod ui;",
        "pub mod ui;",
        "pub(crate) mod ui ;",
        "mod ui {\n}",
        "mod ui; // Ours.",
    ] {
        assert!(modules::declares(source, "ui"), "{source}");
    }
    for source in ["// mod ui;", "mod uis;", "    mod ui;", "mode ui;", ""] {
        assert!(!modules::declares(source, "ui"), "{source}");
    }
}
