#[test]
fn the_foundation_facade_exposes_neutral_error_reports() {
    use incular::foundation::{ErrorDescription, FlutterErrorConsole, FlutterErrorDetails};

    let report = FlutterErrorDetails::new("Test").context(ErrorDescription::new("while mounting"));
    assert_eq!(report.summary().as_str(), "Test");
    let mut console = FlutterErrorConsole::new();
    assert!(console.dump_error(&report, false, |output| assert!(output.contains("Test"))));
    console.dump_error(&report, false, |output| {
        assert_eq!(output, "Another exception was thrown: Test");
    });
}

#[test]
fn structured_errors_check_the_summary_from_the_public_facade() {
    use incular::foundation::{ErrorDescription, FlutterError, MalformedFlutterErrorKind};
    let malformed =
        FlutterError::try_from_parts([ErrorDescription::new("detail").into()]).unwrap_err();
    assert_eq!(
        malformed.kind(),
        MalformedFlutterErrorKind::MissingLeadingSummary
    );
}

#[test]
fn structured_error_presentation_is_available_without_a_design_system() {
    use std::{cell::RefCell, rc::Rc};

    use incular::foundation::{FlutterError, FlutterErrorDetails, FlutterStructuredErrorReporter};

    let events = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_presenter(
        {
            let events = events.clone();
            let reporter = FlutterStructuredErrorReporter::new();
            move |details| {
                let event = reporter.event(details);
                events.borrow_mut().push(event);
            }
        },
        || FlutterError::report_error(&FlutterErrorDetails::new("public report")),
    );
    assert_eq!(events.borrow().len(), 1);
    let events = events.borrow();
    assert_eq!(events[0]["errorsSinceReload"], 0);
    assert!(
        events[0]["renderedErrorText"]
            .as_str()
            .unwrap()
            .contains("public report")
    );
}
