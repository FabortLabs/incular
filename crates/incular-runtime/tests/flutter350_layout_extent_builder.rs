use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ListView, ScrollController, SizedBox, Sliver,
    SliverLayoutDimensions, SliverToBoxAdapter, SliverVariedExtentList, TextDirection, Widget,
};

fn frame(runtime: &mut Runtime, width: f32, height: f32) {
    runtime
        .run_frame(Constraints::tight(Size::new(width, height)))
        .unwrap();
}

fn bounds(runtime: &Runtime, key: &str) -> Option<Rect> {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&key.into())?)
}

fn visible(runtime: &Runtime, key: &str) -> bool {
    bounds(runtime, key)
        .is_some_and(|rect| rect.origin.y < 600. && rect.origin.y + rect.size.height > 0.)
}

#[test]
fn layout_extent_builder_never_queries_an_index_past_the_item_count() {
    let extents = [10., 20., 30., 40., 50.];
    let seen = Rc::new(RefCell::new(Vec::new()));
    let list = ListView::builder(extents.len(), move |index| {
        Widget::from(SizedBox::new().height(extents[index]))
            .with_key(format!("Item {index}").as_str())
    })
    .item_extent_builder_with_dimensions({
        let seen = seen.clone();
        move |index, dimensions| {
            seen.borrow_mut().push((index, dimensions));
            Some(extents[index])
        }
    });
    assert!(
        seen.borrow().is_empty(),
        "the callback needs actual laid-out dimensions"
    );
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    assert!(seen.borrow().is_empty());
    frame(&mut runtime, 800., 600.);
    assert!(visible(&runtime, "Item 0") && visible(&runtime, "Item 4"));
    assert!(bounds(&runtime, "Item 5").is_none());
    for (index, extent) in extents.into_iter().enumerate() {
        assert_eq!(
            bounds(&runtime, &format!("Item {index}"))
                .unwrap()
                .size
                .height,
            extent
        );
    }
    assert_eq!(
        seen.borrow().as_slice(),
        &(0..5)
            .map(|index| (
                index,
                SliverLayoutDimensions {
                    scroll_offset: 0.,
                    preceding_scroll_extent: 0.,
                    viewport_main_axis_extent: 600.,
                    cross_axis_extent: 800.,
                },
            ))
            .collect::<Vec<_>>(),
    );
    frame(&mut runtime, 800., 600.);
    assert_eq!(
        seen.borrow().len(),
        5,
        "an unchanged layout cannot re-query extents"
    );
}

#[test]
fn separated_live_extents_use_the_interleaved_child_indices() {
    let controller = ScrollController::new();
    let list = ListView::separated(
        10,
        |index| {
            Widget::from(SizedBox::new().height(100.)).with_key(format!("Item {index}").as_str())
        },
        |index| {
            Widget::from(SizedBox::new().height(10.))
                .with_key(format!("Separator {index}").as_str())
        },
    )
    .controller(controller.clone())
    .item_extent_builder_with_dimensions(|index, _| Some(if index % 2 == 0 { 100. } else { 10. }));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap();
    frame(&mut runtime, 800., 600.);
    assert!(visible(&runtime, "Item 0"));
    assert!(visible(&runtime, "Separator 0"));
    assert!(visible(&runtime, "Item 5"));
    assert!(!visible(&runtime, "Item 6"));
    assert_eq!(bounds(&runtime, "Separator 0").unwrap().origin.y, 100.);
    assert_eq!(bounds(&runtime, "Item 5").unwrap().origin.y, 550.);
    assert!(controller.jump_to(200.));
    frame(&mut runtime, 800., 600.);
    assert!(!visible(&runtime, "Item 0"));
    assert!(visible(&runtime, "Item 1"));
}

#[test]
fn a_varied_sliver_recomputes_constrained_rows_when_dimensions_change() {
    let controller = ScrollController::new();
    let links = Rc::new(RefCell::new(Vec::new()));
    let build = |header| -> Widget {
        let varied = SliverVariedExtentList::with_layout_dimensions(
            30,
            {
                let links = links.clone();
                move |index, dimensions| {
                    if index == 0 {
                        links.borrow_mut().push(dimensions);
                    }
                    Some(
                        dimensions.cross_axis_extent / 10.
                            + dimensions.scroll_offset / 4.
                            + dimensions.preceding_scroll_extent / 10.,
                    )
                }
            },
            |index| {
                Widget::from(SizedBox::new().height(1.)).with_key(format!("row {index}").as_str())
            },
        );
        let slivers: Vec<Box<dyn Sliver>> = vec![
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(header))),
            Box::new(varied),
        ];
        let scroll = CustomScrollView::new(slivers).controller(controller.clone());
        Directionality::new(TextDirection::Ltr, scroll).into()
    };
    let mut runtime = Runtime::new(build(50.)).unwrap();
    frame(&mut runtime, 200., 120.);
    assert_eq!(
        bounds(&runtime, "row 1"),
        Some(Rect::from_origin_size(
            Offset::new(0., 75.),
            Size::new(200., 25.)
        ))
    );
    assert!(controller.jump_to(100.));
    frame(&mut runtime, 200., 120.);
    assert_eq!(
        bounds(&runtime, "row 1"),
        Some(Rect::from_origin_size(
            Offset::new(0., -12.5),
            Size::new(200., 37.5)
        ))
    );
    frame(&mut runtime, 300., 180.);
    assert_eq!(
        bounds(&runtime, "row 1"),
        Some(Rect::from_origin_size(
            Offset::new(0., -2.5),
            Size::new(300., 47.5)
        ))
    );
    assert_eq!(
        links.borrow().as_slice(),
        &[
            SliverLayoutDimensions {
                scroll_offset: 0.,
                preceding_scroll_extent: 50.,
                viewport_main_axis_extent: 120.,
                cross_axis_extent: 200.
            },
            SliverLayoutDimensions {
                scroll_offset: 50.,
                preceding_scroll_extent: 50.,
                viewport_main_axis_extent: 120.,
                cross_axis_extent: 200.
            },
            SliverLayoutDimensions {
                scroll_offset: 50.,
                preceding_scroll_extent: 50.,
                viewport_main_axis_extent: 180.,
                cross_axis_extent: 300.
            },
        ],
    );

    links.borrow_mut().clear();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(80.)).unwrap();
    frame(&mut runtime, 300., 180.);
    assert_eq!(
        bounds(&runtime, "row 1"),
        Some(Rect::from_origin_size(
            Offset::new(0., 23.),
            Size::new(300., 43.)
        )),
    );
    assert_eq!(
        links.borrow().as_slice(),
        &[SliverLayoutDimensions {
            scroll_offset: 20.,
            preceding_scroll_extent: 80.,
            viewport_main_axis_extent: 180.,
            cross_axis_extent: 300.,
        }]
    );
}

#[test]
fn returning_no_extent_does_not_build_widgets_after_the_logical_end() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let list = ListView::builder(10, {
        let seen = seen.clone();
        move |index| {
            seen.borrow_mut().push(index);
            SizedBox::shrink()
        }
    })
    .item_extent_builder_with_dimensions(|index, _| (index < 3).then_some(40.));
    let mut runtime = Runtime::new(list.into()).unwrap();
    frame(&mut runtime, 800., 600.);
    assert_eq!(seen.borrow().as_slice(), &[0, 1, 2]);
}

#[test]
fn dimensioned_extents_do_not_query_a_million_rows_to_fill_the_first_window() {
    use std::cell::Cell;

    let invocations = Rc::new(Cell::new(0));
    let builds = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let list = ListView::builder(1_000_000, {
        let builds = builds.clone();
        move |index| {
            builds.borrow_mut().push(index);
            Widget::from(SizedBox::shrink()).with_key(index as u64)
        }
    })
    .controller(controller.clone())
    .item_extent_builder_with_dimensions({
        let invocations = invocations.clone();
        move |_, _| {
            invocations.set(invocations.get() + 1);
            Some(100.)
        }
    });
    let mut runtime = Runtime::new(list.into()).unwrap();
    frame(&mut runtime, 800., 600.);
    assert_eq!(
        invocations.get(),
        9,
        "query only extents through the initial cache"
    );
    assert_eq!(builds.borrow().as_slice(), &(0..9).collect::<Vec<_>>());

    builds.borrow_mut().clear();
    invocations.set(0);
    assert!(controller.jump_to(10_000.));
    frame(&mut runtime, 800., 600.);
    assert_eq!(
        invocations.get(),
        109,
        "a new scroll input recomputes only the required prefix"
    );
    assert_eq!(builds.borrow().as_slice(), &(97..109).collect::<Vec<_>>());
    let first_visible = |runtime: &Runtime, index: u64| {
        let tree = runtime.tree();
        let first = tree.element_with_key(&index.into()).unwrap();
        let next = tree.element_with_key(&(index + 6).into()).unwrap();
        assert_eq!(tree.element_bounds(first).unwrap().origin.y, 0.);
        assert_eq!(tree.element_bounds(next).unwrap().origin.y, 600.);
    };
    first_visible(&runtime, 100);
    for (offset, widgets) in [(5000., 47..59), (4700., 44..47), (5300., 56..62)] {
        builds.borrow_mut().clear();
        assert!(controller.jump_to(offset));
        frame(&mut runtime, 800., 600.);
        assert_eq!(builds.borrow().as_slice(), &widgets.collect::<Vec<_>>());
        first_visible(&runtime, (offset / 100.) as u64);
    }
}

#[test]
fn nonempty_varied_extent_lists_request_a_clip_even_below_the_paint_boundary() {
    use incular_config::Clip;
    use incular_core::Color;
    use incular_rendering::PaintCommand;

    let view = Size::new(800., 600.);
    let rect = Rect::from_origin_size(Offset::ZERO, view);
    for clip in [Clip::HardEdge, Clip::None] {
        for extents in [
            &[][..],
            &[100., 200., 250.],
            &[100., 200., 300.],
            &[100., 200., 350.],
            &[0., 0.],
        ] {
            let varied = SliverVariedExtentList::with_layout_dimensions(
                extents.len(),
                move |index, _| extents.get(index).copied(),
                move |index| Widget::box_(Size::new(view.width, extents[index]), Color::WHITE),
            );
            let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(varied)];
            let scroll = CustomScrollView::new(slivers).clip_behavior(clip);
            let mut runtime =
                Runtime::new(Directionality::new(TextDirection::Ltr, scroll).into()).unwrap();
            let (paint, _) = runtime.run_frame(Constraints::tight(view)).unwrap();
            let paints_clip = paint.commands().iter().any(|command| {
                matches!(command, PaintCommand::PushClip { rect: bounds } if *bounds == rect)
            });
            assert_eq!(
                paints_clip,
                !extents.is_empty() && clip == Clip::HardEdge,
                "{clip:?}, extents={extents:?}",
            );
        }
    }
}
