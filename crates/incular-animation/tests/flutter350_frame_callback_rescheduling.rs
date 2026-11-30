#![cfg(debug_assertions)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_animation::{
    FrameCallbackOptions, schedule_frame_callback, schedule_frame_microtask,
    scheduler::{
        begin_frame, end_frame, flush_frame_microtasks, has_scheduled_frame,
        transient_callback_count,
    },
    try_schedule_frame_callback_with_options,
};
use incular_core::{DiagnosticLevel, FlutterError, time::Instant};

fn options(request: bool) -> FrameCallbackOptions {
    FrameCallbackOptions {
        rescheduling: true,
        schedule_new_frame: request,
    }
}

#[test]
fn rescheduling_without_an_active_callback_reports_three_diagnostics() {
    assert!(!has_scheduled_frame());
    let error = try_schedule_frame_callback_with_options(|_| unreachable!(), options(true))
        .expect_err("an initial registration is not a reschedule");
    let diagnostics = error.diagnostics();
    assert_eq!(
        diagnostics
            .iter()
            .map(|item| item.level())
            .collect::<Vec<_>>(),
        [
            DiagnosticLevel::Summary,
            DiagnosticLevel::Info,
            DiagnosticLevel::Hint
        ]
    );
    assert_eq!(
        diagnostics[0].as_str(),
        "scheduleFrameCallback called with rescheduling true, but no callback is in scope."
    );
    assert!(diagnostics[1].as_str().contains("entirely synchronous"));
    assert!(diagnostics[2].as_str().contains("initial registration"));
    assert!(diagnostics[2].as_str().contains("asynchronous"));
    assert!(error.to_string_deep().starts_with("FlutterError"));
    assert_eq!(transient_callback_count(), 0);
    assert!(
        has_scheduled_frame(),
        "request happens before error construction"
    );
    let now = Instant::now();
    begin_frame(now);
    end_frame(now);
    assert!(!has_scheduled_frame());
}

fn register_origin(callback: impl FnOnce(Instant) + 'static) -> u32 {
    let registration_line = line!() + 1;
    schedule_frame_callback(callback);
    registration_line
}

#[test]
fn synchronous_rescheduling_keeps_the_origin_after_the_callback_has_yielded() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let microtask_rejected = Rc::new(Cell::new(false));
    let following_ran = Rc::new(Cell::new(false));
    let line = register_origin({
        let following_ran = following_ran.clone();
        let microtask_rejected = microtask_rejected.clone();
        move |_| {
            try_schedule_frame_callback_with_options(
                |_| panic!("rescheduled callback failed"),
                options(true),
            )
            .unwrap();
            schedule_frame_callback(move |_| following_ran.set(true));
            schedule_frame_microtask(move || {
                let rejected =
                    try_schedule_frame_callback_with_options(|_| unreachable!(), options(false))
                        .is_err();
                microtask_rejected.set(rejected);
            });
        }
    });

    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            let now = Instant::now();
            begin_frame(now);
            flush_frame_microtasks();
            end_frame(now);
            assert!(microtask_rejected.get());
            assert!(!following_ran.get());
            assert!(reports.borrow().is_empty());

            let next = now + Duration::from_millis(16);
            begin_frame(next);
            end_frame(next);
            assert!(following_ran.get());
        },
    );
    let reports = reports.take();
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].contains("rescheduled callback failed"),
        "{}",
        reports[0]
    );
    assert!(
        reports[0].contains(&format!(
            "flutter350_frame_callback_rescheduling.rs:{line}:"
        )),
        "{}",
        reports[0],
    );
    assert_eq!(transient_callback_count(), 0);
}
