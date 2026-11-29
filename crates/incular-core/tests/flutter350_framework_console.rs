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
