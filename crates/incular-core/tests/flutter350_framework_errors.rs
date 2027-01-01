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

#[test]
fn an_application_frame_after_one_framework_frame_does_not_add_a_framework_hint() {
    let stack = include_str!("fixtures/flutter350_application_fault_trace.txt");
    let details = FlutterErrorDetails::assertion("Test assertion").stack(stack);
    let diagnostics = details.to_diagnostics_node();
    let items = diagnostics.properties();
    assert_eq!(items.len(), 4);
    assert_eq!(items[2].node_type(), "ErrorSpacer");
    assert_eq!(items[3].node_type(), "DiagnosticsStackTrace");
    assert_eq!(items[3].to_json(Default::default(), &())["value"], stack);
    let formatted = details.to_string();
    assert!(
        formatted.contains(
            "\nThe following assertion was thrown:\nAssertion failed: \"Test assertion\"\n"
        )
    );
    assert!(formatted.contains("When the exception was thrown, this was the stack:\n"));
    assert!(formatted.contains("_MyHomePageState.build"));
    assert!(!formatted.contains("please report this assertion"));
}

#[test]
fn two_initial_framework_frames_add_a_report_hint_before_the_retained_stack() {
    let stack = include_str!("fixtures/flutter350_framework_fault_trace.txt");
    let details = FlutterErrorDetails::assertion("Test assertion").stack(stack);
    let diagnostics = details.to_diagnostics_node();
    let items = diagnostics.properties();
    assert_eq!(items.len(), 6);
    assert_eq!(items[0].to_string(), "The following assertion was thrown:");
    assert_eq!(
        items[1].to_string(),
        r#"Assertion failed: "Test assertion""#
    );
    assert_eq!(
        items[3].to_string(),
        concat!(
            "Either the assertion indicates an error in the framework itself, or we should ",
            "provide substantially more information in this error message to help you determine ",
            "and fix the underlying cause.\n",
            "In either case, please report this assertion by filing a bug on GitHub:\n",
            "  https://github.com/FabortLabs/incular/issues/new",
        ),
    );
    assert_eq!(items[2].node_type(), "ErrorSpacer");
    assert_eq!(items[3].node_type(), "ErrorHint");
    assert_eq!(items[4].node_type(), "ErrorSpacer");
    assert_eq!(items[5].node_type(), "DiagnosticsStackTrace");
    assert_eq!(items[5].to_json(Default::default(), &())["value"], stack);
    let formatted = details.to_string();
    let hint = formatted
        .find("please report this assertion")
        .expect("report hint");
    let trace = formatted
        .find("When the exception was thrown")
        .expect("stack heading");
    assert!(hint < trace);
    assert!(formatted.contains("https://github.com/FabortLabs/incular/issues/new"));
}

#[test]
fn malformed_diagnostics_keep_the_parts_and_explain_each_validation_failure() {
    use incular_core::{ErrorDiagnostic, MalformedFlutterErrorKind as Kind};

    let summary = |text| ErrorDiagnostic::new(text, DiagnosticLevel::Summary);
    let description = |text| ErrorDescription::new(text).into();
    let empty = FlutterError::try_from_parts([]).unwrap_err();
    assert_eq!(empty.kind(), Kind::Empty);
    assert_eq!(
        empty.details().to_string(),
        format!("{DEFAULT}The following assertion was thrown:\nEmpty FlutterError\n{RULE}"),
    );

    let missing =
        FlutterError::try_from_parts([description("Error description without a summary")])
            .unwrap_err();
    assert_eq!(missing.kind(), Kind::MissingLeadingSummary);
    assert!(missing.details().to_string().contains(
        "\nFlutterError is missing a summary.\nAll FlutterError objects should start with a short (one line)\n",
    ));
    assert!(
        missing
            .details()
            .to_string()
            .contains("\nMalformed FlutterError:\n  Error description without a summary\n")
    );
    assert_eq!(missing.diagnostics().len(), 1);

    let duplicate = FlutterError::try_from_parts([
        summary("Error Summary A"),
        description("Some descriptionA"),
        summary("Error Summary B"),
        description("Some descriptionB"),
    ])
    .unwrap_err();
    assert_eq!(duplicate.kind(), Kind::MultipleSummaries);
    let rendered = duplicate.details().to_string();
    assert!(rendered.contains("\nFlutterError contained multiple error summaries.\n"));
    assert!(rendered.contains("\nMalformed FlutterError:\n  Error Summary A\n  Some descriptionA\n  Error Summary B\n  Some descriptionB\n"));
    assert!(rendered.contains("\nThe malformed error has 2 summaries.\nSummary 1: Error Summary A\nSummary 2: Error Summary B\n"));

    let misplaced =
        FlutterError::try_from_parts([description("Some description"), summary("Error summary")])
            .unwrap_err();
    assert_eq!(misplaced.kind(), Kind::MissingLeadingSummary);
    assert!(
        misplaced
            .details()
            .to_string()
            .contains("\nMalformed FlutterError:\n  Some description\n  Error summary\n")
    );
    assert!(
        misplaced
            .details()
            .to_string()
            .contains("https://github.com/FabortLabs/incular/issues/new")
    );

    let good =
        FlutterError::try_from_parts([summary("Error summary"), description("Details")]).unwrap();
    assert_eq!(good.diagnostics()[0].level(), DiagnosticLevel::Summary);
    assert_eq!(good.diagnostics()[1].as_str(), "Details");
}

fn required_argument(label: &str, value: Option<i32>) -> std::io::Result<i32> {
    value.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Invalid argument(s) ({label}): Must not be null"),
        )
    })
}

#[test]
fn string_reports_and_a_real_typed_input_error_produce_one_structured_summary() {
    let error = required_argument("myArgument", None).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    for (details, expected) in [
        (
            FlutterErrorDetails::new("User thrown string"),
            "User thrown string",
        ),
        (
            FlutterErrorDetails::from_error(&error),
            "Invalid argument(s) (myArgument): Must not be null",
        ),
    ] {
        let node = details.to_diagnostics_node();
        let summaries = node
            .properties()
            .iter()
            .filter(|property| property.node_type() == "ErrorSummary")
            .collect::<Vec<_>>();
        assert_eq!(summaries.len(), 1);
        assert_eq!(
            summaries[0].to_json(Default::default(), &())["value"],
            serde_json::json!([expected])
        );
        assert_eq!(details.summary().level(), DiagnosticLevel::Summary);
        assert_eq!(details.summary().as_str(), expected);
    }
}

#[test]
fn nested_reporting_scopes_restore_the_handler_even_after_unwind() {
    use std::{
        cell::RefCell,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    let seen = Rc::new(RefCell::new(Vec::new()));
    let outer = seen.clone();
    let inner = seen.clone();
    let report = |message| FlutterError::report_error(&FlutterErrorDetails::new(message));
    FlutterError::with_error_handler(
        move |details| {
            outer
                .borrow_mut()
                .push(format!("outer {}", details.summary().as_str()))
        },
        || {
            report("before");
            assert!(
                catch_unwind(AssertUnwindSafe(|| FlutterError::with_error_handler(
                    move |details| {
                        inner
                            .borrow_mut()
                            .push(format!("inner {}", details.summary().as_str()));
                    },
                    || {
                        report("nested");
                        panic!("leave the nested scope");
                    },
                )))
                .is_err()
            );
            report("after");
        },
    );
    assert_eq!(
        *seen.borrow(),
        ["outer before", "inner nested", "outer after"]
    );
}

#[test]
fn a_set_handler_outlives_the_call_that_installs_it() {
    use std::cell::RefCell;

    use incular_core::FlutterErrorHandler;

    let seen = Rc::new(RefCell::new(Vec::new()));
    let handler = |name: &'static str| -> FlutterErrorHandler {
        let seen = seen.clone();
        Rc::new(move |details| {
            seen.borrow_mut()
                .push(format!("{name} {}", details.summary().as_str()));
        })
    };
    let report = |message| FlutterError::report_error(&FlutterErrorDetails::new(message));

    // `main` returns before the first frame on Android and the web.
    let main = || assert!(FlutterError::set_error_handler(Some(handler("app"))).is_none());
    main();
    report("frame");

    let inner = handler("inner");
    FlutterError::with_error_handler(
        move |details| inner(details),
        || {
            report("nested");
            let scoped = FlutterError::set_error_handler(Some(handler("replaced")));
            assert!(scoped.is_some());
            report("nested");
        },
    );
    report("after the scope");

    let app = FlutterError::set_error_handler(None).expect("the application's handler");
    FlutterError::with_error_presenter(
        {
            let present = handler("presenter");
            move |details| present(details)
        },
        || report("unhandled"),
    );
    app(&FlutterErrorDetails::new("called directly"));
    assert_eq!(
        *seen.borrow(),
        [
            "app frame",
            "inner nested",
            "replaced nested",
            "app after the scope",
            "presenter unhandled",
            "app called directly",
        ]
    );
}

#[test]
fn malformed_construction_formats_all_four_complete_assertion_reports() {
    use incular_core::ErrorDiagnostic;

    let summary = |text| ErrorDiagnostic::new(text, DiagnosticLevel::Summary);
    let description = |text| -> ErrorDiagnostic { ErrorDescription::new(text).into() };
    let format = |parts: Vec<ErrorDiagnostic>| {
        FlutterError::try_from_parts(parts)
            .unwrap_err()
            .details()
            .to_string()
    };
    let report = |body: &str| format!("{DEFAULT}The following assertion was thrown:\n{body}{RULE}");
    const MISSING: &str = concat!(
        "FlutterError is missing a summary.\n",
        "All FlutterError objects should start with a short (one line)\n",
        "summary description of the problem that was detected.\n",
        "Malformed FlutterError:\n",
    );
    const MULTIPLE: &str = concat!(
        "FlutterError contained multiple error summaries.\n",
        "All FlutterError objects should have only a single short (one\n",
        "line) summary description of the problem that was detected.\n",
        "Malformed FlutterError:\n",
    );
    const REPORT: &str = concat!(
        "\nThis error should still help you solve your problem, however\n",
        "please also report this malformed error in the framework by\n",
        "filing a bug on GitHub:\n",
        "  https://github.com/FabortLabs/incular/issues/new\n",
    );

    assert_eq!(format(vec![]), report("Empty FlutterError\n"));
    assert_eq!(
        format(vec![description("Error description without a summary")]),
        report(&format!(
            "{MISSING}  Error description without a summary\n{REPORT}"
        )),
    );
    assert_eq!(
        format(vec![
            description("Some description"),
            summary("Error summary")
        ]),
        report(&format!(
            "{MISSING}  Some description\n  Error summary\n{REPORT}"
        )),
    );
    assert_eq!(
        format(vec![
            summary("Error Summary A"),
            description("Some descriptionA"),
            summary("Error Summary B"),
            description("Some descriptionB"),
        ]),
        report(&format!(
            "{MULTIPLE}  Error Summary A\n  Some descriptionA\n  Error Summary B\n  Some descriptionB\n\n\
             The malformed error has 2 summaries.\nSummary 1: Error Summary A\nSummary 2: Error Summary B\n{REPORT}"
        )),
    );
}

#[test]
fn custom_framework_handlers_can_consume_or_explicitly_forward_to_a_scoped_presenter() {
    use std::cell::RefCell;

    use incular_core::FlutterStructuredErrorReporter;

    let structured = Rc::new(RefCell::new(Vec::new()));
    let fallback = Rc::new(Cell::new(0));
    let intercepted = Rc::new(Cell::new(0));
    let report = FlutterErrorDetails::new("layout failed")
        .library("rendering library")
        .context(ErrorDescription::new("during layout"));
    FlutterError::with_error_presenter(
        {
            let fallback = fallback.clone();
            move |_| fallback.set(fallback.get() + 1)
        },
        || {
            FlutterError::with_error_presenter(
                {
                    let structured = structured.clone();
                    let reporter = FlutterStructuredErrorReporter::new();
                    move |details| {
                        let event = reporter.event(details);
                        structured.borrow_mut().push(event);
                    }
                },
                || {
                    FlutterError::with_error_handler(
                        {
                            let intercepted = intercepted.clone();
                            move |_| intercepted.set(intercepted.get() + 1)
                        },
                        || FlutterError::report_error(&report),
                    );
                    assert_eq!(intercepted.get(), 1);
                    assert!(structured.borrow().is_empty());
                    FlutterError::with_error_handler(
                        {
                            let intercepted = intercepted.clone();
                            move |details| {
                                intercepted.set(intercepted.get() + 1);
                                FlutterError::present_error(details);
                            }
                        },
                        || FlutterError::report_error(&report),
                    );
                    assert_eq!(intercepted.get(), 2);
                    assert_eq!(structured.borrow().len(), 1);
                    assert_eq!(structured.borrow()[0]["errorsSinceReload"], 0);
                    assert_eq!(fallback.get(), 0);
                },
            );
            FlutterError::report_error(&report);
            assert_eq!(structured.borrow().len(), 1);
            assert_eq!(fallback.get(), 1);
        },
    );
}

#[test]
fn structured_errors_keep_full_diagnostics_and_restart_the_text_sequence_after_reload() {
    use incular_core::FlutterStructuredErrorReporter;

    let reporter = FlutterStructuredErrorReporter::new();
    let report = |message: &str, context: &str| {
        FlutterErrorDetails::new(message)
            .library("rendering library")
            .context(ErrorDescription::new(context))
    };
    let first = reporter.event(&report("first problem", "during layout"));
    assert_eq!(
        first["description"],
        "Exception caught by rendering library"
    );
    assert_eq!(first["children"], serde_json::json!([]));
    assert!(!first["properties"].as_array().unwrap().is_empty());
    assert_eq!(first["errorsSinceReload"], 0);
    let rendered = first["renderedErrorText"].as_str().unwrap();
    assert!(rendered.starts_with("══╡ EXCEPTION CAUGHT BY RENDERING LIBRARY ╞"));
    assert!(rendered.contains("during layout"));
    assert!(rendered.contains("first problem"));

    let second = reporter.event(&report("second problem", "also during layout"));
    assert_eq!(second["errorsSinceReload"], 1);
    assert_eq!(
        second["renderedErrorText"],
        "Another exception was thrown: second problem"
    );
    assert!(!second["properties"].as_array().unwrap().is_empty());

    reporter.reset_error_count();
    let reloaded = reporter.event(&report("after reload", "during layout"));
    assert_eq!(reloaded["errorsSinceReload"], 0);
    assert!(
        reloaded["renderedErrorText"]
            .as_str()
            .unwrap()
            .starts_with("══╡")
    );
}
