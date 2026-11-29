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
