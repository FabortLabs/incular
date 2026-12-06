//! Flutter SliverList mutations at a retained scroll position.
#[path = "../../incular-widgets/tests/common/visible.rs"]
mod visible;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomScrollView, Directionality, ScrollController, SizedBox, Sliver,
    SliverChildBuilderDelegate, SliverList, Text, Widget, internal::Key,
};
use std::{cell::Cell, rc::Rc};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn color(key: u64) -> Color {
    Color::rgba(key as u8, 157, 131, 255)
}

fn frame(runtime: &mut Runtime, t: Instant) -> incular_rendering::DisplayList {
    runtime.run_frame_at(Constraints::tight(VIEW), t).unwrap().0
}

fn view(scroll: &ScrollController, sliver: SliverList) -> Widget {
    let slivers = [Box::new(sliver) as Box<dyn Sliver>];
    Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .height(500.)
                .child(CustomScrollView::new(slivers).controller(scroll.clone())),
        ),
    )
    .into()
}

fn keyed(scroll: &ScrollController, keys: Vec<u64>, observed: &Rc<Cell<usize>>) -> Widget {
    let count = keys.len();
    let keys: Rc<[u64]> = keys.into();
    let items = keys.clone();
    let observed = observed.clone();
    let children = SliverChildBuilderDelegate::new(move |index| {
        items
            .get(index)
            .map(|&key| Widget::box_(Size::new(800., 300.), color(key)).with_key(key))
    })
    .child_count(count)
    .find_child_index_callback(move |key| {
        observed.set(observed.get() + 1);
        let Key::Value(key) = key else { return None };
        keys.iter().position(|k| k == key)
    });
    view(scroll, SliverList::delegate(children))
}

fn painted(runtime: &mut Runtime, expected: &[u64], t: Instant) {
    let paint = frame(runtime, t);
    let rows: Vec<_> = visible::visible(&paint)
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color: paint, .. } => (0..120).find(|&key| color(key) == *paint),
            _ => None,
        })
        .collect();
    assert_eq!(rows, expected);
}

fn update(runtime: &mut Runtime, widget: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), widget)
        .unwrap();
}

fn verify_at_deep_offset(initial: f32, replacement: Vec<u64>, expected: &[u64], settled: f32) {
    let scroll = ScrollController::new().with_initial_scroll_offset(initial);
    let calls = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(keyed(&scroll, (0..20).collect(), &calls)).unwrap();
    let t = Instant::now();
    painted(&mut runtime, &[18, 19], t);
    assert_eq!(scroll.offset(), initial);
    assert_eq!(calls.get(), 0, "cold layout must not look up any old keys");
    let lease = scroll.attachment_id().unwrap();
    update(&mut runtime, keyed(&scroll, replacement, &calls));
    painted(&mut runtime, expected, t);
    assert!(calls.get() > 0, "the new delegate must query previous keys");
    assert_eq!(scroll.attachment_id(), Some(lease));
    assert_eq!(scroll.offset(), settled);
    assert!(!scroll.is_scrolling(), "a content update must not bounce");
}

#[test]
fn reversing_keys_preserves_the_deep_position_and_lays_out_the_new_visible_rows() {
    let scroll = ScrollController::new().with_initial_scroll_offset(5400.);
    let calls = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(keyed(&scroll, (0..20).collect(), &calls)).unwrap();
    let t = Instant::now();
    painted(&mut runtime, &[18, 19], t);
    assert_eq!(scroll.offset(), 5400.);
    assert_eq!(calls.get(), 0);
    let lease = scroll.attachment_id();
    update(
        &mut runtime,
        keyed(&scroll, (0..20).rev().collect(), &calls),
    );
    painted(&mut runtime, &[1, 0], t);
    assert!(calls.get() > 0);
    assert_eq!(scroll.attachment_id(), lease);
    assert_eq!(scroll.offset(), 5400.);
    assert!(!scroll.is_scrolling());
    assert!(scroll.jump_to(0.));
    painted(&mut runtime, &[19, 18], t);
    assert_eq!(scroll.offset(), 0.);
}

#[test]
fn replacing_every_key_preserves_position_and_discards_the_old_rows() {
    let scroll = ScrollController::new().with_initial_scroll_offset(5400.);
    let calls = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(keyed(&scroll, (0..20).collect(), &calls)).unwrap();
    let t = Instant::now();
    painted(&mut runtime, &[18, 19], t);
    assert_eq!(scroll.offset(), 5400.);
    assert_eq!(calls.get(), 0);
    let lease = scroll.attachment_id();
    update(&mut runtime, keyed(&scroll, (100..120).collect(), &calls));
    painted(&mut runtime, &[118, 119], t);
    assert!(calls.get() > 0);
    assert_eq!(scroll.attachment_id(), lease);
    assert_eq!(scroll.offset(), 5400.);
    assert!(!scroll.is_scrolling());
    assert!(scroll.jump_to(0.));
    painted(&mut runtime, &[100, 101], t);
    assert_eq!(scroll.offset(), 0.);
}

#[test]
fn shortening_the_list_clamps_synchronously_to_the_new_end() {
    verify_at_deep_offset(5500., (0..19).collect(), &[17, 18], 5200.);
}

#[test]
fn reordering_two_builder_children_lays_out_both_after_controller_replacement() {
    let build = |controller, names: [&'static str; 2]| {
        view(
            controller,
            SliverList::builder(2, move |index| {
                Widget::from(SizedBox::new().child(Text::new(format!("Tile {}", names[index]))))
                    .with_key(names[index])
            }),
        )
    };
    let t = Instant::now();
    let first = ScrollController::new();
    let second = ScrollController::new();
    let mut runtime = Runtime::new(build(&first, ["1", "2"])).unwrap();
    for (order, controller) in [(["1", "2"], &first), (["2", "1"], &second)] {
        if !std::ptr::eq(controller, &first) {
            update(&mut runtime, build(controller, order));
        }
        let paint = frame(&mut runtime, t);
        let count = paint.expanded().commands().iter().filter(|command| {
            matches!(command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty())
        }).count();
        assert_eq!(count, 2);
        let tree = runtime.tree();
        let top = order.map(|key| {
            tree.element_bounds(tree.element_with_key(&key.into()).unwrap())
                .unwrap()
                .origin
                .y
        });
        assert!(top[0] < top[1], "{top:?}");
        assert!(controller.has_clients());
    }
}

#[test]
fn a_large_counted_list_samples_the_start_without_building_the_skipped_prefix() {
    let scroll = ScrollController::new().with_initial_scroll_offset(3_000_000.);
    let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let built = calls.clone();
    let sliver = SliverList::builder(20_000, move |index| {
        built.borrow_mut().push(index);
        SizedBox::new().height(300.)
    });
    let mut runtime = Runtime::new(view(&scroll, sliver)).unwrap();
    frame(&mut runtime, Instant::now());
    assert_eq!(scroll.offset(), 3_000_000.);
    let indices = calls.borrow();
    assert!(indices.contains(&10_000), "{indices:?}");
    assert!(
        !indices.iter().any(|&i| (64..9_990).contains(&i)),
        "{indices:?}"
    );
    assert!(indices.len() < 64, "{indices:?}");
}

/// framework_test.dart:1111 exercises manual same-frame removal and
/// recreation. At the Incular boundary the retained delegate is updated in
/// separate passes; the viewport and scroll position stay alive throughout.
#[test]
fn a_retained_sliver_can_remove_and_recreate_the_same_global_key_twice() {
    use incular_runtime::Signal;
    use incular_widgets::{Builder, GlobalKey};

    let key = GlobalKey::new();
    let key_lookup = Key::Global(key);
    let present = Signal::new(true);
    let scroll = ScrollController::new();
    let mut runtime = Runtime::new(
        Builder::new({
            let present = present.clone();
            let scroll = scroll.clone();
            move |_| {
                let items = present.get().then(|| {
                    Widget::from(Text::new("child").text_direction(TextDirection::Ltr))
                        .with_key(key)
                });
                let slivers: [Box<dyn Sliver>; 1] = [Box::new(SliverList::list(items))];
                Directionality::new(
                    TextDirection::Ltr,
                    Center::new(
                        SizedBox::new()
                            .height(100.)
                            .child(CustomScrollView::new(slivers).controller(scroll.clone())),
                    ),
                )
                .into()
            }
        })
        .into(),
    )
    .unwrap();
    let t = Instant::now();
    let text_paints = |list: &incular_rendering::DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCommand::GlyphRun { .. }))
    };
    assert!(text_paints(&frame(&mut runtime, t)));
    let lease = scroll.attachment_id().unwrap();
    let mut previous = runtime.tree().element_with_key(&key_lookup).unwrap();

    for _ in 0..2 {
        present.set(false);
        assert!(!text_paints(&frame(&mut runtime, t)));
        assert!(runtime.tree().element_with_key(&key_lookup).is_none());
        assert!(!runtime.tree().element_exists(previous));
        assert_eq!(runtime.tree().global_key_count(), 0);
        assert_eq!(scroll.attachment_id(), Some(lease));

        present.set(true);
        assert!(text_paints(&frame(&mut runtime, t)));
        let replacement = runtime.tree().element_with_key(&key_lookup).unwrap();
        assert_ne!(replacement, previous);
        assert!(runtime.tree().render_id(replacement).is_some());
        assert_eq!(runtime.tree().global_key_count(), 1);
        assert_eq!(scroll.attachment_id(), Some(lease));
        runtime.tree().verify_invariants().unwrap();
        previous = replacement;
    }
}
