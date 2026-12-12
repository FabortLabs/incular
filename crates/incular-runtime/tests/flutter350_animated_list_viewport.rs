//! AnimatedList viewport options against pinned Flutter 3.50.0.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc, time::Instant};

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{
    AnimatedList, Column, Directionality, ScrollCacheExtent, SizedBox, Widget, internal::Key,
};

fn row(height: f32) -> Widget {
    Widget::box_(Size::new(300., height), Color::WHITE)
}

fn runtime(widget: impl Into<Widget>) -> Runtime {
    Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap()
}

#[test]
fn the_clip_policy_controls_real_viewport_paint() {
    let size = Size::new(200., 180.);
    for (clip, expected) in [(Clip::HardEdge, true), (Clip::None, false)] {
        let mut runtime = runtime(AnimatedList::new(4, |_| row(100.)).clip_behavior(clip));
        let (display, _) = runtime
            .run_frame_at(Constraints::tight(size), Instant::now())
            .unwrap();
        let viewport_clip = display
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushClip { rect } if rect.size == size));
        assert_eq!(viewport_clip, expected, "{clip:?}");
    }
}

#[test]
fn shrink_wrapping_uses_content_height_instead_of_filling_the_parent() {
    let list_key = Key::from("animated list");
    let footer_key = Key::from("after animated list");
    let list = Widget::from(AnimatedList::new(2, |_| row(100.)).shrink_wrap(true))
        .with_key(list_key.clone());
    let footer = Widget::from(SizedBox::new().width(300.).height(10.)).with_key(footer_key.clone());
    let mut runtime = runtime(Column::new([list, footer]));
    runtime
        .run_frame_at(Constraints::tight(Size::new(300., 600.)), Instant::now())
        .unwrap();
    let bounds = |key| {
        runtime
            .tree()
            .element_bounds(runtime.tree().element_with_key(key).unwrap())
            .unwrap()
    };
    assert_eq!(bounds(&list_key).size.height, 200.);
    assert_eq!(bounds(&footer_key).origin.y, 200.);
}

fn cached_rows(cache: Option<ScrollCacheExtent>) -> (BTreeSet<usize>, usize) {
    let observed = Rc::new(RefCell::new(BTreeSet::new()));
    let mut list = AnimatedList::new(100, {
        let observed = observed.clone();
        move |index| {
            observed.borrow_mut().insert(index);
            row(100.)
        }
    });
    if let Some(cache) = cache {
        list = list.scroll_cache_extent(cache);
    }
    let key = Key::from("cached list");
    let mut runtime = runtime(Widget::from(list).with_key(key.clone()));
    runtime
        .run_frame_at(Constraints::tight(Size::new(300., 300.)), Instant::now())
        .unwrap();
    let tree = runtime.tree();
    let list = tree.element_with_key(&key).unwrap();
    (observed.take(), tree.children(list).unwrap().len())
}

#[test]
fn viewport_relative_cache_materializes_more_rows_than_the_inherited_default() {
    let (default, default_count) = cached_rows(None);
    let explicit_default = cached_rows(Some(ScrollCacheExtent::pixels(250.)));
    let (relative, relative_count) = cached_rows(Some(ScrollCacheExtent::viewport(2.)));
    assert_eq!((default.clone(), default_count), explicit_default);
    assert_eq!(default_count, 6, "300 px paint + 250 px cache");
    assert_eq!(relative_count, 9, "300 px paint + two 300 px cache extents");
    assert!(default.contains(&2), "all visible rows are built");
    assert!(relative.is_superset(&default));
    assert!(
        relative.len() > default.len(),
        "the extra cache has a real layout effect"
    );
    assert!(relative.len() < 100, "offscreen items are still lazy");
}

#[test]
fn ambient_padding_is_consumed_only_along_the_list_axis() {
    use incular_config::EdgeInsets;
    use incular_scroll::ScrollController;
    use incular_widgets::{Builder, MediaQuery, MediaQueryData};
    use std::{cell::Cell, time::Duration};

    let controller = ScrollController::new();
    let seen = Rc::new(Cell::new(None));
    let observer = seen.clone();
    let list = AnimatedList::new(3, move |index| {
        let observer = observer.clone();
        Builder::new(move |context| {
            observer.set(Some((
                context.media_query_padding().unwrap(),
                context.media_query_view_padding().unwrap(),
            )));
            row(400.).with_key(Key::Value(500 + index as u64))
        })
    })
    .scroll_controller(controller.clone());
    let media = MediaQueryData {
        safe_insets: EdgeInsets::all(30.),
        view_padding: EdgeInsets::all(40.),
        ..MediaQueryData::default()
    };
    let mut runtime = runtime(MediaQuery::new(media, list));
    let view = Constraints::tight(Size::new(800., 600.));
    let start = Instant::now();
    runtime.run_frame_at(view, start).unwrap();
    let bounds = |runtime: &Runtime, key| {
        let tree = runtime.tree();
        tree.element_bounds(tree.element_with_key(&Key::Value(key)).unwrap())
            .unwrap()
    };
    assert_eq!(bounds(&runtime, 500).origin.y, 30.);
    assert_eq!(bounds(&runtime, 500).origin.x, 0.);
    assert_eq!(controller.max_offset(), 660.);
    assert_eq!(
        seen.get(),
        Some((EdgeInsets::only(30., 0., 30., 0.), EdgeInsets::all(40.)))
    );

    assert!(controller.jump_to(660.));
    runtime
        .run_frame_at(view, start + Duration::from_millis(16))
        .unwrap();
    let last = bounds(&runtime, 502);
    assert_eq!(last.origin.y + last.size.height, 570.);
    assert_eq!(last.origin.x, 0.);
}

#[test]
fn explicit_zero_padding_leaves_the_nearest_media_data_untouched() {
    use incular_config::EdgeInsets;
    use incular_widgets::{Builder, MediaQuery, MediaQueryData};
    use std::cell::Cell;

    let seen = Rc::new(Cell::new(None));
    let observer = seen.clone();
    let key = Key::Value(550);
    let list = AnimatedList::new(1, move |_| {
        let observer = observer.clone();
        Builder::new(move |context| {
            observer.set(context.media_query_padding());
            row(100.).with_key(Key::Value(550))
        })
    })
    .padding(EdgeInsets::ZERO);
    let mut runtime = runtime(MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(30.),
            ..MediaQueryData::default()
        },
        list,
    ));
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), Instant::now())
        .unwrap();
    let tree = runtime.tree();
    let element = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_bounds(element).unwrap().origin.y, 0.);
    assert_eq!(seen.get(), Some(EdgeInsets::all(30.)));
}

#[test]
fn an_empty_zero_area_animated_list_accepts_a_scroll_animation_request() {
    use incular_animation::Curve;
    use incular_scroll::ScrollController;
    use incular_widgets::Center;
    use std::time::Duration;

    let controller = ScrollController::new();
    let key = Key::from("zero animated list");
    let list =
        Widget::from(AnimatedList::new(0, |_| panic_row()).scroll_controller(controller.clone()))
            .with_key(key.clone());
    let mut runtime = runtime(Center::new(list));
    let zero = Constraints::tight(Size::ZERO);
    let start = Instant::now();
    runtime.run_frame_at(zero, start).unwrap();
    let tree = runtime.tree();
    let list = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_bounds(list).unwrap().size, Size::ZERO);
    assert!(controller.has_clients());

    let animate =
        controller.animate_to_completion(0., Duration::from_millis(250), Curve::EaseInBounce);
    runtime
        .run_frame_at(zero, start + Duration::from_millis(250))
        .unwrap();
    assert!(animate.is_complete());
    assert_eq!(controller.offset(), 0.);
}

fn panic_row() -> Widget {
    panic!("an empty animated list cannot build a row")
}

#[test]
fn explicit_animation_builders_control_layout_during_insertion_and_removal() {
    use incular_widgets::AnimatedListController;
    use std::time::Duration;

    let edits = AnimatedListController::new(2);
    let first_item = edits.item_at(0).unwrap().id;
    let list = AnimatedList::animated(2, |i, _| row(100.).with_key(Key::Value(6000 + i as u64)))
        .controller(edits.clone());
    let mut runtime = runtime(list);
    let at = Instant::now();
    let mut frame = |millis| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                at + Duration::from_millis(millis),
            )
            .unwrap();
        let tree = runtime.tree();
        let height = |number| {
            tree.element_with_key(&Key::Value(number))
                .and_then(|index| tree.element_bounds(index))
                .map(|bounds| bounds.size.height)
        };
        (
            height(6000),
            height(6001),
            height(6002),
            height(6003),
            height(6100),
            height(6200 + first_item),
        )
    };

    assert_eq!(frame(0), (Some(100.), Some(100.), None, None, None, None));
    edits.insert(0, at + Duration::from_millis(10));
    assert_eq!(
        frame(10),
        (Some(100.), Some(100.), Some(100.), None, None, None)
    );

    edits.remove_at_with_builder_and_duration(
        2,
        at + Duration::from_millis(20),
        Duration::from_millis(100),
        |_| row(100.).with_key(Key::Value(6100)),
    );
    assert_eq!(
        frame(20),
        (Some(100.), Some(100.), None, None, Some(100.), None)
    );
    assert_eq!(frame(119).4, Some(100.));
    assert_eq!(frame(121).4, None);

    edits.insert_all(0, 2, at + Duration::from_millis(130));
    assert_eq!(
        frame(130),
        (Some(100.), Some(100.), Some(100.), Some(100.), None, None)
    );
    let _ = frame(230); // Give both inserted items elapsed time before reversing.
    edits.remove_all_with_builder_and_duration(
        at + Duration::from_millis(230),
        Duration::from_millis(100),
        |item| row(100.).with_key(Key::Value(6200 + item.id)),
    );
    assert_eq!(frame(231), (None, None, None, None, None, Some(100.)));
    assert_eq!(edits.item_count(), 0);
    assert_eq!(edits.physical_item_count(), 4);
    assert_eq!(frame(530), (None, None, None, None, None, None));
    assert_eq!(edits.physical_item_count(), 0);
}

#[test]
fn remove_all_preserves_the_separate_outgoing_builder_and_duration() {
    use incular_widgets::AnimatedListController;
    use std::{cell::Cell, time::Duration};

    let edits = AnimatedListController::new(2);
    let first = edits.item_at(0).unwrap().id;
    let inserted = Cell::new(None::<u64>);
    let list = AnimatedList::animated(2, |i, _| row(100.).with_key(Key::Value(7000 + i as u64)))
        .controller(edits.clone());
    let mut runtime = runtime(list);
    let at = Instant::now();
    let mut frame = |millis| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                at + Duration::from_millis(millis),
            )
            .unwrap();
        let tree = runtime.tree();
        let has = |key| tree.element_with_key(&Key::Value(key)).is_some();
        let batch_count = usize::from(has(7200 + first))
            + usize::from(inserted.get().is_some_and(|id| has(7200 + id)));
        (has(7000), has(7001), has(7002), has(7100), batch_count)
    };

    assert_eq!(frame(0), (true, true, false, false, 0));
    inserted.set(Some(edits.insert_with_duration(
        0,
        at + Duration::from_millis(10),
        Duration::from_millis(200),
    )));
    assert_eq!(frame(60), (true, true, true, false, 0));
    edits.remove_at_with_builder_and_duration(
        2,
        at + Duration::from_millis(60),
        Duration::from_millis(200),
        |_| row(100.).with_key(Key::Value(7100)),
    );
    assert_eq!(frame(110), (true, true, false, true, 0));
    edits.remove_all_with_builder_and_duration(
        at + Duration::from_millis(110),
        Duration::from_millis(100),
        |item| row(100.).with_key(Key::Value(7200 + item.id)),
    );
    assert_eq!(frame(160), (false, false, false, true, 2));
    assert_eq!(edits.item_count(), 0);
    assert_eq!(edits.physical_item_count(), 3);
    assert_eq!(frame(211), (false, false, false, true, 0));
    assert_eq!(edits.physical_item_count(), 1);
    assert_eq!(frame(261), (false, false, false, false, 0));
    assert_eq!(edits.physical_item_count(), 0);
}

#[test]
fn a_builder_can_choose_a_nonlinear_size_at_mid_animation() {
    use incular_widgets::AnimatedListController;
    use std::time::Duration;

    let edits = AnimatedListController::new(1);
    let list = AnimatedList::animated(1, |index, item| {
        row(100. * item.value * item.value).with_key(Key::Value(8000 + index as u64))
    })
    .controller(edits.clone());
    let mut runtime = runtime(list);
    let now = Instant::now();
    let mut frame = |ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                now + Duration::from_millis(ms),
            )
            .unwrap();
        let tree = runtime.tree();
        tree.element_with_key(&Key::Value(8001))
            .and_then(|element| tree.element_bounds(element))
            .map(|bounds| bounds.size.height)
    };
    assert_eq!(frame(0), None);
    edits.insert_with_duration(
        1,
        now + Duration::from_millis(10),
        Duration::from_millis(200),
    );
    assert_eq!(frame(10), Some(0.));
    assert_eq!(frame(110), Some(25.));
    assert_eq!(frame(210), Some(100.));
}

#[test]
fn a_context_above_the_list_has_no_controller_and_reports_the_lookup_hint() {
    use incular_widgets::Builder;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let mut runtime = runtime(Builder::new(move |context| {
        assert!(AnimatedList::maybe_of(context).is_none());
        let error = catch_unwind(AssertUnwindSafe(|| AnimatedList::of(context)))
            .err()
            .expect("required ancestor lookup must fail");
        let message = error
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| error.downcast_ref::<String>().map(String::as_str))
            .unwrap();
        assert!(message.contains("no AnimatedList ancestor"));
        assert!(message.contains("Builder below the AnimatedList"));
        AnimatedList::new(1, |_| row(100.)).into()
    }));
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), Instant::now())
        .unwrap();
}

#[test]
fn a_nested_builder_mutates_the_nearest_lists_controller() {
    use incular_widgets::{AnimatedListController, Builder};

    let inner = AnimatedListController::new(1);
    let outer = AnimatedListController::new(1);
    let read = Rc::new(RefCell::new(None));
    let nested = AnimatedList::new(1, {
        let read = read.clone();
        move |_| {
            let read = read.clone();
            Builder::new(move |context| {
                assert!(AnimatedList::maybe_of(context).is_some());
                read.replace(Some(AnimatedList::of(context)));
                row(20.)
            })
        }
    })
    .controller(inner.clone());
    let nested: Widget = SizedBox::new().height(100.).child(nested).into();
    let mut runtime =
        runtime(AnimatedList::new(1, move |_| nested.clone()).controller(outer.clone()));
    let at = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), at)
        .unwrap();

    let nearest = read.borrow().as_ref().unwrap().clone();
    nearest.insert(0, at);
    assert_eq!(inner.item_count(), 2);
    assert_eq!(outer.item_count(), 1);
}
