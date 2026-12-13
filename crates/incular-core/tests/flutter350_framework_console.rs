//! Errors through the actual once-full console policy.
#![cfg(debug_assertions)]

use std::{cell::Cell, rc::Rc};

use incular_core::{ErrorDescription, FlutterErrorConsole, FlutterErrorDetails};

fn expected_header() -> String {
    let prefix = "══╡ EXCEPTION CAUGHT BY FLUTTER FRAMEWORK ╞";
    format!("{prefix}{}", "═".repeat(100 - prefix.chars().count()))
}

#[test]
fn the_first_message_is_framed_and_the_next_is_a_summary() {
    let mut console = FlutterErrorConsole::new();
    let mut output = Vec::<String>::new();
    assert!(
        console.dump_error(&FlutterErrorDetails::new("hello"), false, |text| output
            .push(text.to_owned()))
    );
    assert_eq!(
        output,
        [format!(
            "{}\nThe following message was thrown:\nhello\n{}",
            expected_header(),
            "═".repeat(100)
        )]
    );
    output.clear();
    assert!(
        console.dump_error(&FlutterErrorDetails::new("hello again"), false, |text| {
            output.push(text.to_owned())
        })
    );
    assert_eq!(output, ["Another exception was thrown: hello again"]);
}

#[test]
fn an_empty_stack_has_a_heading_but_no_separator_or_frames() {
    let mut out = String::new();
    let error = FlutterErrorDetails::new("exception - empty stack").stack("");
    FlutterErrorConsole::new().dump_error(&error, false, |text| out.push_str(text));
    assert_eq!(
        out,
        format!(
            "{}\nThe following message was thrown:\nexception - empty stack\n\nWhen the exception was thrown, this was the stack\n{}",
            expected_header(),
            "═".repeat(100)
        )
    );
}

#[test]
fn the_full_console_does_not_truncate_retained_stack_frames() {
    let stack = include_str!("fixtures/flutter350_long_assertion_trace.txt");
    let mut out = String::new();
    let error = FlutterErrorDetails::assertion("Test assertion").stack(stack);
    FlutterErrorConsole::new().dump_error(&error, false, |text| out.push_str(text));
    let expected = format!(
        concat!(
            "{}\nThe following assertion was thrown:\nAssertion failed: \"Test assertion\"\n\n",
            "When the exception was thrown, this was the stack:\n",
            "#2      new Text (package:flutter/src/widgets/text.dart:287:10)\n",
            "#3      _MyHomePageState.build (package:hello_flutter/main.dart:72:16)\n",
            "#4      StatefulElement.build (package:flutter/src/widgets/framework.dart:4414:27)\n",
            "#5      ComponentElement.performRebuild (package:flutter/src/widgets/framework.dart:4303:15)\n",
            "#6      Element.rebuild (package:flutter/src/widgets/framework.dart:4027:5)\n",
            "#7      ComponentElement._firstBuild (package:flutter/src/widgets/framework.dart:4286:5)\n",
            "#8      StatefulElement._firstBuild (package:flutter/src/widgets/framework.dart:4461:11)\n",
            "#9      ComponentElement.mount (package:flutter/src/widgets/framework.dart:4281:5)"
        ),
        expected_header()
    );
    assert!(out.starts_with(&expected), "{out}");
    assert!(out.contains("#10      Element.inflateWidget"));
}

#[test]
fn forcing_and_resetting_full_reports_do_not_run_collectors_for_summaries() {
    let calls = Rc::new(Cell::new(0));
    let report = FlutterErrorDetails::new(" summary\nfull message")
        .silent(true)
        .information_collector({
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                vec![ErrorDescription::new("support").into()]
            }
        });
    let mut console = FlutterErrorConsole::new();
    assert!(
        console.dump_error(&report, false, |_| {}),
        "debug ignores silent"
    );
    console.dump_error(&report, false, |text| {
        assert_eq!(text, "Another exception was thrown: summary")
    });
    assert_eq!(calls.get(), 1);
    console.dump_error(&report, true, |text| assert!(text.contains("support")));
    assert_eq!(calls.get(), 2);
    console.reset_error_count();
    console.dump_error(&report, false, |text| assert!(text.contains("support")));
    assert_eq!(calls.get(), 3);
}

const ASSERTION_FILE: &str = "file:///flutter/test/foundation/error_reporting_test.dart";
const REPORT_STACK: &str = concat!(
    "#0      getSampleStack.<anonymous closure> (file:///flutter/test/foundation/error_reporting_test.dart:34:54)\n",
    "#1      new Future.sync (dart:async/future.dart:325:27)\n",
    "#2      getSampleStack (file:///flutter/test/foundation/error_reporting_test.dart:34:10)\n",
    "#3      main (file:///flutter/test/foundation/error_reporting_test.dart:40:40)\n",
);

fn detailed_assertion(message: Option<&str>) -> FlutterErrorDetails {
    FlutterErrorDetails::assertion_at(ASSERTION_FILE, 12, 5, "false", message)
        .stack(REPORT_STACK)
        .library("error handling test")
        .context(ErrorDescription::new("testing the error handling logic"))
        .information_collector(|| {
            vec![
                ErrorDescription::new("line 1 of extra information").into(),
                ErrorDescription::new("line 2 of extra information\n").into(),
            ]
        })
}

fn normalized_report_data() -> (&'static str, &'static str) {
    (
        "The following assertion was thrown testing the error handling logic:\n",
        "When the exception was thrown, this was the stack:\n",
    )
}

#[test]
fn the_located_assertion_puts_its_message_before_the_source_and_uses_it_as_summary() {
    let error = detailed_assertion(Some("Message goes here."));
    let mut console = FlutterErrorConsole::new();
    let mut out = String::new();
    console.dump_error(&error, false, |text| out.push_str(text));
    let (heading, trace_heading) = normalized_report_data();
    assert!(out.contains("EXCEPTION CAUGHT BY ERROR HANDLING TEST"));
    assert!(out.contains(&format!("{heading}Message goes here.\n'{ASSERTION_FILE}':\nFailed assertion: line 12 pos 5: 'false'\n\n{trace_heading}")));
    assert!(out.contains("#0      getSampleStack.<anonymous closure>"));
    assert!(out.contains("#2      getSampleStack"));
    assert!(out.contains("#3      main"));
    assert!(!out.contains("#1      new Future.sync"));
    assert!(out.contains("\nline 1 of extra information\nline 2 of extra information\n"));
    console.dump_error(&error, false, |text| {
        assert_eq!(text, "Another exception was thrown: Message goes here.")
    });
}

#[test]
fn a_long_located_assertion_wraps_five_lines_but_not_its_summary() {
    let message = "word ".repeat(100);
    let error = FlutterErrorDetails::assertion_at(ASSERTION_FILE, 30, 5, "false", Some(&message));
    let mut console = FlutterErrorConsole::new();
    let mut out = String::new();
    console.dump_error(&error, false, |text| out.push_str(text));
    let lines = out.lines().skip(2).take(5).collect::<Vec<_>>();
    assert_eq!(lines, vec!["word ".repeat(20).trim_end(); 5]);
    assert!(out.contains(&format!(
        "\n'{ASSERTION_FILE}':\nFailed assertion: line 30 pos 5: 'false'\n"
    )));
    console.dump_error(&error, false, |text| {
        assert_eq!(
            text,
            format!("Another exception was thrown: {}", message.trim_end())
        );
    });
}

#[test]
fn an_unlabelled_assertion_reports_the_location_and_failed_condition() {
    let error = detailed_assertion(None);
    let mut console = FlutterErrorConsole::new();
    let mut out = String::new();
    console.dump_error(&error, false, |text| out.push_str(text));
    let (heading, trace_heading) = normalized_report_data();
    let (_, body) = out.split_once(heading).unwrap();
    let (assertion, rest) = body.split_once(trace_heading).unwrap();
    let expected =
        format!("'{ASSERTION_FILE}': Failed assertion: line 12 pos 5: 'false': is not true.");
    assert_eq!(
        assertion.split_whitespace().collect::<Vec<_>>().join(" "),
        expected
    );
    assert!(rest.starts_with("#0      getSampleStack.<anonymous closure>"));
    console.dump_error(&error, false, |text| {
        assert_eq!(text, format!("Another exception was thrown: {expected}"));
    });
}

#[test]
fn rust_callers_can_attach_their_actual_assertion_site() {
    let error = FlutterErrorDetails::assertion_here("value > 0", Some("must be positive"));
    let text = error.to_string();
    assert!(text.contains(file!()));
    assert!(text.contains("'value > 0'"));
    assert_eq!(error.summary().as_str(), "must be positive");
}
