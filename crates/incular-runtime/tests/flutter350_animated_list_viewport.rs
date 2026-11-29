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

    let animate = controller.animate_to_completion(0., Duration::from_millis(250), Curve::EaseInBounce);
    runtime
        .run_frame_at(zero, start + Duration::from_millis(250))
        .unwrap();
    assert!(animate.is_complete());
    assert_eq!(controller.offset(), 0.);
}

fn panic_row() -> Widget {
    panic!("an empty animated list cannot build a row")
}
