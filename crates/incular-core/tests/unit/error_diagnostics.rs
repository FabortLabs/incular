use super::*;
use crate::{FlutterError, FlutterErrorDetails};
use std::{cell::Cell, rc::Rc, sync::Mutex};

#[test]
fn report_is_passive_redacted_once_and_stops_on_drop() {
    let sites = Arc::new(Mutex::new(Vec::new()));
    let lease = FrameworkErrorObserver::install({
        let sites = sites.clone();
        move |site| sites.lock().unwrap().push(site)
    });
    let handled = Rc::new(Cell::new(0));
    let presented = Rc::new(Cell::new(0));
    FlutterError::with_error_presenter(
        {
            let presented = presented.clone();
            move |_| presented.set(presented.get() + 1)
        },
        || {
            FlutterError::with_error_handler(
                {
                    let handled = handled.clone();
                    move |details| {
                        handled.set(handled.get() + 1);
                        FlutterError::present_error(details);
                    }
                },
                || {
                    let line = line!() + 1;
                    FlutterError::report_error(&FlutterErrorDetails::new("private secret"));
                    assert_eq!(
                        sites.lock().unwrap().as_slice(),
                        [FrameworkErrorSite {
                            file: "error_diagnostics.rs",
                            line
                        }]
                    );
                    let app_handled = Rc::new(Cell::new(0));
                    let hook = crate::ApplicationErrorHook::new({
                        let app_handled = app_handled.clone();
                        move |_| app_handled.set(app_handled.get() + 1)
                    });
                    // The scoped handler comes before the application's hook.
                    FlutterError::report_error(&FlutterErrorDetails::new("scoped handler"));
                    assert!(crate::ApplicationErrorHook::dispatch(
                        &FlutterErrorDetails::new("direct dispatch")
                    ));
                    assert_eq!(app_handled.get(), 1);
                    assert_eq!(sites.lock().unwrap().len(), 3);
                    drop(hook);
                    assert!(!crate::ApplicationErrorHook::dispatch(
                        &FlutterErrorDetails::new("direct fallback")
                    ));
                    assert_eq!(sites.lock().unwrap().len(), 4);
                    {
                        let _guard = suppress_duplicate_trace();
                        assert!(is_duplicate_trace());
                        {
                            let _inner = suppress_duplicate_trace();
                        }
                        assert!(is_duplicate_trace());
                    }
                    assert!(!is_duplicate_trace());
                    drop(lease);
                    FlutterError::report_error(&FlutterErrorDetails::new("second report"));
                },
            );
        },
    );
    assert_eq!(handled.get(), 3);
    assert_eq!(presented.get(), 3);
    assert_eq!(sites.lock().unwrap().len(), 4);
}
