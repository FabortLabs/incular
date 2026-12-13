//! Onstage list rows during the two pinned vertical drag fixtures.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, Widget};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn row_color(index: usize) -> Color {
    Color::rgba(index as u8, 98, 205, 255)
}

fn build(top_padding: f32) -> (Runtime, ScrollController) {
    let controller = ScrollController::new();
    let rows = (0..6)
        .map(|index| Widget::box_(Size::new(800., 290.), row_color(index)).with_key(index as u64));
    let list = ListView::new(rows)
        .item_extent(290.)
        .padding(EdgeInsets::from_ltrb(0., top_padding, 0., 0.))
        .controller(controller.clone());
    let scene = Directionality::new(TextDirection::Ltr, list);
    (Runtime::new(scene.into()).unwrap(), controller)
}

fn painted(runtime: &mut Runtime, expected: &[usize], t: Instant) {
    let (paint, _) = runtime.run_frame_at(Constraints::tight(VIEW), t).unwrap();
    let colors: Vec<_> = visible::visible(&paint)
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(
        colors,
        expected.iter().copied().map(row_color).collect::<Vec<_>>()
    );
}

fn drag(runtime: &mut Runtime, from: Offset, by: Offset, t: Instant) {
    let absolute = |dx, dy| Offset::new(from.x + dx, from.y + dy);
    let toward = |value: f32| value.abs().min(20.) * value.signum();
    for (phase, position) in [
        (PointerPhase::Down, from),
        (PointerPhase::Move, absolute(toward(by.x), toward(by.y))),
        (PointerPhase::Move, absolute(by.x, by.y)),
        (PointerPhase::Up, absolute(by.x, by.y)),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position,
            },
            t,
        );
    }
}

fn row_top(runtime: &Runtime, index: u64) -> f32 {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&index.into()).unwrap())
        .unwrap()
        .origin
        .y
}

#[test]
fn vertical_drags_replace_only_the_onstage_rows_and_ignore_cross_axis_swipes() {
    let (mut runtime, controller) = build(0.);
    let t = Instant::now();
    painted(&mut runtime, &[0, 1, 2], t);
    drag(
        &mut runtime,
        Offset::new(400., 435.),
        Offset::new(0., -300.),
        t,
    );
    painted(&mut runtime, &[1, 2, 3], t);
    assert_eq!(controller.offset(), 300.);
    assert_eq!(
        [1, 2, 3].map(|index| row_top(&runtime, index)),
        [-10., 280., 570.]
    );

    drag(
        &mut runtime,
        Offset::new(400., 425.),
        Offset::new(0., -290.),
        t,
    );
    painted(&mut runtime, &[2, 3, 4], t);
    assert_eq!(controller.offset(), 590.);
    assert_eq!(
        [2, 3, 4].map(|index| row_top(&runtime, index)),
        [-10., 280., 570.]
    );

    drag(
        &mut runtime,
        Offset::new(400., 425.),
        Offset::new(-300., 0.),
        t,
    );
    painted(&mut runtime, &[2, 3, 4], t);
    assert_eq!(controller.offset(), 590.);
}

#[test]
fn vertical_leading_padding_scrolls_out_before_its_first_row() {
    let (mut runtime, controller) = build(250.);
    let t = Instant::now();
    painted(&mut runtime, &[0, 1], t);
    assert_eq!([0, 1].map(|index| row_top(&runtime, index)), [250., 540.]);
    drag(
        &mut runtime,
        Offset::new(400., 395.),
        Offset::new(0., -300.),
        t,
    );
    painted(&mut runtime, &[0, 1, 2], t);
    assert_eq!(controller.offset(), 300.);
    assert_eq!(
        [0, 1, 2].map(|index| row_top(&runtime, index)),
        [-50., 240., 530.]
    );
}
