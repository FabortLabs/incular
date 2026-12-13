//! Live-stack cases from both debugPrintStack registrations.
#![cfg(debug_assertions)]

use incular_core::{
    DebugPrintBuffer, ErrorDescription, FlutterErrorConsole, FlutterErrorDetails,
    debug_print_current_stack, time::Instant,
};

#[test]
fn a_live_stack_prints_its_label_before_at_most_seven_real_frames() {
    let mut chunks = Vec::new();
    debug_print_current_stack(Some("Example label"), Some(7), |text| {
        chunks.push(text.to_owned())
    });
    assert!(chunks.len() >= 2);
    assert!(chunks[0].contains("Example label"));
    assert!(chunks[1].contains("debug_print_current_stack"));
    let frames = chunks[1]
        .lines()
        .filter(|line| {
            line.trim_start()
                .split_once(':')
                .is_some_and(|(ordinal, _)| {
                    !ordinal.is_empty() && ordinal.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
        .count();
    assert_eq!(frames, 7);
}

#[inline(never)]
fn capture_output(report: impl FnOnce(&mut dyn FnMut(&str))) -> Vec<String> {
    let mut output = Vec::new();
    let mut buffer = DebugPrintBuffer::default();
    let now = Instant::now();
    report(&mut |chunk| {
        buffer.print(Some(chunk), None, now, |line| output.push(line.to_owned()));
    });
    while let Some(wake) = buffer.next_deadline() {
        buffer.flush_due(wake, |line| output.push(line.to_owned()));
    }
    output
}

#[test]
fn a_console_report_keeps_the_live_caller_and_collected_information() {
    let log = capture_output(|sink| {
        let details = FlutterErrorDetails::new("Example exception")
            .capture_native_stack()
            .library("Example library")
            .context(ErrorDescription::new("Example context"))
            .information_collector(|| vec![ErrorDescription::new("Example information").into()]);
        FlutterErrorConsole::new().dump_error(&details, false, sink);
    });

    assert!(log.len() > 3);
    assert!(log[0].contains("EXAMPLE LIBRARY"));
    assert!(log[1].contains("Example context"));
    assert!(log[2].contains("Example exception"));
    let joined = log.join("\n");
    assert!(joined.contains("capture_output"), "{joined}");
    assert!(joined.contains("\nExample information\n"));
}
