//! Exact ShowOnScreen geometry through nested non-sliver box viewports.

use std::time::Duration;

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Column, Directionality, Row, ScrollController, Scrollable, ShowOnScreen,
    SingleChildScrollView, SizedBox, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
}

fn centered(width: f32, height: f32, child: impl Into<Widget>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().width(width).height(height).child(child)),
    )
    .into()
}

fn reveal(runtime: &Runtime, index: u64, options: ShowOnScreen) -> usize {
    let tree = runtime.tree();
    let target = tree
        .element_with_key(&index.into())
        .expect("SingleChildScrollView retains each tile");
    Scrollable::show_on_screen(tree, target, options)
}

#[test]
fn orthogonal_box_viewports_reveal_each_direction_and_animate_together() {
    let x = ScrollController::new().with_initial_scroll_offset(400.);
    let y = ScrollController::new().with_initial_scroll_offset(400.);
    let grid =
        Column::new((0u64..10).map(|row| {
            Row::new((0u64..10).map(move |column| {
                Widget::from(SizedBox::square(100.)).with_key(row * 10 + column)
            }))
        }));
    let inner = SingleChildScrollView::new(grid)
        .scroll_direction(Axis::Horizontal)
        .controller(x.clone());
    let outer = SingleChildScrollView::new(inner).controller(y.clone());
    let mut runtime = Runtime::new(centered(200., 200., outer)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    for (tile, expected_x, expected_y) in [
        (44, 400., 400.),
        (34, 400., 300.),
        (64, 400., 500.),
        (43, 300., 400.),
        (46, 500., 400.),
        (33, 300., 300.),
        (63, 300., 500.),
        (36, 500., 300.),
        (66, 500., 500.),
    ] {
        assert_eq!((x.offset(), y.offset()), (400., 400.));
        let moved = reveal(&runtime, tile, ShowOnScreen::new());
        assert_eq!(
            moved,
            usize::from(expected_x != 400.) + usize::from(expected_y != 400.)
        );
        frame(&mut runtime, Instant::now());
        assert_eq!(
            (x.offset(), y.offset()),
            (expected_x, expected_y),
            "tile {tile}"
        );
        let _ = x.jump_to(400.);
        let _ = y.jump_to(400.);
        frame(&mut runtime, Instant::now());
    }

    let started = Instant::now();
    assert_eq!(
        reveal(
            &runtime,
            66,
            ShowOnScreen::new().duration(Duration::from_secs(2))
        ),
        2
    );
    frame(&mut runtime, started);
    frame(&mut runtime, started + Duration::from_secs(1));
    assert!((400.0..500.0).contains(&x.offset()) && x.offset() > 400.);
    assert!((400.0..500.0).contains(&y.offset()) && y.offset() > 400.);
    frame(&mut runtime, started + Duration::from_millis(2100));
    assert_eq!((x.offset(), y.offset()), (500., 500.));
}

#[test]
fn nested_vertical_box_viewports_project_the_already_revealed_inner_target() {
    for (tile, start_inner, start_outer, end_inner, end_outer) in [
        (0, 0., 0., 0., 100.),
        (5, 0., 0., 400., 200.),
        (2, 200., 200., 200., 200.),
        (5, 200., 200., 400., 200.),
        (1, 0., 100., 0., 200.),
    ] {
        let inner = ScrollController::new().with_initial_scroll_offset(start_inner);
        let outer = ScrollController::new().with_initial_scroll_offset(start_outer);
        let tiles =
            Column::new((0u64..10).map(|index| {
                Widget::from(SizedBox::new().height(100.).width(300.)).with_key(index)
            }));
        let inner_view = SingleChildScrollView::new(tiles).controller(inner.clone());
        let contents = Column::new([
            Widget::from(SizedBox::new().height(200.)),
            Widget::from(SizedBox::new().width(300.).height(200.).child(inner_view)),
            Widget::from(SizedBox::new().height(200.)),
        ]);
        let view = SingleChildScrollView::new(contents).controller(outer.clone());
        let mut runtime = Runtime::new(centered(300., 200., view)).unwrap();
        frame(&mut runtime, Instant::now());
        assert_eq!((inner.offset(), outer.offset()), (start_inner, start_outer));
        let moved = reveal(&runtime, tile, ShowOnScreen::new());
        assert_eq!(
            moved,
            usize::from(start_inner != end_inner) + usize::from(start_outer != end_outer)
        );
        frame(&mut runtime, Instant::now());
        assert_eq!(
            (inner.offset(), outer.offset()),
            (end_inner, end_outer),
            "tile {tile}, initial {start_inner}/{start_outer}"
        );
    }
}
