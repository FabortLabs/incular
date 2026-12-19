use incular_core::{Color, Size};
use incular_platform::WindowOptions;
use incular_runtime::Application;
use incular_widgets::Widget;

#[test]
fn reusable_window_id_snapshots_replace_closed_and_recycled_ids_in_slot_order() {
    let widget = || Widget::box_(Size::new(1., 1.), Color::WHITE);
    let mut app = Application::new(move |_| widget()).unwrap();
    let primary = app.primary_window();
    let first = app
        .open_window(WindowOptions::default(), widget())
        .unwrap()
        .id();
    let second = app
        .open_window(WindowOptions::default(), widget())
        .unwrap()
        .id();
    let mut ids = Vec::with_capacity(3);
    let ptr = ids.as_ptr();

    app.active_window_ids_into(&mut ids);
    assert_eq!(ids, [primary, first, second]);
    assert!(app.close_window(first));
    app.active_window_ids_into(&mut ids);
    assert_eq!(ids, [primary, second]);

    let reused = app
        .open_window(WindowOptions::default(), widget())
        .unwrap()
        .id();
    assert_eq!(reused.index(), first.index());
    assert_ne!(reused, first);
    app.active_window_ids_into(&mut ids);
    assert_eq!(ids, [primary, reused, second]);
    assert_eq!(ids, app.active_window_ids());
    assert_eq!(ids.as_ptr(), ptr);
    assert_eq!(app.diagnostics().active_windows, ids.len());
}
