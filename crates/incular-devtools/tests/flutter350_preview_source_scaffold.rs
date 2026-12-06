//! Real Cargo metadata and files are the inputs to native preview generation.
#![cfg(feature = "preview-discovery")]

use std::{fs, path::Path};

use incular_devtools::{
    preview_manifest::PreviewRegeneration, preview_project::PreviewProject,
    preview_source_scaffold::PreviewSourceScaffoldError,
};

const HOST: &str = "[package]\nname='preview-host'\nversion='0.1.0'\n[workspace]\n";

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project(root: &Path, name: &str, symbol: &str) {
    put(
        root,
        "Cargo.toml",
        &format!("[package]\nname={name:?}\nversion='0.1.0'\n"),
    );
    put(
        root,
        "src/lib.rs",
        &format!("incular::widget_preview! {{ pub fn {symbol}() {{ todo!() }} }}"),
    );
}

#[test]
fn an_explicit_project_injects_its_factories_instead_of_the_invocation_project() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    project(&root, "cwd", "cwd_preview");
    let selected = root.join("project with spaces");
    project(&selected, "selected", "selected_preview");

    let default = PreviewProject::locate(&root, &[]).unwrap();
    let implicit = default.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(implicit.preview_count, 1);
    let cwd_content = fs::read_to_string(&implicit.registry_path).unwrap();
    assert!(cwd_content.contains("_i1::cwd_preview"));

    let explicit = PreviewProject::locate(&root, &["project with spaces".into()]).unwrap();
    let outcome = explicit.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(outcome.preview_count, 1);
    assert!(outcome.registry_changed);
    assert_eq!(
        outcome.registry_path,
        selected.join(".widget_preview/src/generated_previews.rs")
    );
    let source = fs::read_to_string(outcome.registry_path).unwrap();
    assert!(source.contains("use ::selected as _i1;"));
    assert!(source.contains("_i1::selected_preview"));
    assert!(source.contains("project%20with%20spaces"));
    assert!(!source.contains("cwd_preview"));
    assert_eq!(
        fs::read_to_string(implicit.registry_path).unwrap(),
        cwd_content
    );
    for folder in [root, selected] {
        assert!(!folder.join("Cargo.lock").exists());
        assert!(!folder.join("target").exists());
    }
}

#[test]
fn workspace_preparation_finds_custom_library_targets_and_preserves_last_good_output() {
    use incular_devtools::preview_manifest::PreviewScaffoldInvalidation;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    put(
        &root,
        "Cargo.toml",
        "[workspace]\nmembers=['gallery','binary']\nresolver='2'\n",
    );
    put(
        &root,
        "gallery/Cargo.toml",
        "[package]\nname='gallery-example'\nversion='0.1.0'\n[lib]\nname='gallery_lib'\npath='preview/entry.rs'\n",
    );
    put(&root, "gallery/preview/entry.rs", "pub mod widgets;");
    put(
        &root,
        "gallery/preview/widgets.rs",
        "incular::widget_preview! { pub fn example() { todo!() } }",
    );
    put(
        &root,
        "binary/Cargo.toml",
        "[package]\nname='binary'\nversion='0.1.0'\n",
    );
    put(
        &root,
        "binary/src/main.rs",
        "incular::widget_preview! { pub fn not_importable() { todo!() } }\nfn main() {}",
    );

    let project = PreviewProject::locate(&root.join("gallery"), &[]).unwrap();
    let first = project.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(first.preview_count, 1);
    let bytes = fs::read_to_string(&first.registry_path).unwrap();
    assert!(bytes.contains("use ::gallery_lib::widgets as _i1;"));
    assert!(bytes.contains("\"gallery-example\""));
    assert!(!bytes.contains("not_importable"));
    assert!(
        fs::read_to_string(root.join(".widget_preview/Cargo.toml"))
            .unwrap()
            .contains("gallery-example")
    );

    let next = project.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(next.cargo, PreviewRegeneration::None);
    assert!(!next.registry_changed);

    let host_dir = project.scaffold_path();
    // The existing host owns its entrypoint. Regenerating dependency
    // configuration must not replace either its code or the registry.
    let host_entry = "pub fn run_preview_host() {}";
    put(&host_dir, "src/lib.rs", host_entry);
    let host_manifest = host_dir.join("Cargo.toml");
    fs::remove_file(&host_manifest).unwrap();
    let recovered = project.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(
        recovered.cargo,
        PreviewRegeneration::Scaffold(PreviewScaffoldInvalidation::MissingHostManifest)
    );
    assert_eq!(recovered.preview_count, 1);
    assert!(!recovered.registry_changed);
    assert_eq!(fs::read_to_string(&recovered.registry_path).unwrap(), bytes);
    assert_eq!(
        fs::read_to_string(host_dir.join("src/lib.rs")).unwrap(),
        host_entry
    );
    let metadata =
        std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .args([
                "metadata",
                "--offline",
                "--no-deps",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(&host_manifest)
            .output()
            .unwrap();
    assert!(
        metadata.status.success(),
        "{:?}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
    let host_package = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["name"] == "preview-host")
        .unwrap();
    let gallery = host_package["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|dependency| dependency["name"] == "gallery-example")
        .unwrap();
    assert_eq!(
        Path::new(gallery["path"].as_str().unwrap()),
        root.join("gallery")
    );

    put(
        &root,
        "gallery/preview/widgets.rs",
        "incular::widget_preview! {",
    );
    assert!(matches!(
        project.prepare_source_scaffold("sdk", HOST),
        Err(PreviewSourceScaffoldError::Discovery(_))
    ));
    assert_eq!(fs::read_to_string(&first.registry_path).unwrap(), bytes);

    put(&root, "gallery/preview/widgets.rs", "pub fn ordinary() {}");
    let empty = project.prepare_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(empty.preview_count, 0);
    assert!(empty.registry_changed);
    assert!(
        !fs::read_to_string(empty.registry_path)
            .unwrap()
            .contains("_i1::example")
    );
}

#[cfg(unix)]
#[test]
fn generated_registry_does_not_write_through_a_symlinked_source_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    project(&root, "sample", "preview");
    put(&root, "other/generated_previews.rs", "do not touch");
    fs::create_dir(root.join(".widget_preview")).unwrap();
    std::os::unix::fs::symlink(root.join("other"), root.join(".widget_preview/src")).unwrap();
    let project = PreviewProject::locate(&root, &[]).unwrap();
    assert!(matches!(
        project.prepare_source_scaffold("sdk", HOST),
        Err(PreviewSourceScaffoldError::Registry(_))
    ));
    assert_eq!(
        fs::read_to_string(root.join("other/generated_previews.rs")).unwrap(),
        "do not touch"
    );
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn a_new_module_is_published_before_the_host_gets_the_reload_request() {
    use std::{num::NonZeroU8, time::Duration};

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{
            PreviewReload, PreviewReloadCoordinator, PreviewReloadError, PreviewReloadPolicy,
        },
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    put(
        &root,
        "Cargo.toml",
        "[package]\nname='live-preview'\nversion='0.1.0'\n[lib]\npath='custom/lib.rs'\n",
    );
    put(&root, "custom/lib.rs", "pub fn ordinary() {}");
    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    assert_eq!(startup.preview_count, 0);
    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator = PreviewReloadCoordinator::with_policy(
        router,
        host,
        PreviewReloadPolicy {
            lookup_attempts: NonZeroU8::MIN,
            ..PreviewReloadPolicy::default()
        },
    )
    .with_execution_requests(requests);

    let module = root.join("custom/new_preview.rs");
    put(
        &root,
        "custom/new_preview.rs",
        "incular::widget_preview! { \"Original\"; pub fn sample() { todo!() } }",
    );
    put(&root, "custom/lib.rs", "pub mod new_preview;");
    timeout(Duration::from_secs(5), async {
        loop {
            if watcher.next_update().await.unwrap().unwrap()
                == PreviewWatchUpdate::Change(PreviewChange::Source(module.clone()))
            {
                break;
            }
        }
    })
    .await
    .expect("watcher did not report the new Rust file");

    let registry = startup.registry_path;
    assert!(matches!(
        coordinator.handle(&module).await.unwrap(),
        PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 1
    ));
    let original = timeout(
        Duration::from_secs(2),
        execution.perform_next(|operation| {
            let generated = fs::read_to_string(&registry).unwrap();
            assert!(generated.contains("use ::live_preview::new_preview as _i1;"));
            assert!(generated.contains("name: Some(\"Original\"), build: _i1::sample"));
            std::future::ready((operation, generated))
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(original.0, PreviewExecutionKind::HotReload);

    put(
        &root,
        "custom/new_preview.rs",
        "incular::widget_preview! { invalid",
    );
    assert!(matches!(
        coordinator.handle(&module).await,
        Err(PreviewReloadError::Lookup { attempts: 1, .. })
    ));
    assert_eq!(fs::read_to_string(&registry).unwrap(), original.1);
    assert!(
        timeout(
            Duration::from_millis(75),
            execution.perform_next(std::future::ready)
        )
        .await
        .is_err(),
        "failed discovery must not trigger a reload"
    );

    put(
        &root,
        "custom/new_preview.rs",
        "incular::widget_preview! { \"Updated\"; pub fn sample() { todo!() } }",
    );
    coordinator.handle(&module).await.unwrap();
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(|operation| {
                let generated = fs::read_to_string(&registry).unwrap();
                assert!(generated.contains("name: Some(\"Updated\"), build: _i1::sample"));
                assert!(!generated.contains("Original"));
                std::future::ready(operation)
            })
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotReload)
    );

    put(
        &root,
        "Cargo.toml",
        "[package]\nname='changed-name'\nversion='0.1.0'\n[lib]\nname='live_preview'\npath='custom/lib.rs'\n",
    );
    let manifest = root.join("Cargo.toml");
    assert_eq!(
        coordinator.handle(&manifest).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest)
    );
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(|operation| {
                let generated = fs::read_to_string(&registry).unwrap();
                assert!(generated.contains("package: \"changed-name\""));
                std::future::ready(operation)
            })
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotRestart)
    );

    put(&root, "custom/lib.rs", "pub fn ordinary() {}");
    fs::remove_file(&module).unwrap();
    assert!(matches!(
        coordinator.handle(&module).await.unwrap(),
        PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 0
    ));
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(|operation| {
                assert!(
                    !fs::read_to_string(&registry)
                        .unwrap()
                        .contains("_i1::sample")
                );
                std::future::ready(operation)
            })
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotReload)
    );
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn moving_a_custom_library_retargets_the_live_watcher_and_reload_coordinator() {
    use std::time::Duration;

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    async fn next_matching(
        watcher: &mut PreviewWatcher,
        matches: impl Fn(&PreviewWatchUpdate) -> bool,
    ) -> PreviewWatchUpdate {
        loop {
            let update = watcher.next_update().await.unwrap().unwrap();
            if matches(&update) {
                return update;
            }
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let manifest = root.join("Cargo.toml");
    let old_source = root.join("custom_a/lib.rs");
    let new_source = root.join("custom_b/lib.rs");
    let unrelated = root.join("src/control.rs");
    let cargo = |folder| {
        format!("[package]\nname='moved-preview'\nversion='0.1.0'\n[lib]\npath='{folder}/lib.rs'\n")
    };
    let preview = |title| {
        format!("incular::widget_preview! {{ \"{title}\"; pub fn sample() {{ todo!() }} }}")
    };
    put(&root, "Cargo.toml", &cargo("custom_a"));
    put(&root, "custom_a/lib.rs", &preview("Old location"));
    put(&root, "custom_b/lib.rs", &preview("New location"));
    put(&root, "src/control.rs", "pub fn ordinary() {}");
    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    let registry = startup.registry_path;
    assert!(
        fs::read_to_string(&registry)
            .unwrap()
            .contains("Old location")
    );

    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator = PreviewReloadCoordinator::new(router, host).with_execution_requests(requests);

    put(&root, "replacement.toml", &cargo("custom_b"));
    fs::rename(root.join("replacement.toml"), &manifest).unwrap();
    timeout(
        Duration::from_secs(5),
        next_matching(&mut watcher, |update| {
            update == &PreviewWatchUpdate::Change(PreviewChange::Manifest(manifest.clone()))
        }),
    )
    .await
    .expect("existing watcher reports atomic manifest replacement");
    assert_eq!(
        coordinator.handle(&manifest).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone())
    );
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(|operation| {
                let contents = fs::read_to_string(&registry).unwrap();
                assert!(contents.contains("New location"));
                assert!(!contents.contains("Old location"));
                std::future::ready(operation)
            }),
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotRestart),
    );

    let applied = timeout(
        Duration::from_secs(1),
        next_matching(&mut watcher, |update| {
            update == &PreviewWatchUpdate::RescanRequired
        }),
    )
    .await
    .is_ok();
    put(&root, "custom_b/lib.rs", &preview("Updated new location"));
    let inspected = coordinator
        .inspect(&new_source)
        .await
        .unwrap()
        .preview_count();
    let observed = timeout(
        Duration::from_secs(2),
        next_matching(&mut watcher, |update| {
            update == &PreviewWatchUpdate::Change(PreviewChange::Source(new_source.clone()))
        }),
    )
    .await
    .is_ok();
    assert_eq!(
        (applied, inspected, observed),
        (true, 1, true),
        "watch plan revision, coordinator admission, and native filesystem notification",
    );

    assert!(matches!(
        coordinator.handle(&new_source).await.unwrap(),
        PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 1
    ));
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(|operation| {
                let contents = fs::read_to_string(&registry).unwrap();
                assert!(contents.contains("Updated new location"));
                assert!(!contents.contains("Old location"));
                std::future::ready(operation)
            }),
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotReload),
    );

    put(&root, "Cargo.toml", "[broken");
    assert!(matches!(
        coordinator.handle(&manifest).await,
        Err(PreviewReloadError::Manifest(_))
    ));
    assert_eq!(
        coordinator
            .inspect(&new_source)
            .await
            .unwrap()
            .preview_count(),
        1,
        "an invalid replacement must not discard the last good route"
    );
    put(&root, "custom_a/lib.rs", &preview("Retired location"));
    assert_eq!(
        coordinator.handle(&old_source).await.unwrap(),
        PreviewReload::Ignored
    );
    put(&root, "src/control.rs", "pub fn still_watched() {}");
    timeout(
        Duration::from_secs(5),
        next_matching(&mut watcher, |update| {
            assert_ne!(
                update,
                &PreviewWatchUpdate::Change(PreviewChange::Source(old_source.clone())),
                "retired custom directories no longer admit source events",
            );
            update == &PreviewWatchUpdate::Change(PreviewChange::Source(unrelated.clone()))
        }),
    )
    .await
    .expect("ordinary source directories remain watched");
    assert!(
        timeout(
            Duration::from_millis(75),
            execution.perform_next(std::future::ready)
        )
        .await
        .is_err(),
        "an invalid manifest and the retired path must not request reload or restart",
    );
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn adding_a_package_to_a_workspace_glob_refreshes_live_previews() {
    use std::time::Duration;

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    async fn next_change(
        watcher: &mut PreviewWatcher,
        accept: impl Fn(&PreviewChange) -> bool,
    ) -> PreviewChange {
        loop {
            let update = watcher.next_update().await.unwrap().expect("live watcher");
            if let PreviewWatchUpdate::Change(change) = update
                && accept(&change)
            {
                return change;
            }
        }
    }
    async fn check_next_request(
        exec: &mut PreviewExecution,
        registry: &Path,
        kind: PreviewExecutionKind,
        later: Option<&str>,
    ) {
        assert_eq!(
            timeout(
                Duration::from_secs(2),
                exec.perform_next(|op| {
                    let generated = fs::read_to_string(registry).unwrap();
                    assert!(generated.contains("Existing"));
                    assert!(!generated.contains("Ignored"));
                    assert_eq!(generated.contains("::later_preview"), later.is_some());
                    if let Some(title) = later {
                        assert!(generated.contains(title), "{generated}");
                    }
                    std::future::ready(op)
                }),
            )
            .await
            .unwrap(),
            Some(kind),
        );
    }

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().canonicalize().unwrap();
    let root = path.join("workspace");
    let manifest = root.join("Cargo.toml");
    let member = root.join("members/later");
    let original_manifest =
        "[workspace]\nmembers=['members/*']\nexclude=['members/ignored']\nresolver='2'\n";
    let cargo = |name| format!("[package]\nname='{name}'\nversion='0.1.0'\n");
    let source = |title| {
        format!("incular::widget_preview! {{ \"{title}\"; pub fn sample() {{ todo!() }} }}")
    };
    put(&root, "Cargo.toml", original_manifest);
    put(
        &root,
        "members/existing/Cargo.toml",
        &cargo("existing-preview"),
    );
    put(&root, "members/existing/src/lib.rs", &source("Existing"));
    let pending = path.join("incoming");
    put(&pending, "Cargo.toml", &cargo("later-preview"));
    put(&pending, "src/lib.rs", &source("Later"));
    let ignored = path.join("excluded");
    put(&ignored, "Cargo.toml", &cargo("excluded-preview"));
    put(&ignored, "src/lib.rs", &source("Ignored"));

    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    assert_eq!(startup.preview_count, 1);
    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator =
        PreviewReloadCoordinator::new(router.clone(), host).with_execution_requests(requests);
    let registry = startup.registry_path;

    fs::rename(ignored, root.join("members/ignored")).unwrap();
    assert!(router.route("members/ignored/Cargo.toml").is_none());
    let is_manifest = |change: &PreviewChange| matches!(change, PreviewChange::Manifest(_));
    assert!(
        timeout(
            Duration::from_millis(250),
            next_change(&mut watcher, is_manifest)
        )
        .await
        .is_err(),
        "excluded workspace directories must not request a restart"
    );

    // The directory can arrive complete, without a separate create
    // event for its manifest or an edit to the root Cargo.toml.
    fs::rename(pending, &member).unwrap();
    let root_change = PreviewChange::Manifest(manifest.clone());
    assert_eq!(
        timeout(
            Duration::from_secs(3),
            next_change(&mut watcher, is_manifest)
        )
        .await
        .expect("watcher must notice a new workspace member"),
        root_change,
    );
    assert_eq!(
        coordinator.handle(&manifest).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone()),
    );
    check_next_request(
        &mut execution,
        &registry,
        PreviewExecutionKind::HotRestart,
        Some("Later"),
    )
    .await;
    assert_eq!(
        timeout(Duration::from_secs(3), watcher.next_update())
            .await
            .unwrap()
            .unwrap(),
        Some(PreviewWatchUpdate::RescanRequired),
    );
    assert_eq!(
        router.route("members/later/Cargo.toml"),
        Some(PreviewChange::Manifest(member.join("Cargo.toml")))
    );

    // The broad workspace watch must not hide ordinary edits in the
    // newly registered source root.
    let library = member.join("src/lib.rs");
    fs::write(&library, source("Later updated")).unwrap();
    let library_change = PreviewChange::Source(library.clone());
    assert_eq!(
        timeout(
            Duration::from_secs(3),
            next_change(&mut watcher, |change| change == &library_change)
        )
        .await
        .expect("watcher must notice a new member's source edit"),
        library_change,
    );
    assert!(matches!(
        coordinator.handle(&library).await.unwrap(),
        PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 2
    ));
    check_next_request(
        &mut execution,
        &registry,
        PreviewExecutionKind::HotReload,
        Some("Later updated"),
    )
    .await;

    // A moved-out member no longer has a manifest to read. Its old
    // registration is sufficient to schedule the metadata refresh.
    fs::rename(&member, path.join("retired")).unwrap();
    assert_eq!(
        timeout(
            Duration::from_secs(3),
            next_change(&mut watcher, |change| change == &root_change)
        )
        .await
        .expect("watcher must notice a removed workspace member"),
        root_change,
    );
    assert_eq!(
        coordinator.handle(&manifest).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone()),
    );
    check_next_request(
        &mut execution,
        &registry,
        PreviewExecutionKind::HotRestart,
        None,
    )
    .await;
    assert!(router.route("members/later/src/lib.rs").is_none());
    assert_eq!(
        timeout(Duration::from_secs(3), watcher.next_update())
            .await
            .unwrap()
            .unwrap(),
        Some(PreviewWatchUpdate::RescanRequired),
    );

    // A package generator can write its manifest before creating a
    // target. Keep the last good snapshot through that intermediate state.
    let before_incomplete = fs::read_to_string(&registry).unwrap();
    put(&member, "Cargo.toml", &cargo("later-preview"));
    assert_eq!(
        timeout(
            Duration::from_secs(3),
            next_change(&mut watcher, |change| change == &root_change)
        )
        .await
        .expect("watcher must notice an ordinary manifest create"),
        root_change,
    );
    assert!(matches!(
        coordinator.handle(&manifest).await,
        Err(PreviewReloadError::Manifest(_))
    ));
    assert_eq!(fs::read_to_string(&registry).unwrap(), before_incomplete);
    // Ignore duplicate create notifications that have nothing new to
    // publish. The retry below must come from the target file appearing.
    assert!(
        timeout(Duration::from_millis(160), async {
            loop {
                watcher.next_update().await.unwrap().expect("live watcher");
            }
        })
        .await
        .is_err()
    );
    put(&member, "src/lib.rs", &source("Later recovered"));
    assert_eq!(router.route(&library), Some(root_change.clone()));
    assert_eq!(
        timeout(
            Duration::from_secs(3),
            next_change(&mut watcher, |change| change == &root_change)
        )
        .await
        .expect("the new target retries an incomplete workspace lookup"),
        root_change,
    );
    assert_eq!(
        coordinator.handle(&manifest).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone()),
    );
    check_next_request(
        &mut execution,
        &registry,
        PreviewExecutionKind::HotRestart,
        Some("Later recovered"),
    )
    .await;
    assert_eq!(fs::read_to_string(&manifest).unwrap(), original_manifest);
}

#[test]
fn web_startup_replaces_stale_custom_files_but_native_startup_does_not_copy_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root, "browser_example", "preview");
    put(root, "web/index.html", "<html>custom index</html>");
    put(root, "web/stale.js", "console.log(\"stale\");");
    let project = PreviewProject::locate(root, &[]).unwrap();
    let output = project.scaffold_path().join("web");

    project.prepare_source_scaffold("sdk", HOST).unwrap();
    assert!(!output.exists());

    let first = project.prepare_web_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(first.preview_count, 1);
    assert_eq!(
        fs::read(output.join("index.html")).unwrap(),
        b"<html>custom index</html>"
    );
    assert_eq!(
        fs::read(output.join("stale.js")).unwrap(),
        b"console.log(\"stale\");"
    );
    let registry = fs::read(&first.registry_path).unwrap();

    fs::remove_file(root.join("web/stale.js")).unwrap();
    put(root, "web/new.js", "console.log(\"new\");");
    let second = project.prepare_web_source_scaffold("sdk", HOST).unwrap();
    assert_eq!(second.preview_count, 1);
    assert!(!second.registry_changed);
    assert_eq!(fs::read(second.registry_path).unwrap(), registry);
    assert!(!output.join("stale.js").exists());
    assert_eq!(
        fs::read(output.join("new.js")).unwrap(),
        b"console.log(\"new\");"
    );
    assert_eq!(
        fs::read(output.join("index.html")).unwrap(),
        b"<html>custom index</html>"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_web_asset_refresh_leaves_the_previous_registry_and_web_files() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root, "browser_example", "initial");
    put(root, "web/index.html", "<html>initial</html>");
    let project = PreviewProject::locate(root, &[]).unwrap();
    let first = project.prepare_web_source_scaffold("sdk", HOST).unwrap();
    let registry = fs::read(&first.registry_path).unwrap();
    let output = project.scaffold_path().join("web");

    put(
        root,
        "src/lib.rs",
        "incular::widget_preview! { pub fn replacement() { todo!() } }",
    );
    symlink(root.join("Cargo.toml"), root.join("web/outside")).unwrap();
    assert!(matches!(
        project.prepare_web_source_scaffold("sdk", HOST),
        Err(PreviewSourceScaffoldError::WebAssets(_))
    ));
    assert_eq!(fs::read(first.registry_path).unwrap(), registry);
    assert_eq!(
        fs::read(output.join("index.html")).unwrap(),
        b"<html>initial</html>"
    );
    assert!(!output.join("outside").exists());
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn live_previews_follow_declared_files_outside_regular_source_directories() {
    use std::{num::NonZeroU8, time::Duration};

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{
            PreviewReload, PreviewReloadCoordinator, PreviewReloadError, PreviewReloadPolicy,
        },
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    async fn expect_source(watcher: &mut PreviewWatcher, path: &Path) {
        timeout(Duration::from_secs(5), async {
            while watcher.next_update().await.unwrap().unwrap()
                != PreviewWatchUpdate::Change(PreviewChange::Source(path.into()))
            {}
        })
        .await
        .expect("missing source invalidation");
    }

    async fn expect_rescan(watcher: &mut PreviewWatcher) {
        timeout(Duration::from_secs(5), async {
            while watcher.next_update().await.unwrap().unwrap()
                != PreviewWatchUpdate::RescanRequired
            {}
        })
        .await
        .expect("missing watch scope refresh");
    }

    async fn expect_reload(execution: &mut PreviewExecution) {
        assert_eq!(
            timeout(
                Duration::from_secs(2),
                execution.perform_next(std::future::ready)
            )
            .await
            .unwrap(),
            Some(PreviewExecutionKind::HotReload)
        );
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    put(
        &root,
        "Cargo.toml",
        "[package]\nname='sample'\nversion='0.1.0'\n",
    );
    put(
        &root,
        "src/lib.rs",
        r#"#[path = "../panels/selected.rs"] pub mod card;"#,
    );
    let factory =
        |title| format!("incular::widget_preview! {{ {title:?}; pub fn card() {{ todo!() }} }}");
    put(&root, "panels/selected.rs", &factory("Initial"));
    let selected = root.join("panels/selected.rs");
    let unrelated = root.join("panels/unrelated.rs");
    let moved = root.join("replacement/deep/second.inc");
    let entry = root.join("src/lib.rs");

    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, prepared) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    assert_eq!(prepared.preview_count, 1);
    let registry = prepared.registry_path;
    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    assert_eq!(router.route(&unrelated), None);
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator = PreviewReloadCoordinator::with_policy(
        router.clone(),
        host,
        PreviewReloadPolicy {
            lookup_attempts: NonZeroU8::MIN,
            ..PreviewReloadPolicy::default()
        },
    )
    .with_execution_requests(requests);

    // Real atomic editor save must find the file despite it being outside src.
    put(&root, "panels/selected.tmp", &factory("Updated"));
    fs::rename(root.join("panels/selected.tmp"), &selected).unwrap();
    expect_source(&mut watcher, &selected).await;
    assert!(
        matches!(coordinator.handle(&selected).await.unwrap(), PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 1)
    );
    let updated = fs::read_to_string(&registry).unwrap();
    assert!(updated.contains("Updated") && !updated.contains("Initial"));
    expect_reload(&mut execution).await;

    // An edit declares the replacement before it exists. Keep the previous
    // registry, then pick up the newly created file without touching lib again.
    put(
        &root,
        "src/lib.rs",
        r#"#[path = "../replacement/deep/second.inc"] pub mod card;"#,
    );
    expect_source(&mut watcher, &entry).await;
    assert!(matches!(
        coordinator.handle(&entry).await,
        Err(PreviewReloadError::Lookup { .. })
    ));
    assert_eq!(fs::read_to_string(&registry).unwrap(), updated);
    assert_eq!(
        router.route(&moved),
        Some(PreviewChange::Source(moved.clone()))
    );
    assert_eq!(
        router.route(&selected),
        Some(PreviewChange::Source(selected.clone()))
    );
    expect_rescan(&mut watcher).await;
    fs::create_dir(root.join("replacement")).unwrap();
    expect_rescan(&mut watcher).await;
    fs::create_dir(root.join("replacement/deep")).unwrap();
    expect_rescan(&mut watcher).await;
    put(&root, "replacement/deep/second.inc", &factory("Moved"));
    expect_source(&mut watcher, &moved).await;
    assert!(
        matches!(coordinator.handle(&moved).await.unwrap(), PreviewReload::Reloaded { previews, .. } if previews.preview_count() == 1)
    );
    let moved_registry = fs::read_to_string(&registry).unwrap();
    assert!(moved_registry.contains("Moved") && !moved_registry.contains("Updated"));
    expect_reload(&mut execution).await;
    assert_eq!(router.route(&selected), None);
    assert_eq!(router.route(&unrelated), None);

    fs::remove_file(&moved).unwrap();
    expect_source(&mut watcher, &moved).await;
    assert!(matches!(
        coordinator.handle(&moved).await,
        Err(PreviewReloadError::Lookup { .. })
    ));
    assert_eq!(fs::read_to_string(&registry).unwrap(), moved_registry);
    put(&root, "replacement/deep/second.inc", &factory("Restored"));
    expect_source(&mut watcher, &moved).await;
    coordinator.handle(&moved).await.unwrap();
    assert!(fs::read_to_string(&registry).unwrap().contains("Restored"));
    expect_reload(&mut execution).await;
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn a_repaired_source_retries_a_failed_custom_library_move_without_editing_cargo_again() {
    verify_moved_source_recovery(MovedSourceFailure::Syntax).await;
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn a_moved_library_recovers_when_its_missing_directory_appears_atomically() {
    verify_moved_source_recovery(MovedSourceFailure::MissingDirectory).await;
}

#[cfg(all(feature = "preview-watch", unix))]
#[tokio::test]
async fn making_the_moved_source_readable_retries_without_rewriting_its_bytes() {
    verify_moved_source_recovery(MovedSourceFailure::Unreadable).await;
}

#[cfg(feature = "preview-watch")]
enum MovedSourceFailure {
    Syntax,
    MissingDirectory,
    #[cfg(unix)]
    Unreadable,
}

#[cfg(feature = "preview-watch")]
async fn verify_moved_source_recovery(failure: MovedSourceFailure) {
    use std::time::Duration;

    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use tokio::time::timeout;

    async fn await_update(watcher: &mut PreviewWatcher, expected: &PreviewWatchUpdate) {
        timeout(Duration::from_secs(3), async {
            loop {
                if watcher.next_update().await.unwrap().as_ref() == Some(expected) {
                    return;
                }
            }
        })
        .await
        .expect("expected native filesystem update");
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let manifest = root.join("Cargo.toml");
    let old = root.join("before/lib.rs");
    let replacement = root.join("after/lib.rs");
    let cargo = |folder| {
        format!(
            "[package]\nname='repair-moved-preview'\nversion='0.1.0'\n[lib]\npath='{folder}/lib.rs'\n"
        )
    };
    put(&root, "Cargo.toml", &cargo("before"));
    put(
        &root,
        "before/lib.rs",
        "incular::widget_preview! { pub fn before() { todo!() } }",
    );
    const RECOVERED: &str = "incular::widget_preview! { pub fn recovered() { todo!() } }";
    match failure {
        MovedSourceFailure::Syntax => put(&root, "after/lib.rs", "pub fn syntactically_broken( {"),
        MovedSourceFailure::MissingDirectory => {}
        #[cfg(unix)]
        MovedSourceFailure::Unreadable => {
            use std::os::unix::fs::PermissionsExt;
            put(&root, "after/lib.rs", RECOVERED);
            fs::set_permissions(&replacement, fs::Permissions::from_mode(0o000)).unwrap();
            if fs::read(&replacement).is_ok() {
                eprintln!("the test runner bypasses Unix file permissions");
                return;
            }
        }
    }

    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    let registry = startup.registry_path;
    let original = fs::read_to_string(&registry).unwrap();
    assert!(original.contains("::before"));

    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator =
        PreviewReloadCoordinator::new(router.clone(), host).with_execution_requests(requests);
    let manifest_change = PreviewWatchUpdate::Change(PreviewChange::Manifest(manifest.clone()));

    put(&root, "Cargo.toml", &cargo("after"));
    await_update(&mut watcher, &manifest_change).await;
    assert!(matches!(
        coordinator.handle(&manifest).await,
        Err(PreviewReloadError::Manifest(_))
    ));
    assert_eq!(fs::read_to_string(&registry).unwrap(), original);
    assert_eq!(router.route(&old), Some(PreviewChange::Source(old.clone())));
    assert_eq!(
        router.route(&replacement),
        Some(PreviewChange::Manifest(manifest.clone())),
        "the failed replacement needs to retry metadata when its source is repaired",
    );
    assert_eq!(
        router.route(root.join("after/lib/mod.rs")),
        None,
        "an explicit Cargo library path has no conventional alternative",
    );
    assert!(
        timeout(
            Duration::from_millis(75),
            execution.perform_next(std::future::ready)
        )
        .await
        .is_err()
    );
    await_update(&mut watcher, &PreviewWatchUpdate::RescanRequired).await;
    while let Ok(update) = timeout(Duration::from_millis(50), watcher.next_update()).await {
        assert!(update.unwrap().is_some());
    }

    let invalidation = match failure {
        MovedSourceFailure::MissingDirectory => {
            let staged = tempfile::tempdir().unwrap();
            put(staged.path(), "lib.rs", RECOVERED);
            fs::rename(staged.path(), root.join("after")).unwrap();
            // A populated directory may arrive atomically with no separate
            // event for lib.rs. The CLI treats a rescan as a metadata refresh.
            await_update(&mut watcher, &PreviewWatchUpdate::RescanRequired).await;
            &manifest
        }
        MovedSourceFailure::Syntax => {
            put(&root, "after/lib.rs", RECOVERED);
            await_update(&mut watcher, &manifest_change).await;
            &replacement
        }
        #[cfg(unix)]
        MovedSourceFailure::Unreadable => {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&old, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(
                timeout(Duration::from_millis(75), watcher.next_update())
                    .await
                    .is_err()
            );
            fs::set_permissions(&replacement, fs::Permissions::from_mode(0o600)).unwrap();
            await_update(&mut watcher, &manifest_change).await;
            &replacement
        }
    };
    assert_eq!(
        coordinator.handle(invalidation).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone()),
    );
    assert_eq!(
        timeout(
            Duration::from_secs(2),
            execution.perform_next(std::future::ready)
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotRestart),
    );
    assert_ne!(fs::read_to_string(&registry).unwrap(), original);
    assert!(
        fs::read_to_string(&registry)
            .unwrap()
            .contains("::recovered")
    );
    assert_eq!(router.route(&old), None);
    assert_eq!(
        router.route(&replacement),
        Some(PreviewChange::Source(replacement.clone()))
    );
    assert_eq!(fs::read_to_string(manifest).unwrap(), cargo("after"));
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn removing_either_ambiguous_module_candidate_recovers_a_moved_library() {
    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use std::time::Duration;
    use tokio::time::timeout;

    for remove_nested in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        project(&root, "ambiguous-module-repair", "old_preview");
        let manifest = root.join("Cargo.toml");
        put(&root, "after/lib.rs", "pub mod cards;");
        put(
            &root,
            "after/cards.rs",
            "incular::widget_preview! { pub fn flat_preview() { todo!() } }",
        );
        put(
            &root,
            "after/cards/mod.rs",
            "incular::widget_preview! { pub fn nested_preview() { todo!() } }",
        );

        let project = PreviewProject::locate(&root, &[]).unwrap();
        let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
        let original = fs::read_to_string(&startup.registry_path).unwrap();
        let router = host.change_router().unwrap();
        let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
        let mut execution = PreviewExecution::new();
        let requests = execution.requests();
        assert!(requests.connected());
        let coordinator =
            PreviewReloadCoordinator::new(router.clone(), host).with_execution_requests(requests);
        put(
            &root,
            "Cargo.toml",
            "[package]\nname='ambiguous-module-repair'\nversion='0.1.0'\n[lib]\npath='after/lib.rs'\n",
        );
        // Drain the manifest edit before checking the recovery notification.
        let reload = PreviewWatchUpdate::Change(PreviewChange::Manifest(manifest.clone()));
        timeout(Duration::from_secs(3), async {
            while watcher.next_update().await.unwrap() != Some(reload.clone()) {}
        })
        .await
        .unwrap();

        assert!(matches!(
            coordinator.handle(&manifest).await,
            Err(PreviewReloadError::Manifest(_))
        ));
        assert_eq!(
            fs::read_to_string(&startup.registry_path).unwrap(),
            original
        );
        let flat = root.join("after/cards.rs");
        let nested = root.join("after/cards/mod.rs");
        for candidate in [&flat, &nested] {
            assert_eq!(
                router.route(candidate),
                Some(PreviewChange::Manifest(manifest.clone()))
            );
        }
        timeout(Duration::from_secs(3), async {
            while watcher.next_update().await.unwrap() != Some(PreviewWatchUpdate::RescanRequired) {
            }
        })
        .await
        .unwrap();
        while let Ok(update) = timeout(Duration::from_millis(50), watcher.next_update()).await {
            assert!(update.unwrap().is_some());
        }
        let removal = if remove_nested { &nested } else { &flat };
        fs::remove_file(removal).unwrap();
        timeout(Duration::from_secs(3), async {
            while watcher.next_update().await.unwrap() != Some(reload.clone()) {}
        })
        .await
        .expect("removing either conflicting source retries metadata");

        assert_eq!(
            coordinator.handle(removal).await.unwrap(),
            PreviewReload::ManifestRefreshed(manifest.clone())
        );
        assert_eq!(
            timeout(
                Duration::from_secs(1),
                execution.perform_next(std::future::ready)
            )
            .await
            .unwrap(),
            Some(PreviewExecutionKind::HotRestart)
        );
        let registry = fs::read_to_string(startup.registry_path).unwrap();
        assert!(registry.contains(if remove_nested {
            "::flat_preview"
        } else {
            "::nested_preview"
        }));
        assert!(!registry.contains("::old_preview"));
    }
}

#[cfg(feature = "preview-watch")]
#[tokio::test]
async fn a_moved_library_recovers_when_its_missing_module_uses_the_nested_form() {
    use incular_devtools::{
        preview_changes::PreviewChange,
        preview_execution::{PreviewExecution, PreviewExecutionKind},
        preview_reload::{PreviewReload, PreviewReloadCoordinator, PreviewReloadError},
        preview_source_scaffold::PreviewSourceReloadHost,
        preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    };
    use std::time::Duration;
    use tokio::time::timeout;

    async fn expect_update(watcher: &mut PreviewWatcher, expected: &PreviewWatchUpdate) {
        timeout(Duration::from_secs(3), async {
            loop {
                let update = watcher
                    .next_update()
                    .await
                    .unwrap()
                    .expect("watcher stays open");
                if &update == expected {
                    break;
                }
            }
        })
        .await
        .expect("native watcher delivers the matching invalidation");
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    project(&root, "nested-module-repair", "old_preview");
    let manifest = root.join("Cargo.toml");
    let replacement = root.join("after/pages/mod.rs");
    put(&root, "after/lib.rs", "pub mod pages;");
    fs::create_dir(root.join("after/pages")).unwrap();

    let project = PreviewProject::locate(&root, &[]).unwrap();
    let (host, startup) = PreviewSourceReloadHost::prepare(project, "sdk", HOST).unwrap();
    let original = fs::read_to_string(&startup.registry_path).unwrap();
    let router = host.change_router().unwrap();
    let mut watcher = PreviewWatcher::start(router.clone()).unwrap();
    let mut execution = PreviewExecution::new();
    let requests = execution.requests();
    assert!(requests.connected());
    let coordinator =
        PreviewReloadCoordinator::new(router.clone(), host).with_execution_requests(requests);

    put(
        &root,
        "Cargo.toml",
        "[package]\nname='nested-module-repair'\nversion='0.1.0'\n[lib]\npath='after/lib.rs'\n",
    );
    let refresh = PreviewWatchUpdate::Change(PreviewChange::Manifest(manifest.clone()));
    expect_update(&mut watcher, &refresh).await;
    assert!(matches!(
        coordinator.handle(&manifest).await,
        Err(PreviewReloadError::Manifest(_))
    ));
    assert_eq!(
        fs::read_to_string(&startup.registry_path).unwrap(),
        original
    );
    assert_eq!(
        router.route(root.join("after/pages.rs")),
        Some(PreviewChange::Manifest(manifest.clone())),
    );
    assert_eq!(
        router.route(&replacement),
        Some(PreviewChange::Manifest(manifest.clone())),
        "the rustc-style module search allows creating name/mod.rs instead of name.rs",
    );
    expect_update(&mut watcher, &PreviewWatchUpdate::RescanRequired).await;
    while let Ok(update) = timeout(Duration::from_millis(50), watcher.next_update()).await {
        assert!(update.unwrap().is_some());
    }

    put(
        &root,
        "after/pages/mod.rs",
        "incular::widget_preview! { pub fn recovered_nested() { todo!() } }",
    );
    expect_update(&mut watcher, &refresh).await;
    assert_eq!(
        coordinator.handle(&replacement).await.unwrap(),
        PreviewReload::ManifestRefreshed(manifest.clone()),
    );
    assert_eq!(
        timeout(
            Duration::from_secs(1),
            execution.perform_next(std::future::ready)
        )
        .await
        .unwrap(),
        Some(PreviewExecutionKind::HotRestart),
    );
    let registry = fs::read_to_string(startup.registry_path).unwrap();
    assert!(
        registry.contains("::pages as ") && registry.contains("::recovered_nested"),
        "{registry}",
    );
    assert!(!registry.contains("::old_preview"));
}
