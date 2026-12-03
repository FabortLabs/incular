//! Run the generated registry through real Cargo, factory invocation and layout.
#![cfg(feature = "preview-discovery")]

use std::{fs, path::Path, process::Command};

use incular_devtools::{
    preview_project::PreviewProject,
    preview_web_build::{CompiledPreviewWebHost, PreviewLockPolicy, PreviewWebBuildError},
    preview_web_bundle::{PreviewWebBundle, PreviewWebBundleError},
    preview_web_server::PreviewWebServer,
};

const HOST_MAIN: &str = r#"
mod generated_previews;
use incular::{
    config::{Constraints, TextDirection},
    core::{Color, Size},
    rendering::PaintCommand,
    runtime::Runtime,
    semantics::Role,
    widget_previews::PreviewGallery,
    widgets::Directionality,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let title = args.next().unwrap();
    let ink = args.next().map(|ink| ink.parse::<u8>().unwrap());
    let entries = match (ink, generated_previews::PREVIEWS) {
        (Some(_), [only]) => {
            let entry = only.gallery_entry();
            assert_eq!(entry.preview.name(), Some(title.as_str()));
            assert!(only.source_uri.starts_with("file://"));
            assert!(only.line > 0 && only.column > 0);
            vec![entry]
        }
        (None, []) => Vec::new(),
        _ => panic!("unexpected generated preview count"),
    };
    const DOCS: &str = "https://flutter.dev/to/widget-previews";
    let gallery = PreviewGallery::new(entries, DOCS);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, gallery).into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let (picture, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    if let Some(ink) = ink {
        assert_eq!(picture.commands().iter().filter(|command| matches!(
            command, PaintCommand::Rect { color, .. } if *color == Color::rgba(ink, 9, 15, 255)
        )).count(), 1);
    } else {
        let semantics = runtime.tree().semantics();
        assert_eq!(semantics.iter().filter(|(_, node)| node.label.as_deref() == Some(title.as_str())).count(), 1);
        assert!(semantics.iter().any(|(_, node)| node.role == Role::Link && node.label.as_deref() == Some(DOCS)));
        assert!(picture.commands().iter().any(|command| matches!(command, PaintCommand::GlyphRun { .. })));
    }
    println!("preview painted: {title}");
}
"#;

const WEB_HOST: &str = r#"
mod generated_previews;
use incular::{
    config::TextDirection,
    runtime::Application,
    widget_previews::PreviewGallery,
    widgets::Directionality,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn launch() {
    let [only] = generated_previews::PREVIEWS else {
        panic!("expected the selected project's preview");
    };
    let app = Application::new(move |_| {
        let gallery = PreviewGallery::new([only.gallery_entry()], "https://flutter.dev/to/widget-previews");
        Directionality::new(TextDirection::Ltr, gallery).into()
    }).unwrap();
    incular::run(app).unwrap();
}
"#;

const WEB_INDEX: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Selected project's custom preview</title></head>
<body><script type="module">
import init from './app.js';
await init();
</script></body></html>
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
#[ignore = "runs disposable real Cargo preview hosts"]
fn cold_projects_compile_and_mount_their_own_preview_or_empty_gallery() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path().join("default");
    let selected = temp.path().join("selected project");
    let empty = temp.path().join("empty project");
    let workspace = temp.path().join("workspace");
    let member = workspace.join("my_app");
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
    make_project(&empty, &framework, "empty-preview", "Unused", 0);
    put(&empty, "custom/cards.rs", "pub fn ordinary_function() {}\n");
    put(
        &workspace,
        "Cargo.toml",
        "[workspace]\nmembers=['my_app']\nresolver='3'\n",
    );
    make_project(
        &member,
        &framework,
        "member-preview",
        "From workspace member",
        127,
    );
    for project in [&cwd, &selected, &empty, &workspace] {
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
    for (invocation, args, expected_root, title, color) in [
        (&cwd, vec![], &cwd, "From current directory", Some("71")),
        (
            &cwd,
            vec![selected.clone()],
            &selected,
            "From explicit project",
            Some("113"),
        ),
        (&empty, vec![], &empty, "No previews detected", None),
        (
            &member,
            vec![],
            &workspace,
            "From workspace member",
            Some("127"),
        ),
    ] {
        let project = PreviewProject::locate(invocation, &args).unwrap();
        let project_dir = project.root_manifest().parent().unwrap();
        assert_eq!(project_dir, expected_root.canonicalize().unwrap());
        assert!(!project.scaffold_path().exists());
        assert!(!project_dir.join("target").exists());
        let prepared = project
            .prepare_source_scaffold("compiled-fixture", &manifest)
            .unwrap();
        assert_eq!(prepared.preview_count, usize::from(color.is_some()));
        let scaffold = project.scaffold_path();
        put(&scaffold, "src/main.rs", HOST_MAIN);
        assert_eq!(
            fs::read(scaffold.join("Cargo.lock")).unwrap(),
            fs::read(project.root_manifest().with_file_name("Cargo.lock")).unwrap()
        );
        // Add the new local packages while keeping the seeded dependency versions.
        cargo(&scaffold, &target, &["update", "--workspace", "--offline"]);
        eprintln!("Compiling {title}");
        let mut run_args = vec![
            "run",
            "--quiet",
            "--locked",
            "--offline",
            "-j1",
            "--",
            title,
        ];
        run_args.extend(color);
        let output = cargo(&scaffold, &target, &run_args);
        assert_eq!(output.trim(), format!("preview painted: {title}"));
        assert!(
            !project_dir.join("target").exists(),
            "the native app's build directory is not needed"
        );
    }
    assert!(!member.join(".widget_preview").exists());
}

#[test]
#[ignore = "requires the wasm32 Rust target, wasm-bindgen CLI and a Chromium browser"]
fn generated_web_host_serves_the_selected_preview_and_presents_webgpu_pixels() {
    let temp = tempfile::tempdir().unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let framework = repository.join("crates/incular");
    let target = std::env::var_os("INCULAR_PREVIEW_WASM_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| temp.path().join("wasm-target"));
    assert!(target.is_absolute(), "Cargo needs an absolute cache path");
    let cwd = temp.path().join("unselected");
    let selected = temp.path().join("selected project");
    make_project(&cwd, &framework, "unselected-preview", "Unselected", 71);
    make_project(&selected, &framework, "selected-preview", "Selected", 113);
    put(&selected, "web/index.html", WEB_INDEX);
    fs::copy(repository.join("Cargo.lock"), selected.join("Cargo.lock")).unwrap();
    let lock = fs::read_to_string(repository.join("Cargo.lock")).unwrap();
    let bindgen_version = lock
        .split_once("name = \"wasm-bindgen\"\nversion = \"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let manifest = format!(
        "[package]\nname='preview-host'\nversion='0.1.0'\nedition='2024'\n\
         [workspace]\nresolver='3'\n\
         [lib]\nname='custom_preview_module'\ncrate-type=['cdylib']\n\
         [dependencies]\nwasm-bindgen='={bindgen_version}'\n\
         [dependencies.incular]\npath={}\ndefault-features=false\nfeatures=['webgpu']\n\
         [patch.crates-io]\nparley_engine={{path={}}}\nwgpu={{path={}}}\nwgpu-core={{path={}}}\n",
        toml_path(&framework),
        toml_path(&repository.join("vendor/parley_engine")),
        toml_path(&repository.join("vendor/wgpu")),
        toml_path(&repository.join("vendor/wgpu-core")),
    );
    let project = PreviewProject::locate(&cwd, &[selected.clone()]).unwrap();
    let prepared = project
        .prepare_web_source_scaffold("compiled-fixture", &manifest)
        .unwrap();
    assert_eq!(prepared.preview_count, 1);
    assert!(!cwd.join(".widget_preview").exists());
    let scaffold = project.scaffold_path();
    let web = scaffold.join("web");
    assert_eq!(
        fs::read_to_string(web.join("index.html")).unwrap(),
        WEB_INDEX
    );
    put(&scaffold, "src/lib.rs", WEB_HOST);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let source_lock = fs::read(selected.join("Cargo.lock")).unwrap();
    assert!(matches!(
        CompiledPreviewWebHost::build(&scaffold, &target, &cargo, PreviewLockPolicy::Locked),
        Err(PreviewWebBuildError::Cargo {
            operation: "build",
            ..
        })
    ));
    assert_eq!(fs::read(scaffold.join("Cargo.lock")).unwrap(), source_lock);
    let host = CompiledPreviewWebHost::build(
        &scaffold,
        &target,
        &cargo,
        PreviewLockPolicy::ReconcileWorkspace,
    )
    .unwrap();
    assert_eq!(
        host.wasm_path().file_name().unwrap(),
        "custom_preview_module.wasm"
    );
    assert_eq!(fs::read(selected.join("Cargo.lock")).unwrap(), source_lock);
    let host_lock = fs::read(host.lock_path()).unwrap();
    let cached =
        CompiledPreviewWebHost::build(&scaffold, &target, &cargo, PreviewLockPolicy::Locked)
            .unwrap();
    assert_eq!(cached.wasm_path(), host.wasm_path());
    assert_eq!(fs::read(cached.lock_path()).unwrap(), host_lock);
    let wasm = host.wasm_path();
    let bindgen = std::env::var_os("WASM_BINDGEN").unwrap_or_else(|| "wasm-bindgen".into());
    let mismatched_lock = temp.path().join("mismatched.lock");
    fs::write(
        &mismatched_lock,
        "[[package]]\nname='wasm-bindgen'\nversion='0.0.0'\n",
    )
    .unwrap();
    assert!(matches!(
        PreviewWebBundle::prepare(wasm, &mismatched_lock, Some(&web), &bindgen),
        Err(PreviewWebBundleError::BindingVersion { expected, .. }) if expected == "0.0.0"
    ));
    let bundle = PreviewWebBundle::prepare(wasm, host.lock_path(), Some(&web), &bindgen).unwrap();
    assert!(
        !web.join("app.js").exists(),
        "packaging must not change copied project assets",
    );
    assert_eq!(
        fs::read_to_string(bundle.path().join("index.html")).unwrap(),
        WEB_INDEX,
    );
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = runtime
        .block_on(PreviewWebServer::start(bundle.path()))
        .unwrap();
    let output = Command::new("python3")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(repository.join("audits/flutter-3.50.0-parity/check-generated-preview-web.py"))
        .arg(bundle.path())
        .arg(server.url().as_str())
        .output()
        .expect("run the generated web preview in Chromium");
    assert!(
        output.status.success(),
        "preview web smoke failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    eprintln!("{}", String::from_utf8_lossy(&output.stdout).trim());
    assert!(!selected.join("target").exists());
}
