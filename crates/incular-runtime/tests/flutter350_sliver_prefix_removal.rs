//! A live fixed-extent list discovers removed leading rows while dragging back.
use std::time::Instant;

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_runtime::Runtime;
use incular_widgets::{
    ColoredBox, CustomScrollView, Directionality, ScrollController, Sliver,
    SliverChildBuilderDelegate, SliverFixedExtentList, Text, Widget, internal::Key,
};

fn drag(runtime: &mut Runtime, start_y: f32, by: f32, now: Instant) {
    for (phase, y) in [
        (PointerPhase::Down, start_y),
        (PointerPhase::Move, start_y + 20. * by.signum()),
        (PointerPhase::Move, start_y + by),
        (PointerPhase::Up, start_y + by),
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
                position: Offset::new(20., y),
            },
            now,
        );
    }
}

fn check_prefix_reentry(last_missing: usize, drag_back: f32, first: u64) {
    let controller = ScrollController::new();
    let build = |hide_prefix: bool| {
        let rows = SliverChildBuilderDelegate::new(move |index| {
            (!hide_prefix || index > last_missing).then(|| {
                Widget::from(ColoredBox::new(
                    Color::rgba(0, 0, 255, 255),
                    Text::new(index.to_string()),
                ))
                .with_key(Key::Value(index as u64))
            })
        })
        .child_count(30);
        let sliver = SliverFixedExtentList::delegate(100., rows);
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>])
                .controller(controller.clone())
                .cache_extent(0.),
        )
        .into()
    };
    let size = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let mut runtime = Runtime::new(build(false)).unwrap();
    let row_bounds = |rt: &Runtime, index| {
        let tree = rt.tree();
        tree.element_with_key(&Key::Value(index))
            .and_then(|element| tree.element_bounds(element))
    };
    runtime.run_frame_at(size, now).unwrap();
    drag(&mut runtime, 550., -500., now);
    runtime.run_frame_at(size, now).unwrap();
    assert_eq!(controller.offset(), 500.);
    assert_eq!(row_bounds(&runtime, 5).unwrap().origin.y, 0.);
    let last = row_bounds(&runtime, 10).unwrap();
    assert_eq!(last.origin.y + last.size.height, 600.);
    let anchor = runtime.tree().element_with_key(&Key::Value(5)).unwrap();
    let render = runtime.tree().render_id(anchor).unwrap();

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(true)).unwrap();
    runtime.run_frame_at(size, now).unwrap();
    assert_eq!(controller.offset(), 500.);
    drag(&mut runtime, 50., drag_back, now);
    runtime.run_frame_at(size, now).unwrap();
    let active: Vec<_> = (0..12)
        .filter_map(|i| row_bounds(&runtime, i).map(|r| (i, r)))
        .collect();
    assert_eq!(controller.offset(), first as f32 * 100., "{active:?}");
    assert_eq!(row_bounds(&runtime, first).unwrap().origin.y, 0.);
    let last = row_bounds(&runtime, first + 5).unwrap();
    assert_eq!(last.origin.y + last.size.height, 600.);
    assert!((0..first).all(|i| row_bounds(&runtime, i).is_none()));
    assert_eq!(
        runtime.tree().element_with_key(&Key::Value(5)),
        Some(anchor)
    );
    assert_eq!(runtime.tree().render_id(anchor), Some(render));
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn removed_offscreen_prefix_corrects_the_scroll_offset_on_backwards_drag() {
    check_prefix_reentry(3, 400., 4);
}

#[test]
fn removing_only_index_zero_makes_progress_instead_of_retrying_a_zero_correction() {
    check_prefix_reentry(0, 500., 1);
}
