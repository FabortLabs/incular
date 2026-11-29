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
