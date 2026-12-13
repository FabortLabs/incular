use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Alignment, Directionality, FixedExtentScrollController, ListWheelScrollView,
    RevealedOffset, Scrollable, ShowOnScreen, SizedBox, Text, WheelChildDelegate, Widget,
    internal::Key,
};
use std::time::{Duration, Instant};

const EXTENT: f32 = 100.;

fn outer(index: u64) -> Key {
    Key::Value(87_000 + index)
}

fn inner(index: u64) -> Key {
    Key::Value(87_010 + index)
}

fn scene(controller: &FixedExtentScrollController) -> Widget {
    let rows = (0..10)
        .map(|index| {
            let text = Widget::from(Text::new(format!("Item {index}")))
                .with_key(Key::Value(87_020 + index));
            let child = Widget::from(SizedBox::square(50.).child(text)).with_key(inner(index));
            Widget::from(Align::new(Alignment::CENTER, child)).with_key(outer(index))
        })
        .collect();
    let wheel = ListWheelScrollView::new(
        controller.controller(),
        EXTENT,
        WheelChildDelegate::children(rows),
    );
    Directionality::new(
        TextDirection::Ltr,
        Align::new(
            Alignment::CENTER,
            SizedBox::new().width(300.).height(500.).child(wheel),
        ),
    )
    .into()
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), time)
        .unwrap();
}

#[test]
fn reveal_geometry_centers_the_row_regardless_of_alignment_or_descendant_depth() {
    let fixed = FixedExtentScrollController::with_item_extent(3, EXTENT);
    let mut runtime = Runtime::new(scene(&fixed)).unwrap();
    frame(&mut runtime, Instant::now());
    let tree = runtime.tree();
    let subrect = Some(rect(40., 40., 10., 10.));
    for (key, bounds, subset) in [
        (
            outer(5),
            rect(0., 200., 300., 100.),
            rect(40., 240., 10., 10.),
        ),
        (
            inner(5),
            rect(125., 225., 50., 50.),
            rect(165., 265., 10., 10.),
        ),
    ] {
        let target = tree.element_with_key(&key).unwrap();
        for alignment in [0., 1.] {
            for (request, expected) in [(None, bounds), (subrect, subset)] {
                assert_eq!(
                    Scrollable::get_offset_to_reveal(tree, target, alignment, request),
                    Some(RevealedOffset {
                        offset: 500.,
                        rect: expected
                    }),
                );
            }
        }
    }
    assert_eq!(fixed.controller().offset(), 300.);
}

#[test]
fn show_on_screen_centers_direct_and_nested_rows_and_animates_when_requested() {
    let fixed = FixedExtentScrollController::with_item_extent(3, EXTENT);
    let controller = fixed.controller();
    let mut runtime = Runtime::new(scene(&fixed)).unwrap();
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    frame(&mut runtime, start);
    assert_eq!(controller.offset(), 300.);
    for (millis, key, offset) in [
        (16, outer(5), 500.),
        (32, outer(7), 700.),
        (48, inner(9), 900.),
    ] {
        let tree = runtime.tree();
        let target = tree.element_with_key(&key).unwrap();
        assert_eq!(
            Scrollable::show_on_screen(tree, target, ShowOnScreen::default()),
            1
        );
        frame(&mut runtime, at(millis));
        assert_eq!(controller.offset(), offset);
    }
    let tree = runtime.tree();
    let target = tree.element_with_key(&outer(7)).unwrap();
    assert_eq!(
        Scrollable::show_on_screen(
            tree,
            target,
            ShowOnScreen::new().duration(Duration::from_secs(2))
        ),
        1,
    );
    frame(&mut runtime, at(64));
    frame(&mut runtime, at(1_064));
    assert!((700.0..900.0).contains(&controller.offset()) && controller.offset() > 700.);
    frame(&mut runtime, at(2_064));
    assert_eq!(controller.offset(), 700.);
}

#[test]
fn reveal_uses_the_wheel_axis_even_when_the_caller_requests_horizontal() {
    let fixed = FixedExtentScrollController::with_item_extent(3, EXTENT);
    let mut runtime = Runtime::new(scene(&fixed)).unwrap();
    frame(&mut runtime, Instant::now());
    let tree = runtime.tree();
    let text = tree.element_with_key(&Key::Value(87_025)).unwrap();
    let result = Scrollable::get_offset_to_reveal_with_axis(tree, text, 0., None, Axis::Horizontal);
    assert_eq!(result.unwrap().offset, 500.);
    assert_eq!(
        result,
        Scrollable::get_offset_to_reveal(tree, text, 0., None)
    );
}

#[test]
fn ensure_visible_keeps_directional_policy_while_using_the_centered_row_target() {
    use incular_widgets::{EnsureVisible, ScrollPositionAlignmentPolicy};

    let fixed = FixedExtentScrollController::with_item_extent(3, EXTENT);
    let controller = fixed.controller();
    let mut runtime = Runtime::new(scene(&fixed)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    let tree = runtime.tree();
    let row = tree.element_with_key(&inner(5)).unwrap();
    assert_eq!(
        Scrollable::ensure_visible(
            tree,
            row,
            EnsureVisible::new()
                .alignment_policy(ScrollPositionAlignmentPolicy::KeepVisibleAtStart),
        ),
        0
    );
    assert_eq!(controller.offset(), 300.);
    assert_eq!(
        Scrollable::ensure_visible(tree, row, EnsureVisible::new().alignment(0.)),
        1
    );
    frame(&mut runtime, start + Duration::from_millis(16));
    assert_eq!(controller.offset(), 500.);
}
