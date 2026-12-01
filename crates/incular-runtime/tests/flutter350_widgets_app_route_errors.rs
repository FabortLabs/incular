//! Mounted named-route failures must not alter the retained navigation stack.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{RouterError, SizedBox, WidgetsApp};

fn mount(app: WidgetsApp) -> Runtime {
    let mut runtime = Runtime::new(app.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(80., 80.)))
        .unwrap();
    runtime
}

#[test]
fn unknown_named_push_describes_the_route_search_and_leaves_navigation_unchanged() {
    let generator_calls = Rc::new(Cell::new(0));
    let calls = generator_calls.clone();
    let app = WidgetsApp::new(SizedBox::square(10.))
        .on_generate_route(move |route| {
            assert_eq!(route.location(), "/path");
            calls.set(calls.get() + 1);
            None
        })
        .checked_mode_banner(false);
    let controller = app.controller();
    let _runtime = mount(app);
    let before = controller.route_stack();
    let failure = controller.push_route("/path").unwrap_err();
    let RouterError::RouteGeneration(error) = failure else {
        panic!("expected structured route generation diagnostics");
    };
    if cfg!(debug_assertions) {
        assert_eq!(
            error.to_string_deep(),
            concat!(
                "FlutterError\n",
                "   Could not find a generator for route RouteSettings(\"/path\", null)\n",
                "   in the _WidgetsAppState.\n",
                "   Make sure your root app widget has provided a way to generate\n",
                "   this route.\n",
                "   Generators for routes are searched for in the following order:\n",
                "    1. For the \"/\" route, the \"home\" property, if non-null, is used.\n",
                "    2. Otherwise, the \"routes\" table is used, if it has an entry for\n",
                "   the route.\n",
                "    3. Otherwise, onGenerateRoute is called. It should return a\n",
                "   non-null value for any valid route not handled by \"home\" and\n",
                "   \"routes\".\n",
                "    4. Finally if all else fails onUnknownRoute is called.\n",
                "   Unfortunately, onUnknownRoute was not set.\n",
            )
        );
    }
    assert_eq!(controller.route_stack(), before);
    assert_eq!(generator_calls.get(), 1);
}

#[test]
fn empty_unknown_route_callback_reports_its_own_failed_admission() {
    let calls = Rc::new(Cell::new(0));
    let called = calls.clone();
    let app = WidgetsApp::new(SizedBox::square(10.))
        .on_generate_route(|_| None)
        .on_unknown_route_optional(move |route| {
            assert_eq!(route.location(), "/path");
            called.set(called.get() + 1);
            None
        })
        .checked_mode_banner(false);
    let controller = app.controller();
    let _runtime = mount(app);
    let before = controller.route_stack();
    let failure = controller.push_route("/path").unwrap_err();
    let RouterError::RouteGeneration(error) = failure else {
        panic!("expected a structured invalid fallback result");
    };
    if cfg!(debug_assertions) {
        assert_eq!(
            error.to_string_deep(),
            concat!(
                "FlutterError\n",
                "   The onUnknownRoute callback returned null.\n",
                "   When the _WidgetsAppState requested the route\n",
                "   RouteSettings(\"/path\", null) from its onUnknownRoute callback,\n",
                "   the callback returned null. Such callbacks must never return\n",
                "   null.\n",
            )
        );
    }
    assert_eq!(controller.route_stack(), before);
    assert_eq!(calls.get(), 1);
}
