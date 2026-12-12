//! Recompute a retained sliver window after prepends, swap, or loss of all anchors.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, ListView, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverList, Widget, internal::Key,
};
use std::{rc::Rc, time::Duration};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const NEW: u64 = 30;
const KEY_ZERO: u64 = 31;
const KEY_ONE: u64 = 32;

fn color(i: u64) -> Color {
    Color::rgba(i as u8, 135, 87, 255)
}

fn row(i: u64) -> Widget {
    Widget::box_(Size::new(800., 50.), color(i))
}

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().height(200.).child(child)),
    )
    .into()
}

fn keyed(scroll: &ScrollController, keys: Vec<u64>) -> Widget {
    let keys: Rc<[u64]> = keys.into();
    let build = keys.clone();
    let delegate =
        SliverChildBuilderDelegate::new(move |index| build.get(index).map(|&i| row(i).with_key(i)))
            .child_count(keys.len())
            .find_child_index_callback(move |key| {
                let Key::Value(key) = key else { return None };
                keys.iter().position(|i| i == key)
            });
    let slivers = [Box::new(SliverList::delegate(delegate)) as Box<dyn Sliver>];
    scene(CustomScrollView::new(slivers).controller(scroll.clone()))
}

fn painted(runtime: &mut Runtime, time: Instant, expected: &[u64]) {
    let (paint, _) = runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap();
    let rows: Vec<_> = visible::visible(&paint)
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color: fill, .. } => (0..=KEY_ONE).find(|&i| color(i) == *fill),
            _ => None,
        })
        .collect();
    assert_eq!(rows, expected);
}

fn drag(runtime: &mut Runtime, pointer: u64, start: f32, delta: f32, time: Instant) {
    for (phase, y) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, start + delta.signum() * 20.),
        (PointerPhase::Move, start + delta),
        (PointerPhase::Up, start + delta),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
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
                position: Offset::new(400., y),
            },
            time,
        );
    }
}

fn replace(runtime: &mut Runtime, scene: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene)
        .unwrap();
}

fn at_end() -> (Runtime, ScrollController, Instant) {
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(keyed(&scroll, (0..20).collect())).unwrap();
    let time = Instant::now();
    painted(&mut runtime, time, &[0, 1, 2, 3]);
    drag(
        &mut runtime,
        1,
        325.,
        -1000.,
        time + Duration::from_millis(16),
    );
    let time = time + Duration::from_millis(32);
    painted(&mut runtime, time, &[16, 17, 18, 19]);
    assert_eq!(scroll.offset(), 800.);
    (runtime, scroll, time)
}

#[test]
fn prepending_a_key_shifts_the_visible_rows_without_shifting_pixels() {
    let (mut runtime, scroll, t) = at_end();
    let lease = scroll.attachment_id().unwrap();
    let keys = std::iter::once(NEW).chain(0..20).collect();
    replace(&mut runtime, keyed(&scroll, keys));
    for millis in [16, 32] {
        runtime
            .run_frame_at(Constraints::tight(VIEW), t + Duration::from_millis(millis))
            .unwrap();
    }
    assert_eq!(scroll.offset(), 800.);
    let tree = runtime.tree();
    let tops = [15, 16, 17, 18, 19].map(|key| {
        tree.element_with_key(&(key as u64).into())
            .and_then(|element| tree.element_bounds(element))
            .map(|rect| rect.origin.y)
    });
    assert_eq!(
        tops,
        [Some(200.), Some(250.), Some(300.), Some(350.), Some(400.)]
    );
    painted(
        &mut runtime,
        t + Duration::from_millis(48),
        &[15, 16, 17, 18],
    );
    assert_eq!(scroll.attachment_id(), Some(lease));
    drag(&mut runtime, 2, 275., 1000., t + Duration::from_millis(64));
    painted(&mut runtime, t + Duration::from_millis(80), &[NEW, 0, 1, 2]);
    assert_eq!(scroll.offset(), 0.);
}

#[test]
fn moving_a_trailing_key_toward_the_start_recalculates_the_end_window() {
    let (mut runtime, scroll, t) = at_end();
    let mut keys: Vec<_> = (0..20).collect();
    keys.swap(3, 19);
    let lease = scroll.attachment_id().unwrap();
    replace(&mut runtime, keyed(&scroll, keys));
    painted(
        &mut runtime,
        t + Duration::from_millis(16),
        &[16, 17, 18, 3],
    );
    assert_eq!(scroll.offset(), 800.);
    assert_eq!(scroll.attachment_id(), Some(lease));
}

#[test]
fn removing_every_valid_offset_recovers_from_the_zero_height_first_row() {
    let scroll = ScrollController::new();
    let build = |show| {
        let mut children: Vec<_> = if show {
            (0..20).map(row).collect()
        } else {
            Vec::new()
        };
        children.push(SizedBox::new().into());
        children.push(row(KEY_ZERO).with_key("key0"));
        children.push(row(KEY_ONE).with_key("key1"));
        scene(ListView::new(children).controller(scroll.clone()))
    };
    let mut runtime = Runtime::new(build(true)).unwrap();
    let t = Instant::now();
    painted(&mut runtime, t, &[0, 1, 2, 3]);
    drag(&mut runtime, 1, 325., -1000., t + Duration::from_millis(16));
    painted(
        &mut runtime,
        t + Duration::from_millis(32),
        &[18, 19, KEY_ZERO, KEY_ONE],
    );
    assert_eq!(scroll.offset(), 900.);
    replace(&mut runtime, build(false));
    painted(
        &mut runtime,
        t + Duration::from_millis(48),
        &[KEY_ZERO, KEY_ONE],
    );
    assert_eq!(scroll.offset(), 0.);
    let tree = runtime.tree();
    for (key, top) in [("key0", 200.), ("key1", 250.)] {
        let id = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(tree.element_bounds(id).unwrap().origin.y, top);
    }
}
