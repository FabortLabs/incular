//! Run the generated registry through real Cargo, factory invocation and layout.
#![cfg(feature = "preview-discovery")]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

use incular_devtools::{
    preview_project::PreviewProject,
    preview_web_build::{CompiledPreviewWebHost, PreviewLockPolicy, PreviewWebBuildError},
    preview_web_bundle::{PreviewWebBundle, PreviewWebBundleError},
    preview_web_host::{PreparedPreviewWebHost, PreviewWebHostOptions},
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

const WEB_INDEX: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Selected project's custom preview</title></head>
<body><script type="module">
import init from './app.js';
window.__previewReadyFrames = 0;
window.addEventListener("flutter-first-frame", () => window.__previewReadyFrames++);
await init();
</script></body></html>
"#;

/// `incular-preview` belongs to another package, so Cargo does not give this
/// test binary its path. Build it once into the same target directory.
fn incular_preview() -> &'static Path {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    BINARY.get_or_init(|| {
        // The test binary is `target/<profile>/deps/suite-<hash>`.
        let profile_dir = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(Path::parent)
            .unwrap()
            .to_path_buf();
        let profile = match profile_dir.file_name().unwrap().to_str().unwrap() {
            "debug" => "dev",
            other => other,
        };
        let status = Command::new(env!("CARGO"))
            .args(["build", "--profile", profile, "-p", "incular-devtools"])
            .args([
                "--bin",
                "incular-preview",
                "--features",
                "preview-discovery",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "building incular-preview failed");
        profile_dir.join(format!("incular-preview{}", std::env::consts::EXE_SUFFIX))
    })
}

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn toml_path(path: &Path) -> String {
    serde_json::to_string(path.to_str().unwrap()).unwrap()
}

fn web_manifest(repository: &Path, framework: &Path) -> String {
    let lock = fs::read_to_string(repository.join("Cargo.lock")).unwrap();
    let bindgen_version = lock
        .split_once("name = \"wasm-bindgen\"\nversion = \"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    format!(
        "[package]\nname='preview-host'\nversion='0.1.0'\nedition='2024'\n\
         [workspace]\nresolver='3'\n\
         [lib]\nname='custom_preview_module'\ncrate-type=['cdylib']\n\
         [dependencies]\nwasm-bindgen='={bindgen_version}'\n\
         [dependencies.incular]\npath={}\ndefault-features=false\nfeatures=['webgpu']\n\
         [patch.crates-io]\nparley_engine={{path={}}}\nwgpu={{path={}}}\nwgpu-core={{path={}}}\n",
        toml_path(framework),
        toml_path(&repository.join("vendor/parley_engine")),
        toml_path(&repository.join("vendor/wgpu")),
        toml_path(&repository.join("vendor/wgpu-core")),
    )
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
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-devtools"))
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
    // Keep the public import independent of the selected module's file name.
    fs::rename(
        selected.join("custom/cards.rs"),
        selected.join("custom/selected_card.rs"),
    )
    .unwrap();
    put(
        &selected,
        "custom/entry.rs",
        "#[path = \"selected_card.rs\"] pub mod cards;\n",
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
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-devtools"))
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
    let card_file = selected.join("custom/cards.rs");
    let mut selected_cards = fs::read_to_string(&card_file).unwrap();
    selected_cards.push_str(
        r#"
        incular::widget_preview! { "Second selected card"; pub fn second_card() {
            incular::widgets::Widget::box_(incular::core::Size::new(22., 12.),
            incular::core::Color::rgba(157, 9, 15, 255))
        } }
    "#,
    );
    fs::write(&card_file, &selected_cards).unwrap();
    put(&selected, "web/index.html", WEB_INDEX);
    fs::copy(repository.join("Cargo.lock"), selected.join("Cargo.lock")).unwrap();
    let manifest = web_manifest(&repository, &framework);
    let project = PreviewProject::locate(&cwd, std::slice::from_ref(&selected)).unwrap();
    let scaffold = project.scaffold_path();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let bindgen = std::env::var_os("WASM_BINDGEN").unwrap_or_else(|| "wasm-bindgen".into());
    let source_lock = fs::read(selected.join("Cargo.lock")).unwrap();
    let options = PreviewWebHostOptions {
        sdk_version: "compiled-fixture",
        host_manifest: &manifest,
        target_dir: &target,
        cargo: &cargo,
        wasm_bindgen: &bindgen,
        lock_policy: PreviewLockPolicy::ReconcileWorkspace,
    };
    let prepared = PreparedPreviewWebHost::prepare(&project, &options).unwrap();
    assert_eq!(prepared.preview_count(), 2);
    assert!(!cwd.join(".widget_preview").exists());
    let web = scaffold.join("web");
    assert_eq!(
        fs::read_to_string(web.join("index.html")).unwrap(),
        WEB_INDEX
    );
    assert_eq!(fs::read(selected.join("Cargo.lock")).unwrap(), source_lock);
    let host_lock = fs::read(scaffold.join("Cargo.lock")).unwrap();
    let cached =
        CompiledPreviewWebHost::build(&scaffold, &target, &cargo, PreviewLockPolicy::Locked)
            .unwrap();
    assert_eq!(fs::read(cached.lock_path()).unwrap(), host_lock);
    assert_eq!(
        cached.wasm_path().file_name().unwrap(),
        "custom_preview_module.wasm"
    );
    let wasm = cached.wasm_path();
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
    assert!(
        !web.join("app.js").exists(),
        "packaging must not change copied project assets",
    );
    assert_eq!(
        fs::read_to_string(prepared.bundle_path().join("index.html")).unwrap(),
        WEB_INDEX,
    );
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let mut server = runtime.block_on(prepared.serve_reloadable()).unwrap();
    let entry = server.url().clone();
    let check_browser = |build: &PreparedPreviewWebHost, url: &str, red: u8| {
        let output = Command::new("python3")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg(repository.join("audits/flutter-3.50.0-parity/check-generated-preview-web.py"))
            .arg(build.bundle_path())
            .arg(url)
            .arg("--selected-red")
            .arg(red.to_string())
            .output()
            .expect("run the generated web preview in Chromium");
        assert!(
            output.status.success(),
            "preview web smoke failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        eprintln!("{}", String::from_utf8_lossy(&output.stdout).trim());
    };
    check_browser(&prepared, server.url().as_str(), 113);

    // Clean only the generated scaffold in this disposable fixture. The
    // running server and its packaged WebGPU frame must not depend on it.
    fs::remove_dir_all(&scaffold).unwrap();
    assert!(!scaffold.exists());
    assert_eq!(fs::read(selected.join("Cargo.lock")).unwrap(), source_lock);
    check_browser(&prepared, server.url().as_str(), 113);

    let changed_cards = selected_cards.replace("113, 9, 15", "129, 9, 15");
    assert_ne!(changed_cards, selected_cards);
    fs::write(&card_file, changed_cards).unwrap();
    let recovered = PreparedPreviewWebHost::prepare(&project, &options).unwrap();
    assert_eq!(recovered.preview_count(), 2);
    assert!(scaffold.join("Cargo.lock").is_file());
    assert_eq!(fs::read(selected.join("Cargo.lock")).unwrap(), source_lock);
    runtime.block_on(recovered.publish_to(&mut server)).unwrap();
    assert_eq!(server.url(), &entry);
    check_browser(&recovered, entry.as_str(), 129);
    runtime.block_on(server.close());
    assert!(!selected.join("target").exists());
    fs::remove_dir_all(selected.join("web")).unwrap();
    let packaged_without_a_custom_index = PreparedPreviewWebHost::prepare(
        &project,
        &PreviewWebHostOptions {
            lock_policy: PreviewLockPolicy::Locked,
            ..options
        },
    )
    .unwrap();
    let index = fs::read_to_string(
        packaged_without_a_custom_index
            .bundle_path()
            .join("index.html"),
    )
    .unwrap();
    assert!(!index.contains("Selected project's custom preview"));
    assert!(index.contains("Incular widget previews"));
    assert_eq!(
        fs::read_to_string(web.join("index.html")).unwrap(),
        WEB_INDEX
    );
}

#[test]
#[ignore = "requires the wasm32 Rust target"]
fn web_build_rejects_stale_lock_without_rewriting_it() {
    let scratch = tempfile::tempdir().unwrap();
    put(
        scratch.path(),
        "Cargo.toml",
        "[package]\nname='preview-test'\nversion='0.1.0'\nedition='2024'\n[lib]\ncrate-type=['cdylib']\n[workspace]\n",
    );
    put(scratch.path(), "src/lib.rs", "pub fn demo() {}");
    let original = "version = 4\n";
    put(scratch.path(), "Cargo.lock", original);
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    assert!(matches!(
        CompiledPreviewWebHost::build(
            scratch.path(),
            &scratch.path().join("cache"),
            &cargo,
            PreviewLockPolicy::Locked,
        ),
        Err(PreviewWebBuildError::Cargo {
            operation: "build",
            ..
        })
    ));
    assert_eq!(
        fs::read_to_string(scratch.path().join("Cargo.lock")).unwrap(),
        original
    );
}

#[test]
#[ignore = "compiles and starts a real server-only widget preview process"]
fn web_server_machine_start_reports_its_pid_and_a_serving_url() {
    exercise_machine_start(false, MachineReload::None);
}

#[test]
#[ignore = "compiles and exchanges preference requests with a real preview process"]
fn web_server_machine_preferences_round_trip_through_the_running_host() {
    exercise_machine_start_in(false, MachineReload::None, MachineProject::Preferences);
}

#[test]
#[ignore = "rebuilds a real preview while its preference session stays connected"]
fn web_server_machine_preferences_survive_a_failed_and_successful_restart() {
    exercise_machine_start_in(false, MachineReload::Manual, MachineProject::Preferences);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles and runs the real preview command and its Chromium child"]
fn browser_machine_start_opens_the_preview_and_renders_webgpu() {
    exercise_machine_start(true, MachineReload::None);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles and opens the selected preview from its working directory"]
fn browser_machine_start_from_cwd_reports_one_timing_and_renders_its_factory() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::CurrentDirectory);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles a large gallery and scrolls the real Chromium preview"]
fn browser_preview_gallery_scroll_reveals_the_last_factory() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::TallGallery);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles the real browser gallery and tests its live search field"]
fn browser_preview_gallery_search_filters_and_clears_without_losing_focus() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::SearchGallery);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles the real browser gallery and activates its empty-state help link"]
fn browser_preview_empty_gallery_opens_documentation_on_activation() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::EmptyGallery);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles the real WebGPU gallery with a version-only workspace dependency"]
fn browser_preview_resolves_and_renders_a_local_workspace_peer() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::WorkspacePeer);
}

#[cfg(unix)]
#[test]
#[ignore = "compiles and renders explicit IDE theme inputs in the preview browser"]
fn browser_preview_applies_theme_inputs_to_the_live_gallery() {
    exercise_machine_start_in(true, MachineReload::None, MachineProject::ThemeSettings);
}

#[test]
#[ignore = "compiles and restarts a real server-only widget preview process"]
fn web_server_machine_restart_keeps_its_url_and_its_bundle_on_failure() {
    exercise_machine_start(false, MachineReload::Manual);
}

#[test]
#[ignore = "compiles a live preview and sends correlated restart requests on its machine pipe"]
fn web_server_machine_control_accepts_and_executes_a_hot_restart() {
    exercise_machine_start(false, MachineReload::Rpc);
}

#[cfg(unix)]
#[test]
#[ignore = "rebuilds a real preview and observes the original Chromium tab"]
fn browser_machine_restart_updates_the_original_chromium_tab() {
    exercise_machine_start(true, MachineReload::Manual);
}

#[cfg(all(unix, feature = "preview-watch"))]
#[test]
#[ignore = "compiles, watches, and renders in the real WebGPU preview process"]
fn browser_watches_new_explicit_module_in_the_existing_preview_tab() {
    exercise_machine_start(true, MachineReload::Watch);
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MachineReload {
    None,
    Manual,
    Rpc,
    #[cfg(all(unix, feature = "preview-watch"))]
    Watch,
}

fn exercise_machine_start(launch_browser: bool, reload: MachineReload) {
    exercise_machine_start_in(launch_browser, reload, MachineProject::Explicit);
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MachineProject {
    Explicit,
    CurrentDirectory,
    TallGallery,
    SearchGallery,
    EmptyGallery,
    WorkspacePeer,
    ThemeSettings,
    Preferences,
}

fn exercise_machine_start_in(launch_browser: bool, reload: MachineReload, project: MachineProject) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{Ipv4Addr, TcpStream},
        process::{Child, Stdio},
        sync::mpsc,
        time::{Duration, Instant},
    };

    let restart_on_stdin = matches!(reload, MachineReload::Manual | MachineReload::Rpc);
    let watching = reload != MachineReload::None && !restart_on_stdin;

    struct Process(Child);
    impl Drop for Process {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-devtools"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let framework = repo.join("crates/incular");
    let invocation = temp.path().join("unselected");
    fs::create_dir(&invocation).unwrap();
    let selected = temp.path().join("selected project");
    make_project(
        &selected,
        &framework,
        "selected-preview",
        "CLI selected",
        113,
    );
    let tall = project == MachineProject::TallGallery;
    let search = project == MachineProject::SearchGallery;
    let empty = project == MachineProject::EmptyGallery;
    let workspace_peer = project == MachineProject::WorkspacePeer;
    let theme = project == MachineProject::ThemeSettings;
    if theme {
        put(
            &selected,
            "custom/cards.rs",
            r#"
            incular::widget_preview! { "CLI selected"; pub fn card() {
                incular::widgets::Builder::new(|context| {
                    use incular::{config::Brightness, widget_previews::ide_theme::IdeTheme};
                    let red = match context.find::<IdeTheme>() {
                        Some(theme) if theme.brightness() == Brightness::Dark => 129,
                        Some(theme) if theme.foreground_color
                            == Some(incular::core::Color::rgba(18, 52, 86, 255)) => 113,
                        Some(_) => 200,
                        None => 113,
                    };
                    incular::widgets::Widget::box_(
                        incular::core::Size::new(34., 20.),
                        incular::core::Color::rgba(red, 9, 15, 255),
                    )
                }).into()
            } }
        "#,
        );
    }
    if workspace_peer {
        let manifest = selected.join("Cargo.toml");
        let mut source = fs::read_to_string(&manifest).unwrap();
        source.push_str(
            "
[dependencies.preview_peer]
version='0.1'

[workspace]
members=['peer']
resolver='3'
",
        );
        fs::write(&manifest, source).unwrap();
        put(
            &selected,
            "peer/Cargo.toml",
            "[package]
name='preview_peer'
version='0.1.0'
edition='2024'
",
        );
        put(&selected, "peer/src/lib.rs", "pub fn red() -> u8 { 113 }");
        let cards = selected.join("custom/cards.rs");
        let original = fs::read_to_string(&cards).unwrap();
        let linked = original.replace(
            "Color::rgba(113, 9, 15, 255)",
            "Color::rgba(preview_peer::red(), 9, 15, 255)",
        );
        assert_ne!(linked, original);
        fs::write(cards, linked).unwrap();
    }
    if empty {
        put(&selected, "custom/cards.rs", "pub fn ordinary() {}");
    }
    if tall || search {
        let cards = selected.join("custom/cards.rs");
        let final_card = fs::read_to_string(&cards).unwrap();
        let (width, height) = if tall { (600, 920) } else { (34, 20) };
        fs::write(
            &cards,
            format!(
                r#"
            incular::widget_preview! {{ "Blue first preview"; pub fn first_card() {{
                incular::widgets::Widget::box_(
                    incular::core::Size::new({width}., {height}.),
                    incular::core::Color::rgba(11, 93, 162, 255),
                )
            }} }}
            {final_card}
        "#
            ),
        )
        .unwrap();
    }
    let declaration = selected.join("custom/entry.rs");
    let card = watching.then(|| {
        let sample = fs::read_to_string(selected.join("custom/cards.rs")).unwrap();
        fs::remove_file(selected.join("custom/cards.rs")).unwrap();
        fs::write(&declaration, "pub fn ordinary() {}").unwrap();
        sample
    });
    put(&selected, "web/index.html", WEB_INDEX);
    fs::copy(repo.join("Cargo.lock"), selected.join("Cargo.lock")).unwrap();
    let source_lock = fs::read(selected.join("Cargo.lock")).unwrap();
    let template = temp.path().join("host-template.toml");
    fs::write(&template, web_manifest(&repo, &framework)).unwrap();
    let cache = std::env::var_os("INCULAR_PREVIEW_WASM_TARGET")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| temp.path().join("cache"));
    let diagnostics = temp.path().join("stderr");
    let mut command = Command::new(incular_preview());
    let implicit = project == MachineProject::CurrentDirectory;
    command
        .current_dir(if implicit { &selected } else { &invocation })
        .args(["start", "--machine"]);
    let profile_path = temp.path().join("browser-profile-path");
    if launch_browser {
        configure_test_browser(&mut command, temp.path(), &profile_path);
        command.arg("--headless");
    } else {
        command.arg("--web-server");
    }
    if restart_on_stdin {
        command.arg("--restart-on-stdin").stdin(Stdio::piped());
    } else if !watching {
        command.arg("--no-watch");
    }
    if !implicit {
        command.arg("../selected project");
    }
    let preference_file = (project == MachineProject::Preferences).then(|| {
        let path = temp.path().join("app settings/preferences.json");
        command
            .arg("--preference-file")
            .arg(&path)
            .stdin(Stdio::piped());
        path
    });
    let startup = Instant::now();
    let mut child = Process(
        command
            .arg("--host-manifest")
            .arg(template)
            .arg("--target-dir")
            .arg(cache)
            .stdout(Stdio::piped())
            .stderr(fs::File::create(&diagnostics).unwrap())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (send, lines) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let next_for = |duration| {
        let line = lines
            .recv_timeout(duration)
            .unwrap_or_else(|error| {
                panic!("{error}: {}", fs::read_to_string(&diagnostics).unwrap());
            })
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value.as_array().unwrap().len(), 1);
        value[0].clone()
    };
    let next = || next_for(Duration::from_secs(180));
    let initializing = next();
    assert_eq!(initializing["event"], "widget_preview.initializing");
    assert_eq!(initializing["params"]["pid"], child.0.id());
    let started = next_for(Duration::from_secs(300));
    assert_eq!(started["event"], "widget_preview.started");
    let reported_ms = started["params"]["startupMillis"].as_f64().unwrap();
    assert!(reported_ms > 0.);
    assert!(reported_ms <= startup.elapsed().as_secs_f64() * 1000.);
    if !watching {
        let count = if empty {
            0
        } else if tall || search {
            2
        } else {
            1
        };
        assert_eq!(started["params"]["previewCount"], count);
        let registry =
            fs::read_to_string(selected.join(".widget_preview/src/generated_previews.rs")).unwrap();
        assert_eq!(
            registry.contains("use ::actual_library_name::cards as _i1;"),
            !empty
        );
        assert_eq!(registry.contains("build: _i1::card"), !empty);
        assert_eq!(registry.contains("custom/cards.rs"), !empty);
        if workspace_peer {
            let manifest: toml::Table =
                fs::read_to_string(selected.join(".widget_preview/Cargo.toml"))
                    .unwrap()
                    .parse()
                    .unwrap();
            let path = selected.join("peer").canonicalize().unwrap();
            let expected = path.to_str().unwrap().replace('\\', "/");
            assert_eq!(
                manifest["dependencies"]["preview_peer"]["path"].as_str(),
                Some(expected.as_str())
            );
            assert_eq!(
                manifest["patch"]["crates-io"]["preview_peer"]["path"].as_str(),
                Some(expected.as_str())
            );
        }
    }
    let url = url::Url::parse(started["params"]["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(url.scheme(), "http");

    let port = url.port().unwrap();
    let response = |route: &str| {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        write!(
            stream,
            "GET {route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let separator = response
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
            .unwrap();
        let body = response.split_off(separator + 4);
        (String::from_utf8(response).unwrap(), body)
    };
    let get = |route: &str| {
        let (headers, body) = response(route);
        assert!(
            headers.starts_with("HTTP/1.1 200 OK\r\n"),
            "{route}: {headers}"
        );
        body
    };
    let generation = || {
        let (headers, _) = response("/");
        assert!(headers.starts_with("HTTP/1.1 307 "), "{headers}");
        headers
            .lines()
            .find_map(|line| line.strip_prefix("Location: "))
            .unwrap()
            .to_owned()
    };
    let entry = if reload != MachineReload::None {
        generation()
    } else {
        "/".into()
    };
    assert_eq!(get(&entry), WEB_INDEX.as_bytes());
    let old_wasm = get(&format!("{entry}app_bg.wasm"));
    assert!(old_wasm.starts_with(b"\0asm"));

    if let Some(path) = &preference_file {
        use serde_json::json;
        let mut rpc = |id: u32, method: &str, params: serde_json::Value| {
            let stdin = child.0.stdin.as_mut().unwrap();
            writeln!(
                stdin,
                "{}",
                json!({"id":id,"method":method,"params":params})
            )
            .unwrap();
            stdin.flush().unwrap();
            let response = next_for(Duration::from_secs(10));
            assert_eq!(response["event"], "widget_preview.preferenceResponse");
            assert_eq!(response["params"]["id"], id);
            response["params"].clone()
        };
        let read_disk =
            || serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap();
        let success = json!({"type":"Success"});
        assert_eq!(
            rpc(1, "getPreference", json!({"key":"myKey"}))["error"]["code"],
            200
        );
        assert!(fs::read(path).unwrap().is_empty());
        for (start, value) in [(2, "foo"), (4, "bar")] {
            assert_eq!(
                rpc(start, "setPreference", json!({"key":"myKey","value":value}))["result"],
                success
            );
            assert_eq!(
                rpc(start + 1, "getPreference", json!({"key":"myKey"}))["result"],
                json!({"type":"StringResponse","value":value})
            );
            assert_eq!(read_disk(), json!({"myKey":value}));
        }
        assert_eq!(
            rpc(6, "setPreference", json!({"key":"flag","value":true}))["result"],
            success
        );
        assert_eq!(
            rpc(7, "getPreference", json!({"key":"flag"}))["result"],
            json!({"type":"BoolResponse","value":true})
        );
        assert_eq!(read_disk(), json!({"myKey":"bar","flag":true}));
        assert_eq!(
            rpc(8, "setPreference", json!({"key":"myKey"}))["error"]["code"],
            -32602
        );
        assert_eq!(rpc(9, "notAMethod", json!({}))["error"]["code"], -32601);
        assert_eq!(
            rpc(10, "setPreference", json!({"key":"myKey","value":null}))["result"],
            success
        );
        assert_eq!(
            rpc(11, "getPreference", json!({"key":"myKey"}))["error"]["code"],
            200
        );
        assert_eq!(read_disk(), json!({"flag":true}));

        // A malformed or oversized line must not contaminate the next
        // frame. Write all three together while the same host is serving.
        let stdin = child.0.stdin.as_mut().unwrap();
        writeln!(stdin, "{{").unwrap();
        writeln!(stdin, "{}", "x".repeat(64 * 1024 + 1)).unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"id":"next","method":"getPreference","params":{"key":"flag"}})
        )
        .unwrap();
        stdin.flush().unwrap();
        for code in [-32700, -32600] {
            let invalid = next_for(Duration::from_secs(10));
            assert_eq!(invalid["event"], "widget_preview.preferenceResponse");
            assert_eq!(invalid["params"]["error"]["code"], code);
            assert!(invalid["params"]["id"].is_null());
        }
        let good = next_for(Duration::from_secs(10));
        assert_eq!(
            good["params"],
            json!({"id":"next","result":{"type":"BoolResponse","value":true}})
        );

        let reopened = incular_devtools::PreviewPreferences::open(path).unwrap();
        assert_eq!(reopened.get("myKey"), None);
        assert!(reopened.get_flag("flag", false).unwrap());
        assert_eq!(get(&format!("{entry}app_bg.wasm")), old_wasm);
        assert!(response("/preferences.json").0.starts_with("HTTP/1.1 404 "));
    }

    let browser_pixels =
        |route: &str, color: &str, expected_target: Option<&str>, seed_location: Option<&str>| {
            let mut command = Command::new("python3");
            command
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .arg(repo.join("audits/flutter-3.50.0-parity/check-cli-launched-preview-web.py"))
                .arg(&profile_path)
                .arg(url.join(route).unwrap().as_str())
                .arg(color);
            if let Some(expected) = expected_target {
                command.arg(expected);
            }
            if let Some(suffix) = seed_location {
                command.env("INCULAR_PREVIEW_TEST_LOCATION_SUFFIX", suffix);
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
                fs::read_to_string(&diagnostics).unwrap(),
            );
            let stdout = String::from_utf8(output.stdout).unwrap();
            eprintln!("{}", stdout.trim());
            stdout
                .lines()
                .find_map(|line| line.strip_prefix("target="))
                .unwrap()
                .to_owned()
        };

    if let Some(card) = card {
        assert_eq!(started["params"]["previewCount"], 0);
        let target = browser_pixels(&entry, "empty", None, None);

        put(&selected, "parts/selected_card.rs", &card);
        fs::write(
            &declaration,
            r#"#[path = "../parts/selected_card.rs"] pub mod ui_cards;"#,
        )
        .unwrap();
        let added = next();
        assert_eq!(added["event"], "widget_preview.restarted", "{added}");
        assert_eq!(added["params"]["previewCount"], 1);
        assert_eq!(added["params"]["url"], url.as_str());
        let registry_path = selected.join(".widget_preview/src/generated_previews.rs");
        let generated = fs::read_to_string(&registry_path).unwrap();
        assert!(generated.contains("use ::actual_library_name::ui_cards as _i1;"));
        assert!(generated.contains("build: _i1::card"));
        assert!(generated.contains("parts/selected_card.rs"));
        let first = generation();
        assert_ne!(first, entry);
        let first_wasm = get(&format!("{first}app_bg.wasm"));
        assert_ne!(first_wasm, old_wasm);
        browser_pixels(&first, "113", Some(&target), None);

        let path = selected.join("parts/selected_card.rs");
        fs::write(&path, "incular::widget_preview! { invalid").unwrap();
        let failure = next();
        assert_eq!(
            failure["event"], "widget_preview.restartFailed",
            "{failure}"
        );
        assert_eq!(generation(), first);
        assert_eq!(get(&format!("{first}app_bg.wasm")), first_wasm);
        browser_pixels(&first, "113", Some(&target), None);

        let changed = card
            .replace("CLI selected", "Edited preview")
            .replace("113, 9, 15", "129, 9, 15");
        put(&selected, "parts/selected_card.tmp", &changed);
        fs::rename(selected.join("parts/selected_card.tmp"), &path).unwrap();
        let modified = next();
        assert_eq!(modified["event"], "widget_preview.restarted", "{modified}");
        assert_eq!(modified["params"]["previewCount"], 1);
        let generated = fs::read_to_string(&registry_path).unwrap();
        assert!(generated.contains("name: Some(\"Edited preview\")"));
        assert!(!generated.contains("CLI selected"));
        let second = generation();
        assert_ne!(second, first);
        browser_pixels(&second, "129", Some(&target), None);

        fs::write(&declaration, "pub fn ordinary() {}").unwrap();
        let removed = next();
        assert_eq!(removed["event"], "widget_preview.restarted", "{removed}");
        assert_eq!(removed["params"]["previewCount"], 0);
        assert!(
            !fs::read_to_string(&registry_path)
                .unwrap()
                .contains("::ui_cards")
        );
        let third = generation();
        assert_ne!(third, second);
        browser_pixels(&third, "empty", Some(&target), None);
    }

    if restart_on_stdin {
        const SETTINGS: &str = "?theme=light&backgroundColor=%23fafafa#active-preview";
        let target = launch_browser.then(|| browser_pixels(&entry, "113", None, Some(SETTINGS)));
        let scaffold = selected.join(".widget_preview");
        let generated_files =
            ["Cargo.toml", "src/lib.rs", "src/generated_previews.rs"].map(|file| {
                let path = scaffold.join(file);
                let clean = fs::read(&path).unwrap();
                (path, clean)
            });
        let card_file = selected.join("custom/cards.rs");
        let old_source = fs::read_to_string(&card_file).unwrap();
        let broken = old_source.replace("Color::rgba", "Color::no_such_color_constructor");
        assert_ne!(old_source, broken);
        fs::write(&card_file, broken).unwrap();
        fs::remove_dir_all(selected.join(".widget_preview")).unwrap();
        let restart = |child: &mut Child, id: u32, line: &[u8]| {
            let input = child.stdin.as_mut().unwrap();
            if reload == MachineReload::Rpc {
                writeln!(
                    input,
                    "{}",
                    serde_json::json!({"id":id,"method":"hotRestartPreviewer"}),
                )
                .unwrap();
                input.flush().unwrap();
                let accepted = next_for(Duration::from_secs(10));
                assert_eq!(accepted["event"], "widget_preview.controlResponse");
                assert_eq!(
                    accepted["params"],
                    serde_json::json!({"id":id,"result":{"type":"Success"}}),
                );
            } else {
                input.write_all(line).unwrap();
            }
        };
        if reload == MachineReload::Rpc {
            let input = child.0.stdin.as_mut().unwrap();
            writeln!(
                input,
                "{}",
                serde_json::json!({"id":0,"method":"hotRestartPreviewer","params":{"unexpected":true}}),
            ).unwrap();
            input.flush().unwrap();
            let rejected = next_for(Duration::from_secs(10));
            assert_eq!(rejected["event"], "widget_preview.controlResponse");
            assert_eq!(rejected["params"]["id"], 0);
            assert_eq!(rejected["params"]["error"]["code"], -32602);
            assert_eq!(generation(), entry);
        }
        restart(&mut child.0, 1, b"restart\n");
        let failed = next();
        assert_eq!(failed["event"], "widget_preview.restartFailed", "{failed}");
        assert_eq!(failed["params"]["url"], url.as_str());
        assert!(
            failed["params"]["error"]
                .as_str()
                .unwrap()
                .contains("no_such_color_constructor"),
            "{failed}"
        );
        assert_eq!(
            generation(),
            entry,
            "failed builds must not advance the generation"
        );
        assert!(
            get(&format!("{entry}app_bg.wasm")) == old_wasm,
            "failure replaced the previously served WASM"
        );

        if let Some(target) = target.as_deref() {
            browser_pixels(&format!("{entry}{SETTINGS}"), "113", Some(target), None);
        }

        let new_source = old_source.replace("113, 9, 15", "129, 9, 15");
        assert_ne!(new_source, old_source);
        fs::write(&card_file, new_source).unwrap();
        // Preserve the scaffold's recorded version and input fingerprints.
        // Existing but locally damaged generator-owned files must be restored.
        for (path, _) in &generated_files {
            fs::write(path, "[locally damaged generated file").unwrap();
        }
        let new_index = WEB_INDEX.replace("custom preview", "rebuilt preview");
        put(&selected, "web/index.html", &new_index);
        restart(&mut child.0, 2, b"restart\r\n");
        let restarted = next();
        assert_eq!(
            restarted["event"], "widget_preview.restarted",
            "{restarted}"
        );
        assert_eq!(restarted["params"]["url"], url.as_str());
        for (path, clean) in &generated_files {
            assert_eq!(&fs::read(path).unwrap(), clean, "{}", path.display());
        }
        let current = generation();
        assert_ne!(entry, current);
        assert_eq!(get(&current), new_index.as_bytes());
        let new_wasm = get(&format!("{current}app_bg.wasm"));
        assert!(new_wasm.starts_with(b"\0asm"));
        assert!(new_wasm != old_wasm, "the replacement WASM did not change");
        assert_eq!(get(&entry), WEB_INDEX.as_bytes());
        assert!(
            get(&format!("{entry}app_bg.wasm")) == old_wasm,
            "publishing a replacement changed the previous generation"
        );
        if let Some(target) = target.as_deref() {
            browser_pixels(&format!("{current}{SETTINGS}"), "129", Some(target), None);
        }
    }
    assert!(child.0.try_wait().unwrap().is_none());
    assert!(!invocation.join(".widget_preview").exists());
    assert_eq!(fs::read(selected.join("Cargo.lock")).unwrap(), source_lock);
    if launch_browser && reload == MachineReload::None {
        let mut verify = Command::new("python3");
        verify
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg(repo.join("audits/flutter-3.50.0-parity/check-cli-launched-preview-web.py"))
            .arg(&profile_path)
            .arg(url.as_str());
        if tall {
            verify.arg("--reveal");
        }
        if search {
            verify.arg("--search");
        }
        if empty {
            verify.arg("--documentation");
        }
        if theme {
            verify.arg("--theme");
        }
        let output = verify.output().unwrap();
        let stopped = child.0.try_wait().unwrap().is_none();
        if stopped {
            let status = Command::new("kill")
                .args(["-INT", &child.0.id().to_string()])
                .status()
                .unwrap();
            assert!(status.success());
            assert!(child.0.wait().unwrap().success());
            assert!(!Path::new(fs::read_to_string(&profile_path).unwrap().trim()).exists());
        }
        assert!(
            output.status.success(),
            "{}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
            fs::read_to_string(&diagnostics).unwrap(),
        );
        eprintln!("{}", String::from_utf8_lossy(&output.stdout).trim());
    }
    if restart_on_stdin && let Some(path) = &preference_file {
        let stdin = child.0.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"id":"after","method":"getPreference","params":{"key":"flag"}}),
        )
        .unwrap();
        stdin.flush().unwrap();
        let response = next_for(Duration::from_secs(10));
        assert_eq!(response["event"], "widget_preview.preferenceResponse");
        assert_eq!(
            response["params"],
            serde_json::json!({"id":"after","result":{"type":"BoolResponse","value":true}}),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(),
            serde_json::json!({"flag":true}),
        );
    }

    #[cfg(unix)]
    if reload != MachineReload::None {
        let status = Command::new("kill")
            .args(["-INT", &child.0.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let now = std::time::Instant::now;
        let close_deadline = now() + Duration::from_secs(10);
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {
            assert!(
                now() < close_deadline,
                "preview server stayed open after Ctrl-C"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let deadline = now() + Duration::from_secs(if watching { 60 } else { 10 });
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "preview did not shut down after Ctrl-C: {}",
                fs::read_to_string(&diagnostics).unwrap()
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(status.success());
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
        if launch_browser {
            assert!(!Path::new(fs::read_to_string(&profile_path).unwrap().trim()).exists());
        }
    }
    drop(child);
    reader.join().unwrap();
    for line in lines.try_iter() {
        let value: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        assert_ne!(value[0]["event"], "widget_preview.started");
        assert!(value[0]["params"].get("startupMillis").is_none());
    }
}

#[cfg(unix)]
fn configure_test_browser(command: &mut Command, root: &Path, profile: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let wrapper = root.join("chromium-wrapper");
    let browser = std::env::var_os("CHROME_EXECUTABLE").unwrap_or_else(|| "chromium".into());
    put(
        root,
        "chromium-wrapper",
        r#"#!/bin/sh
for arg in "$@"; do
    case "$arg" in --user-data-dir=*) printf '%s\n' "${arg#*=}" > "$PREVIEW_PROFILE_FILE";; esac
done
exec "$PREVIEW_TEST_CHROME" "$@" --remote-debugging-port=0 --window-size=800,600 \
    --force-device-scale-factor=1 --enable-unsafe-webgpu --enable-unsafe-swiftshader \
    --use-angle=swiftshader --use-webgpu-adapter=swiftshader --no-sandbox
"#,
    );
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    command
        .env("CHROME_EXECUTABLE", wrapper)
        .env("PREVIEW_TEST_CHROME", browser)
        .env("PREVIEW_PROFILE_FILE", profile);
}

#[cfg(not(unix))]
fn configure_test_browser(_: &mut Command, _: &Path, _: &Path) {
    unreachable!("the browser integration fixture requires a Unix wrapper");
}

#[cfg(target_os = "linux")]
#[test]
fn command_without_a_browser_exits_before_generating_a_scaffold() {
    let root = tempfile::tempdir().unwrap();
    put(
        root.path(),
        "Cargo.toml",
        "[package]\nname='no-browser'\nversion='0.1.0'\nedition='2024'\n",
    );
    put(root.path(), "src/lib.rs", "pub fn demo() {}");
    let cargo = std::env::var_os("CARGO").expect("Cargo supplies its path to the test");
    let output = Command::new(incular_preview())
        .current_dir(root.path())
        .arg("start")
        .env("CARGO", cargo)
        .env("PATH", "")
        .env_remove("CHROME_EXECUTABLE")
        .env_remove("EDGE_EXECUTABLE")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("no Chrome or Edge browser found"),
        "{stderr}"
    );
    assert!(!root.path().join(".widget_preview").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn command_without_the_web_binding_tool_does_not_generate_or_build_a_scaffold() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    put(
        root.path(),
        "Cargo.toml",
        "[package]\nname='no-binding-generator'\nversion='0.1.0'\nedition='2024'\n",
    );
    put(root.path(), "src/lib.rs", "pub fn demo() {}");
    let cargo = std::env::var_os("CARGO").expect("Cargo supplies its path to the test");
    let wrapper = root.path().join("cargo-probe");
    fs::write(
        &wrapper,
        r#"#!/bin/sh
if [ "$1" = locate-project ]; then
    exec "$PREVIEW_REAL_CARGO" "$@"
fi
printf '%s\n' "$*" > "$PREVIEW_UNEXPECTED_CARGO_CALL"
exit 23
"#,
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let recorded = root.path().join("unexpected-cargo");
    let missing = root.path().join("missing-wasm-bindgen");
    let output = Command::new(incular_preview())
        .current_dir(root.path())
        .args(["start", "--web-server", "--machine", "--wasm-bindgen"])
        .arg(&missing)
        .env("CARGO", &wrapper)
        .env("PREVIEW_REAL_CARGO", cargo)
        .env("PREVIEW_UNEXPECTED_CARGO_CALL", &recorded)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        !recorded.exists(),
        "no metadata or build may run before web preflight: {:?}",
        fs::read_to_string(&recorded)
    );
    assert!(!root.path().join(".widget_preview").exists());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("could not run wasm-bindgen"), "{stderr}");
    assert!(stderr.contains("wasm-bindgen-cli"), "{stderr}");
    assert!(stderr.contains("missing-wasm-bindgen"), "{stderr}");
    assert!(
        !String::from_utf8(output.stdout)
            .unwrap()
            .contains("widget_preview.started")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn incompatible_binding_version_stops_before_cargo_compilation() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-devtools"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let project = temp.path().join("selected");
    make_project(
        &project,
        &repository.join("crates/incular"),
        "selected-preview",
        "Selected",
        113,
    );
    let source_lock = fs::read(repository.join("Cargo.lock")).unwrap();
    fs::write(project.join("Cargo.lock"), &source_lock).unwrap();
    let manifest = temp.path().join("preview-host.toml");
    fs::write(
        &manifest,
        web_manifest(&repository, &repository.join("crates/incular")),
    )
    .unwrap();
    let cargo = std::env::var_os("CARGO").expect("Cargo supplies its path to the test");
    let wrapper = temp.path().join("cargo-probe");
    let recorded = temp.path().join("forbidden-compilation");
    fs::write(
        &wrapper,
        r#"#!/bin/sh
if [ "$1" = build ]; then
    printf '%s\n' "$*" > "$PREVIEW_UNEXPECTED_BUILD"
    exit 23
fi
exec "$PREVIEW_REAL_CARGO" "$@"
"#,
    )
    .unwrap();
    let bindgen = temp.path().join("wasm-bindgen");
    fs::write(
        &bindgen,
        "#!/bin/sh\n[ \"$#\" -eq 1 ] && [ \"$1\" = --version ] || exit 24\nprintf 'wasm-bindgen 0.0.0\\n'\n",
    )
    .unwrap();
    for path in [&wrapper, &bindgen] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    for locked in [false, true] {
        let mut command = Command::new(incular_preview());
        command
            .current_dir(&project)
            .args(["start", "--web-server", "--machine", "--wasm-bindgen"])
            .arg(&bindgen)
            .arg("--host-manifest")
            .arg(&manifest)
            .arg("--target-dir")
            .arg(temp.path().join("target"))
            .env("CARGO", &wrapper)
            .env("PREVIEW_REAL_CARGO", &cargo)
            .env("PREVIEW_UNEXPECTED_BUILD", &recorded);
        if locked {
            command.arg("--locked");
        }
        let output = command.output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success());
        assert!(
            !recorded.exists(),
            "locked={locked}: expected a version error before compilation, got {stderr}"
        );
        assert!(
            stderr.contains("preview requires wasm-bindgen "),
            "{stderr}"
        );
        assert!(
            stderr.contains("the tool reports wasm-bindgen 0.0.0"),
            "{stderr}"
        );
        assert!(
            !String::from_utf8(output.stdout)
                .unwrap()
                .contains("widget_preview.started")
        );
        assert_eq!(fs::read(project.join("Cargo.lock")).unwrap(), source_lock);
        assert!(project.join(".widget_preview/Cargo.lock").is_file());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn command_allows_online_only_when_requested_and_keeps_source_lock_untouched() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-devtools"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let framework = repository.join("crates/incular");
    let project = temp.path().join("selected-preview");
    make_project(&project, &framework, "selected-preview", "Selected", 113);
    let source_lock = fs::read_to_string(repository.join("Cargo.lock")).unwrap();
    let bindgen_version = source_lock
        .split_once("name = \"wasm-bindgen\"\nversion = \"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    fs::write(project.join("Cargo.lock"), &source_lock).unwrap();
    let manifest = temp.path().join("host.toml");
    fs::write(&manifest, web_manifest(&repository, &framework)).unwrap();
    let cargo = std::env::var_os("CARGO").expect("Cargo supplies its path to the test");
    let shim = temp.path().join("record-cargo");
    let log = temp.path().join("calls");
    fs::write(
        &shim,
        r#"#!/bin/sh
case "$1" in
  locate-project|metadata|update|build) printf '%s\t%s\n' "$PWD" "$*" >> "$PREVIEW_RECORD" ;;
esac
if [ "$1" = build ]; then
    printf 'stop after recording the locked compiler invocation\n' >&2
    exit 23
fi
exec "$PREVIEW_REAL_CARGO" "$@"
"#,
    )
    .unwrap();
    let bindgen = temp.path().join("wasm-bindgen");
    fs::write(
        &bindgen,
        format!("#!/bin/sh\nprintf 'wasm-bindgen {bindgen_version}\\n'\n"),
    )
    .unwrap();
    for file in [&shim, &bindgen] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let command = || {
        let mut command = Command::new(incular_preview());
        command
            .current_dir(&project)
            .args(["start", "--web-server", "--machine", "--no-watch"])
            .arg("--wasm-bindgen")
            .arg(&bindgen)
            .arg("--host-manifest")
            .arg(&manifest)
            .arg("--target-dir")
            .arg(temp.path().join("target"))
            .env("CARGO", &shim)
            // The opt-in permits, but does not override, Cargo's own policy.
            .env("CARGO_NET_OFFLINE", "true")
            .env("PREVIEW_REAL_CARGO", &cargo)
            .env("PREVIEW_RECORD", &log);
        command
    };

    let invalid = command().args(["--offline", "--online"]).output().unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("cannot be combined"));
    assert!(!project.join(".widget_preview").exists());
    assert!(!log.exists());

    for (flags, offline, locked) in [
        (&[][..], true, false),
        (&["--online"][..], false, false),
        (&["--offline"][..], true, false),
        (&["--online", "--locked"][..], false, true),
    ] {
        fs::write(&log, "").unwrap();
        let output = command().args(flags).output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(
            errors.contains("stop after recording the locked compiler invocation"),
            "{errors}"
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("widget_preview.started"));
        assert_eq!(
            fs::read_to_string(project.join("Cargo.lock")).unwrap(),
            source_lock
        );

        let contents = fs::read_to_string(&log).unwrap();
        let calls: Vec<_> = contents
            .lines()
            .map(|line| line.split_once('\t').unwrap())
            .collect();
        let (source_calls, calls): (Vec<_>, Vec<_>) = calls.into_iter().partition(|(_, args)| {
            args.starts_with("locate-project ") || args.starts_with("metadata ")
        });
        assert_eq!(source_calls.len(), 2, "{contents}");
        for (cwd, args) in &source_calls {
            assert_eq!(Path::new(cwd), project);
            assert!(
                args.split_whitespace().any(|arg| arg == "--frozen"),
                "{args}"
            );
            if args.starts_with("metadata ") {
                assert!(
                    args.split_whitespace().any(|arg| arg == "--no-deps"),
                    "{args}"
                );
            }
        }
        assert_eq!(calls.len(), if locked { 1 } else { 2 }, "{contents}");
        let scaffold = project.join(".widget_preview").canonicalize().unwrap();
        assert!(scaffold.join("Cargo.lock").is_file());
        assert!(
            calls.iter().all(|(cwd, args)| {
                Path::new(cwd) == scaffold
                    && args.split_whitespace().any(|arg| arg == "--offline") == offline
            }),
            "{contents}"
        );
        if !locked {
            assert!(calls[0].1.starts_with("update ") && calls[0].1.ends_with("--workspace"));
        }
        let (_, build) = calls.last().unwrap();
        assert!(build.starts_with("build "));
        assert!(build.contains("--locked --jobs 1 --lib --target wasm32-unknown-unknown"));
    }
}
