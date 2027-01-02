use incular_core::{Color, Size};
use incular_platform::{PlatformEvent, RelativeMouseMotionEvent, WindowEvent, WindowOptions};
use incular_runtime::Application;
use incular_widgets::Widget;
use std::{cell::RefCell, rc::Rc};

#[test]
fn window_relative_mouse_callback_does_not_hit_test_or_cross_window_ids() {
    let mut app = Application::new(|_| Widget::box_(Size::new(40., 30.), Color::BLACK)).unwrap();
    let first = app.primary_window();
    let second = app
        .open_window(
            WindowOptions::new("Second"),
            Widget::box_(Size::new(10., 10.), Color::BLACK),
        )
        .unwrap()
        .id();
    let rows = Rc::new(RefCell::new(Vec::new()));
    let output = rows.clone();
    app.on_relative_mouse_motion(move |id, motion| output.borrow_mut().push((id, motion)));
    let event = RelativeMouseMotionEvent::new(42, -4.5, 9.25).unwrap();
    app.handle_window_event(WindowEvent::platform(
        first,
        PlatformEvent::RelativeMouseMotion(event),
    ));
    app.handle_window_event(WindowEvent::platform(
        second,
        PlatformEvent::RelativeMouseMotion(event),
    ));
    assert_eq!(&*rows.borrow(), &[(first, event), (second, event)]);
    let invalid = RelativeMouseMotionEvent {
        device: 42,
        delta_x: f64::NAN,
        delta_y: 6.,
    };
    app.handle_window_event(WindowEvent::platform(
        first,
        PlatformEvent::RelativeMouseMotion(invalid),
    ));
    assert_eq!(rows.borrow().len(), 2);
    let stale =
        incular_platform::WindowId::from_parts(first.index(), first.generation().wrapping_add(1));
    app.handle_window_event(WindowEvent::platform(
        stale,
        PlatformEvent::RelativeMouseMotion(event),
    ));
    assert_eq!(rows.borrow().len(), 2);
    assert_eq!(
        incular_platform::PlatformCapabilities::unsupported()
            .advanced_input
            .relative_mouse_motion,
        incular_platform::CapabilitySupport::Unsupported,
    );
    app.clear_relative_mouse_motion();
    app.handle_window_event(WindowEvent::platform(
        first,
        PlatformEvent::RelativeMouseMotion(event),
    ));
    assert_eq!(rows.borrow().len(), 2);
}
