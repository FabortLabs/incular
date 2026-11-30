use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_gestures::PointerEvent;
use incular_widgets::{
    TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget, internal::WidgetTree,
};

fn mounted_view() -> (
    WidgetTree,
    incular_widgets::ScrollController,
    incular_widgets::ScrollController,
) {
    let delegate = TwoDimensionalChildDelegate::new(10, 10, |_| {
        Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
    });
    let view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    frame(&mut tree);
    (tree, h, v)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn drag(tree: &mut WidgetTree, pointer: u64, delta: Offset) {
    // Flutter tester.drag first moves to the 20 px slop box edge, then
    // its extension on the other axis if the vector crosses that too.
    let mut steps: Vec<_> = [delta.x.abs(), delta.y.abs()]
        .into_iter()
        .filter(|&value| value > 20.0)
        .map(|value| 20.0 / value)
        .collect();
    steps.sort_by(f32::total_cmp);
    steps.dedup();
    steps.push(1.0);
    let origin = Offset::new(400.0, 300.0);
    let now = Instant::now();
    for (i, (phase, position)) in [(PointerPhase::Down, origin)]
        .into_iter()
        .chain(steps.into_iter().map(|fraction| {
            (
                PointerPhase::Move,
                origin + Offset::new(delta.x * fraction, delta.y * fraction),
            )
        }))
        .chain([(PointerPhase::Up, origin + delta)])
        .enumerate()
    {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer,
                position,
                phase,
                time: now + Duration::from_millis(i as u64 * 200),
            },
        );
    }
    frame(tree);
}

#[test]
fn default_drag_locks_to_the_first_axis_crossing_slop_like_flutter() {
    let (mut tree, h, v) = mounted_view();
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
    for (index, (delta, expected)) in [
        (Offset::new(0.0, -100.0), (0.0, 80.0)),
        (Offset::new(-100.0, 0.0), (80.0, 80.0)),
        (Offset::new(-10.0, -50.0), (80.0, 110.0)),
        (Offset::new(-50.0, -10.0), (110.0, 110.0)),
        (Offset::new(-20.0, -50.0), (110.0, 140.0)),
        (Offset::new(-50.0, -20.0), (140.0, 140.0)),
    ]
    .into_iter()
    .enumerate()
    {
        drag(&mut tree, index as u64 + 1, delta);
        assert_eq!(
            (h.offset(), v.offset()),
            expected,
            "gesture {index} delta {delta:?}"
        );
    }
}
