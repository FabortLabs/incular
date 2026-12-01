//! Mounted ListView lifecycle and geometry from Flutter's viewporting fixtures.
use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, SizedBox, Text, Widget};

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

fn update(runtime: &mut Runtime, widget: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), widget)
        .unwrap();
}

#[test]
fn replacing_the_delegate_changes_the_painted_tile_color() {
    const FIRST: Color = Color::rgba(0, 0, 255, 255);
    const SECOND: Color = Color::rgba(0, 255, 0, 255);
    let list = |color| {
        scene(ListView::builder_unbounded(move |index| {
            Widget::box_(Size::new(500., 220.), color).with_key(index as u64)
        }))
    };
    let paints_color = |paint: &DisplayList, expected| {
        paint.commands().iter().any(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == expected),
        )
    };
    let mut runtime = Runtime::new(list(FIRST)).unwrap();
    assert!(paints_color(&frame(&mut runtime), FIRST));
    update(&mut runtime, list(SECOND));
    let paint = frame(&mut runtime);
    assert!(paints_color(&paint, SECOND));
    assert!(!paints_color(&paint, FIRST));
}

#[test]
fn list_padding_tightly_sizes_the_cross_axis_and_places_the_first_child() {
    let list = ListView::builder_unbounded(|index| {
        Widget::from(
            SizedBox::new()
                .width(500.)
                .height(220.)
                .child(Text::new(index.to_string())),
        )
        .with_key(index as u64)
    })
    .padding(EdgeInsets::from_ltrb(7., 3., 5., 11.));
    let mut runtime = Runtime::new(scene(list)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    assert_eq!(
        tree.element_bounds(tree.element_with_key(&0_u64.into()).unwrap()),
        Some(Rect::from_origin_size(
            Offset::new(7., 3.),
            Size::new(788., 220.)
        ))
    );
}

#[test]
fn an_underfilled_list_has_content_but_no_scroll_range() {
    let controller = ScrollController::new();
    let list = ListView::new(
        (0..3_u64).map(|i| Widget::box_(Size::new(50., 100.), Color::BLACK).with_key(i)),
    )
    .add_automatic_keep_alives(false)
    .controller(controller.clone());
    let mut runtime = Runtime::new(scene(list)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    for index in 0..3_u64 {
        assert_eq!(
            tree.element_bounds(tree.element_with_key(&index.into()).unwrap()),
            Some(Rect::from_origin_size(
                Offset::new(0., index as f32 * 100.),
                Size::new(800., 100.)
            )),
        );
    }
    assert!(tree.element_with_key(&3_u64.into()).is_none());
    assert_eq!(controller.content_extent(), 300.);
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.metrics().min_scroll_extent, 0.);
    assert_eq!(controller.metrics().max_scroll_extent, 0.);
}
