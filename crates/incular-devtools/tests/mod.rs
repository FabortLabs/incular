//! Integration tests of `incular-devtools`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "app_diagnostics.rs"]
mod app_diagnostics;
#[path = "app_log.rs"]
mod app_log;
#[path = "discovery.rs"]
mod discovery;
#[path = "flutter350_preview_changes.rs"]
mod flutter350_preview_changes;
#[path = "flutter350_preview_codegen.rs"]
mod flutter350_preview_codegen;
#[path = "flutter350_preview_compiled_host.rs"]
mod flutter350_preview_compiled_host;
#[path = "flutter350_preview_connection_info.rs"]
mod flutter350_preview_connection_info;
#[path = "flutter350_preview_dependencies.rs"]
mod flutter350_preview_dependencies;
#[path = "flutter350_preview_discovery.rs"]
mod flutter350_preview_discovery;
#[path = "flutter350_preview_execution.rs"]
mod flutter350_preview_execution;
#[path = "flutter350_preview_gitignore.rs"]
mod flutter350_preview_gitignore;
#[path = "flutter350_preview_host_control.rs"]
mod flutter350_preview_host_control;
#[path = "flutter350_preview_ide.rs"]
mod flutter350_preview_ide;
#[path = "flutter350_preview_manifest.rs"]
mod flutter350_preview_manifest;
#[path = "flutter350_preview_preferences.rs"]
mod flutter350_preview_preferences;
#[path = "flutter350_preview_preferences_rpc.rs"]
mod flutter350_preview_preferences_rpc;
#[path = "flutter350_preview_project.rs"]
mod flutter350_preview_project;
#[path = "flutter350_preview_reload.rs"]
mod flutter350_preview_reload;
#[path = "flutter350_preview_restart_control.rs"]
mod flutter350_preview_restart_control;
#[path = "flutter350_preview_source_scaffold.rs"]
mod flutter350_preview_source_scaffold;
#[path = "flutter350_preview_watcher.rs"]
mod flutter350_preview_watcher;
#[path = "flutter350_preview_web_assets.rs"]
mod flutter350_preview_web_assets;
#[path = "flutter350_preview_web_server.rs"]
mod flutter350_preview_web_server;
#[path = "preview_browser.rs"]
mod preview_browser;
#[path = "preview_manifest_retry.rs"]
mod preview_manifest_retry;
#[path = "preview_watch_publication.rs"]
mod preview_watch_publication;
#[path = "preview_watcher_backend.rs"]
mod preview_watcher_backend;
#[path = "preview_web_bundle.rs"]
mod preview_web_bundle;
#[path = "preview_workspace_topology.rs"]
mod preview_workspace_topology;
#[path = "process_memory.rs"]
mod process_memory;
#[path = "session.rs"]
mod session;
#[path = "transport_security.rs"]
mod transport_security;
