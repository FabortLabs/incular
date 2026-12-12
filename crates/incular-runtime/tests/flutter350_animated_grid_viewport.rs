//! Geometry and viewport policy of AnimatedGrid in pinned Flutter 3.50.0.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_animation::Curve;
use incular_config::{Clip, Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    AnimatedGrid, Builder, Directionality, MediaQuery, MediaQueryData, PrimaryScrollController,
    ScrollCacheExtent, SliverGridDelegate, Widget, internal::Key,
};

fn runtime(widget: impl Into<Widget>) -> Runtime {
    Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap()
}

fn tiles() -> SliverGridDelegate {
    SliverGridDelegate::fixed_cross_axis_count(2)
}

fn tile(index: usize) -> Widget {
    Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(Key::Value(index as u64))
}

fn bounds(runtime: &Runtime, index: usize) -> Rect {
    let tree = runtime.tree();
    let element = tree.element_with_key(&Key::Value(index as u64)).unwrap();
    tree.element_bounds(element).unwrap()
}

#[test]
fn default_and_explicit_clip_affect_the_actual_grid_viewport() {
    let size = Size::new(200., 180.);
    for (clip, expected) in [
        (None, true),
        (Some(Clip::HardEdge), true),
        (Some(Clip::None), false),
    ] {
        let mut grid = AnimatedGrid::new(6, tiles(), tile);
        if let Some(clip) = clip {
            grid = grid.clip_behavior(clip);
        }
        let mut runtime = runtime(grid);
        let (display, _) = runtime.run_frame(Constraints::tight(size)).unwrap();
        assert_eq!(
            display.commands().iter().any(
                |command| matches!(command, PaintCommand::PushClip { rect } if rect.size == size)
            ),
            expected,
            "{clip:?}",
        );
    }
}

fn cached_tiles(cache: Option<ScrollCacheExtent>) -> BTreeSet<usize> {
    let seen = Rc::new(RefCell::new(BTreeSet::new()));
    let mut grid = AnimatedGrid::new(100, tiles().main_axis_extent(100.), {
        let seen = seen.clone();
        move |index| {
            seen.borrow_mut().insert(index);
            tile(index)
        }
    });
    if let Some(cache) = cache {
        grid = grid.scroll_cache_extent(cache);
    }
    runtime(grid)
        .run_frame(Constraints::tight(Size::new(200., 300.)))
        .unwrap();
    seen.take()
}

#[test]
fn typed_viewport_cache_reaches_more_tiles_than_the_unset_default() {
    let default = cached_tiles(None);
    assert_eq!(default, cached_tiles(Some(ScrollCacheExtent::pixels(250.))));
    assert_eq!(default, (0..12).collect());
    assert_eq!(
        cached_tiles(Some(ScrollCacheExtent::viewport(2.))),
        (0..18).collect(),
    );
}

#[test]
fn automatic_padding_applies_only_along_the_scroll_axis() {
    let size = Size::new(800., 600.);
    let controller = ScrollController::new();
    let child_padding = Rc::new(Cell::new(None));
    let grid = AnimatedGrid::new(6, tiles(), {
        let padding = child_padding.clone();
        move |index| {
            let padding = padding.clone();
            Builder::new(move |context| {
                padding.set(context.media_query_padding());
                tile(index)
            })
        }
    })
    .scroll_controller(controller.clone());
    let mut runtime = runtime(MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(30.),
            ..MediaQueryData::default()
        },
        grid,
    ));
    let view = Constraints::tight(size);
    let start = Instant::now();
    runtime.run_frame_at(view, start).unwrap();
    assert_eq!(bounds(&runtime, 0).origin, Offset::new(0., 30.));
    assert_eq!(controller.max_offset(), 660.);
    assert!(controller.jump_to(660.));
    runtime
        .run_frame_at(view, start + Duration::from_millis(16))
        .unwrap();
    let last = bounds(&runtime, 5);
    assert_eq!(last.origin.x + last.size.width, 800.);
    assert_eq!(last.origin.y + last.size.height, 570.);
    assert_eq!(
        child_padding.get(),
        Some(EdgeInsets::only(30., 0., 30., 0.))
    );
}

#[test]
fn the_external_controller_can_animate_an_empty_zero_area_grid() {
    let controller = ScrollController::new();
    let grid =
        Widget::from(AnimatedGrid::new(0, tiles(), tile).scroll_controller(controller.clone()))
            .with_key(Key::Value(9000));
    let mut runtime = runtime(grid);
    let view = Constraints::tight(Size::ZERO);
    let t = Instant::now();
    runtime.run_frame_at(view, t).unwrap();
    assert_eq!(bounds(&runtime, 9000).size, Size::ZERO);
    assert!(controller.has_clients());
    let completion =
        controller.animate_to_completion(0., Duration::from_millis(250), Curve::EaseIn);
    runtime
        .run_frame_at(view, t + Duration::from_millis(250))
        .unwrap();
    assert!(completion.is_complete());
    assert_eq!(controller.offset(), 0.);
    assert_eq!(bounds(&runtime, 9000).size, Size::ZERO);
}

#[test]
fn explicit_padding_leaves_the_child_media_padding_inherited() {
    let child_padding = Rc::new(Cell::new(None));
    let grid = AnimatedGrid::new(2, tiles(), {
        let padding = child_padding.clone();
        move |index| {
            let padding = padding.clone();
            Builder::new(move |context| {
                padding.set(context.media_query_padding());
                tile(index)
            })
        }
    })
    .padding(EdgeInsets::only(5., 12., 7., 8.));
    let mut runtime = runtime(MediaQuery::new(
        MediaQueryData {
            safe_insets: EdgeInsets::all(30.),
            ..MediaQueryData::default()
        },
        grid,
    ));
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(bounds(&runtime, 0).origin, Offset::new(5., 12.));
    assert_eq!(bounds(&runtime, 0).size.width, 394.);
    assert_eq!(child_padding.get(), Some(EdgeInsets::all(30.)));
}

#[test]
fn a_grid_can_opt_into_or_out_of_the_primary_scroll_controller() {
    for primary in [true, false] {
        let controller = ScrollController::new();
        let grid = AnimatedGrid::new(6, tiles(), tile).primary(primary);
        let mut mounted = runtime(PrimaryScrollController::new(controller.clone(), grid));
        mounted
            .run_frame(Constraints::tight(Size::new(200., 180.)))
            .unwrap();
        assert_eq!(controller.has_clients(), primary);
    }
}

#[test]
fn state_lookup_reports_a_missing_ancestor_and_resolves_the_nearest_mounted_grid() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let outer = incular_widgets::AnimatedGridController::new(1);
    let inner = incular_widgets::AnimatedGridController::new(1);
    let nearest = Rc::new(RefCell::new(None));
    let inner_grid = AnimatedGrid::new(1, tiles(), {
        let nearest = nearest.clone();
        move |index| {
            let nearest = nearest.clone();
            Builder::new(move |context| {
                assert!(AnimatedGrid::maybe_of(context).is_some());
                nearest.replace(Some(AnimatedGrid::of(context)));
                tile(index)
            })
        }
    })
    .controller(inner.clone());
    let grid = AnimatedGrid::new(1, tiles(), move |_| inner_grid.clone()).controller(outer.clone());
    let mut runtime = runtime(Builder::new(move |context| {
        assert!(AnimatedGrid::maybe_of(context).is_none());
        let problem = catch_unwind(AssertUnwindSafe(|| AnimatedGrid::of(context)))
            .err()
            .unwrap();
        let message = problem
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| problem.downcast_ref::<String>().map(String::as_str))
            .unwrap();
        assert!(message.contains("no AnimatedGrid ancestor"));
        assert!(message.contains("Builder below the AnimatedGrid"));
        grid.clone().into()
    }));
    let at = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), at)
        .unwrap();
    nearest.borrow().as_ref().unwrap().insert(0, at);
    assert_eq!(outer.item_count(), 1);
    assert_eq!(inner.item_count(), 2);
}
