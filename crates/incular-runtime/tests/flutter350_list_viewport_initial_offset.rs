//! Positive initial offsets and delegate replacement on a real ListView.
use incular_config::{Axis, Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, SizedBox, Text, Widget};
use std::{cell::RefCell, rc::Rc};

fn observe_callbacks(axis: Axis, initial_offset: f32) -> [Vec<usize>; 3] {
    let log = Rc::new(RefCell::new(Vec::new()));
    let build = |controller: &ScrollController| {
        let log = log.clone();
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            ListView::builder_unbounded(move |index| {
                log.borrow_mut().push(index);
                let (width, height) = match axis {
                    Axis::Vertical => (500., 200.),
                    Axis::Horizontal => (200., 500.),
                };
                Widget::from(
                    SizedBox::new()
                        .width(width)
                        .height(height)
                        .child(Text::new(index.to_string())),
                )
                .with_key(index as u64)
            })
            .scroll_direction(axis)
            .controller(controller.clone()),
        ))
    };
    let first = ScrollController::new().with_initial_scroll_offset(initial_offset);
    let mut runtime = Runtime::new(build(&first)).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(view).unwrap();
    assert_eq!(first.metrics().pixels, initial_offset);
    let initial = std::mem::take(&mut *log.borrow_mut());

    first.jump_to(600.);
    let root = runtime.tree().root().unwrap();
    let mut reconfigure = || {
        let controller = ScrollController::new().with_initial_scroll_offset(initial_offset);
        runtime.schedule_update(root, build(&controller)).unwrap();
        runtime.run_frame(view).unwrap();
        assert_eq!(controller.metrics().pixels, 600.);
        std::mem::take(&mut *log.borrow_mut())
    };
    [initial, reconfigure(), reconfigure()]
}

#[test]
fn vertically_offset_list_uses_the_flutter_cached_builder_windows() {
    assert_eq!(
        observe_callbacks(Axis::Vertical, 300.),
        [
            (0..6).collect::<Vec<_>>(),
            (0..8).collect(),
            (1..8).collect()
        ]
    );
}

#[test]
fn horizontally_offset_list_uses_the_flutter_cached_builder_windows() {
    assert_eq!(
        observe_callbacks(Axis::Horizontal, 500.),
        [
            (0..8).collect::<Vec<_>>(),
            (1..9).collect(),
            (1..9).collect()
        ]
    );
}
