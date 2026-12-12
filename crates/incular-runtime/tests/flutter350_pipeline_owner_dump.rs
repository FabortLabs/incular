use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::WindowOptions;
use incular_runtime::Application;
use incular_widgets::Widget;

#[test]
fn the_live_pipeline_dump_keeps_window_roots_on_separate_lines_without_waking_them() {
    let first_size = Size::new(96., 48.);
    let second_size = Size::new(54., 32.);
    let mut app = Application::new(move |_| Widget::box_(first_size, Color::WHITE)).unwrap();
    let first = app.primary_window();
    let second = app
        .open_window(
            WindowOptions {
                title: "Child picture".into(),
                initial_logical_size: second_size,
                ..Default::default()
            },
            Widget::box_(second_size, Color::BLACK),
        )
        .unwrap()
        .id();
    let clock = Instant::now();
    for (id, extent) in [(first, first_size), (second, second_size)] {
        app.run_window_frame_at(id, Constraints::tight(extent), clock)
            .unwrap()
            .unwrap();
        assert!(!app.frame_requested(id));
    }

    let dump = app.debug_dump();
    let lines: Vec<_> = dump.lines().collect();
    assert_eq!(lines.len(), 5, "expected real line breaks: {dump:?}");
    assert_eq!(lines[0], "Application");
    assert!(lines[1].starts_with(&format!("  {first} title=")));
    // The primary window's builder adds its own element above the box.
    assert!(
        lines[2].starts_with("    root elements=2 render=2"),
        "{dump}"
    );
    assert!(lines[3].starts_with(&format!("  {second} title=\"Child picture\"")));
    assert!(lines[4].starts_with("    root elements=1 render=1"));
    assert_eq!(app.debug_dump(), dump);
    assert!(!app.frame_requested(first));
    assert!(!app.frame_requested(second));

    assert!(app.close_window(second));
    let remaining = app.debug_dump();
    let remaining_lines: Vec<_> = remaining.lines().collect();
    assert_eq!(remaining_lines.as_slice(), &lines[..3]);
}
