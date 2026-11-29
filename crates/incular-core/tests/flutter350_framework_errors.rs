//! Structured formatting cases from pinned Flutter foundation/assertions_test.dart.
#![cfg(debug_assertions)]

use std::{cell::Cell, rc::Rc};

use incular_core::{DiagnosticLevel, ErrorDescription, FlutterError, FlutterErrorDetails};

const RULE: &str = "═════════════════════════════════════════════════════════════════\n";
const CUSTOM: &str = "══╡ EXCEPTION CAUGHT BY LIBRARY ╞════════════════════════════════\n";
const DEFAULT: &str = "══╡ EXCEPTION CAUGHT BY FLUTTER FRAMEWORK ╞══════════════════════\n";

fn supporting(deets: FlutterErrorDetails, context: &str) -> FlutterErrorDetails {
    deets
        .context(ErrorDescription::new(context))
        .information_collector(|| vec![ErrorDescription::new("INFO").into()])
}

#[test]
fn an_error_description_displays_its_plain_message() {
    assert_eq!(
        ErrorDescription::new("This is the message").to_string(),
        "This is the message"
    );
}

#[test]
fn error_details_use_the_full_boxed_message_and_optional_context() {
    assert_eq!(
        supporting(
            FlutterErrorDetails::new("MESSAGE").library("LIBRARY"),
            "CONTEXTING"
        )
        .to_string(),
        format!("{CUSTOM}The following message was thrown CONTEXTING:\nMESSAGE\n\nINFO\n{RULE}"),
    );
    assert_eq!(
        supporting(FlutterErrorDetails::new("MESSAGE"), "CONTEXTING").to_string(),
        format!("{DEFAULT}The following message was thrown CONTEXTING:\nMESSAGE\n\nINFO\n{RULE}"),
    );
    assert_eq!(
        supporting(
            FlutterErrorDetails::new("MESSAGE"),
            "CONTEXTING SomeContext(BlaBla)"
        )
        .to_string(),
        format!(
            "{DEFAULT}The following message was thrown CONTEXTING SomeContext(BlaBla):\nMESSAGE\n\nINFO\n{RULE}"
        ),
    );
    assert_eq!(
        FlutterErrorDetails::new("MESSAGE").to_string(),
        format!("{DEFAULT}The following message was thrown:\nMESSAGE\n{RULE}"),
    );
}

#[test]
fn short_error_details_use_the_library_without_collecting_information() {
    let calls = Rc::new(Cell::new(0));
    let report = FlutterErrorDetails::new("MESSAGE")
        .library("library")
        .context(ErrorDescription::new("CONTEXTING"))
        .information_collector({
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                vec![ErrorDescription::new("INFO").into()]
            }
        });
    assert_eq!(report.to_string_short(), "Exception caught by library");
    assert_eq!(calls.get(), 0);
    assert!(report.to_string().contains("\nINFO\n"));
    assert_eq!(calls.get(), 1);
}

#[test]
fn the_default_error_constructor_preserves_summary_detail_and_blank_lines() {
    const SUMMARY: &str = "My Error Summary.";
    const FIRST: &str = "My first description.";
    const SECOND: &str = "My second description.";
    for (message, expected_parts, expected_output) in [
        (
            format!("{SUMMARY}\n{FIRST}\n{SECOND}"),
            vec![SUMMARY, FIRST, SECOND],
            format!("FlutterError\n   {SUMMARY}\n   {FIRST}\n   {SECOND}\n"),
        ),
        (
            format!("{SUMMARY}\n{FIRST}\n{SECOND}\n\n"),
            vec![SUMMARY, FIRST, SECOND, "", ""],
            format!("FlutterError\n   {SUMMARY}\n   {FIRST}\n   {SECOND}\n\n\n"),
        ),
        (
            format!("{SUMMARY}\n{FIRST}\n\n{SECOND}"),
            vec![SUMMARY, FIRST, "", SECOND],
            format!("FlutterError\n   {SUMMARY}\n   {FIRST}\n\n   {SECOND}\n"),
        ),
        (
            SUMMARY.to_owned(),
            vec![SUMMARY],
            format!("FlutterError\n   {SUMMARY}\n"),
        ),
    ] {
        let error = FlutterError::new(&message);
        let parts: Vec<_> = error
            .diagnostics()
            .iter()
            .map(|part| part.as_str())
            .collect();
        assert_eq!(parts, expected_parts);
        assert_eq!(error.diagnostics()[0].level(), DiagnosticLevel::Summary);
        assert!(
            error.diagnostics()[1..]
                .iter()
                .all(|part| part.level() == DiagnosticLevel::Info)
        );
        assert_eq!(error.to_string_deep(), expected_output);
        assert_eq!(error.to_string(), message);
    }
}
