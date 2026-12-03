//! Run the generated registry through real Cargo, factory invocation and layout.
#![cfg(feature = "preview-discovery")]

use std::{fs, path::Path, process::Command};

use incular_devtools::preview_project::PreviewProject;

const HOST_MAIN: &str = r#"
mod generated_previews;
use incular::{
    config::{Constraints, TextDirection},
    core::{Color, Size},
    rendering::PaintCommand,
    runtime::Runtime,
    widget_previews::PreviewGallery,
    widgets::Directionality,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let title = args.next().unwrap();
    let ink = args.next().unwrap().parse::<u8>().unwrap();
    let [only] = generated_previews::PREVIEWS else {
        panic!("expected exactly one generated preview");
    };
    let gallery_entry = only.gallery_entry();
    assert_eq!(gallery_entry.preview.name(), Some(title.as_str()));
    assert!(only.source_uri.starts_with("file://"));
    assert!(only.line > 0 && only.column > 0);
    let gallery = PreviewGallery::new([gallery_entry], "https://example.invalid/preview");
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, gallery).into()).unwrap();
    let (picture, _) = runtime
        .run_frame(Constraints::tight(Size::new(240., 160.)))
        .unwrap();
    assert_eq!(picture.commands().iter().filter(|command| matches!(
        command, PaintCommand::Rect { color, .. } if *color == Color::rgba(ink, 9, 15, 255)
    )).count(), 1);
    println!("preview painted: {title}");
}
"#;

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn toml_path(path: &Path) -> String {
    serde_json::to_string(path.to_str().unwrap()).unwrap()
}

fn make_project(root: &Path, framework: &Path, name: &str, title: &str, red: u8) {
    put(
        root,
        "Cargo.toml",
        &format!(
            "[package]\nname={name:?}\nversion='0.1.0'\nedition='2024'\n\
             [lib]\nname='actual_library_name'\npath='custom/entry.rs'\n\
             [dependencies.incular]\npath={}\ndefault-features=false\n",
            toml_path(framework)
        ),
    );
    put(root, "custom/entry.rs", "pub mod cards;\n");
    put(
        root,
        "custom/cards.rs",
        &format!(
            "incular::widget_preview! {{ {title:?}; pub fn card() {{\n\
             incular::widgets::Widget::box_(incular::core::Size::new(34., 20.), \
             incular::core::Color::rgba({red}, 9, 15, 255))\n}} }}"
        ),
    );
}

fn cargo(host: &Path, target: &Path, args: &[&str]) -> String {
    let executable = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(executable)
        .current_dir(host)
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .args(args)
        .output()
        .expect("run the generated host");
    assert!(
        output.status.success(),
        "Cargo {args:?} failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
#[ignore = "runs two disposable real Cargo preview hosts"]
fn cwd_and_explicit_projects_compile_and_mount_their_own_preview() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path().join("default");
    let selected = temp.path().join("selected project");
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let framework = repository.join("crates/incular");
    let fallback_target = temp.path().join("compiled-hosts");
    let target = std::env::var_os("INCULAR_COMPILED_PREVIEW_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or(fallback_target);
    assert!(
        target.is_absolute(),
        "the standalone Cargo host needs an absolute target dir"
    );

    make_project(
        &cwd,
        &framework,
        "local-preview",
        "From current directory",
        71,
    );
    make_project(
        &selected,
        &framework,
        "selected-preview",
        "From explicit project",
        113,
    );
    for project in [&cwd, &selected] {
        fs::copy(repository.join("Cargo.lock"), project.join("Cargo.lock")).unwrap();
    }
    let manifest = format!(
        "[package]\nname='preview-host'\nversion='0.1.0'\nedition='2024'\n\
         [workspace]\nresolver='3'\n\
         [dependencies.incular]\npath={}\ndefault-features=false\n\
         [patch.crates-io]\n\
         parley_engine={{path={}}}\n",
        toml_path(&framework),
        toml_path(&repository.join("vendor/parley_engine"))
    );
    for (args, title, color) in [
        (vec![], "From current directory", "71"),
        (vec![selected.clone()], "From explicit project", "113"),
    ] {
        let project = PreviewProject::locate(&cwd, &args).unwrap();
        let prepared = project
            .prepare_source_scaffold("compiled-fixture", &manifest)
            .unwrap();
        assert_eq!(prepared.preview_count, 1);
        let scaffold = project.scaffold_path();
        put(&scaffold, "src/main.rs", HOST_MAIN);
        assert_eq!(
            fs::read(scaffold.join("Cargo.lock")).unwrap(),
            fs::read(project.root_manifest().with_file_name("Cargo.lock")).unwrap()
        );
        // Add the new local packages while keeping the seeded dependency versions.
        cargo(&scaffold, &target, &["update", "--workspace", "--offline"]);
        eprintln!("Compiling {title}");
        let output = cargo(
            &scaffold,
            &target,
            &[
                "run",
                "--quiet",
                "--locked",
                "--offline",
                "-j1",
                "--",
                title,
                color,
            ],
        );
        assert_eq!(output.trim(), format!("preview painted: {title}"));
    }
}
