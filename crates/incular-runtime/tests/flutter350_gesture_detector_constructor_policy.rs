//! Pinned Flutter constructor assertions contrasted with Incular's arena policy.
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{GestureDetector, Widget};

const SURFACE: Color = Color::rgba(36, 120, 91, 255);

fn fill() -> Widget {
    Widget::box_(Size::new(100., 100.), SURFACE)
}

fn assert_mounts(detector: GestureDetector) {
    let mut runtime = Runtime::new(detector.into()).unwrap();
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    assert!(paint.expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::Rect { color, .. } if *color == SURFACE)
    }));
}

#[test]
fn the_native_pan_and_scale_composition_still_mounts() {
    assert_mounts(
        GestureDetector::new(fill())
            .on_scale_start(|_| {})
            .on_pan_start(|_| {}),
    );
}

#[test]
fn the_native_arena_accepts_axis_recognizers_next_to_a_pan() {
    assert_mounts(
        GestureDetector::new(fill())
            .on_vertical_drag_start(|_| {})
            .on_horizontal_drag_start(|_| {})
            .on_pan_start(|_| {}),
    );
}
