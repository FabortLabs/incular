//! Standalone Incular DevTools application and its testable model surfaces.

use std::sync::Arc;

pub mod activity;
pub mod diagnostics;
pub mod inspector;
pub mod logo;
pub mod memory;
pub mod performance;
pub mod property_edit;
mod report;
pub mod session;
mod transport;
pub use transport::ProtocolSession;
pub mod views;

/// Runs the standalone DevTools application against the selected target.
pub fn run() -> std::process::ExitCode {
    use std::process::ExitCode;
    match create_application(session::requested_target_pid(std::env::args_os())) {
        Ok(application) => match incular::run(application) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("DevTools runtime: {error:?}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("unable to start DevTools: {error:?}");
            ExitCode::FAILURE
        }
    }
}

/// Constructs the desktop inspector, including a connection workspace when no target is running.
pub fn create_application(
    target_pid: Option<u32>,
) -> Result<incular::runtime::Application, incular::runtime::WindowError> {
    create_application_with_options(
        target_pid,
        incular::prelude::WindowOptions {
            title: "Incular DevTools".into(),
            initial_logical_size: incular::prelude::Size::new(1440., 900.),
            minimum_logical_size: Some(incular::prelude::Size::new(960., 640.)),
            window_icon: logo::window_icon(64),
            ..Default::default()
        },
    )
}

/// Constructs the inspector with caller-supplied native window options.
pub fn create_application_with_options(
    target_pid: Option<u32>,
    options: incular::prelude::WindowOptions,
) -> Result<incular::runtime::Application, incular::runtime::WindowError> {
    let _ = inspector::session_start_ms();
    let report = session::scan_sessions();
    for warning in &report.warnings {
        eprintln!("DevTools discovery: {warning}");
    }
    let record = session::select_session(&report.sessions, target_pid);
    let model = inspector::InspectorModel {
        targets: report.sessions.clone(),
        ..Default::default()
    };
    let shared = Arc::new(inspector::ModelCell::new(model));
    let bridge = transport::start_client(record, target_pid, Arc::clone(&shared));
    views::create_application(shared, bridge, options)
}
