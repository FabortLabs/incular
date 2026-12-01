//! Pinned ListView relayout scenarios: real bounds, visibility and scroll extents.
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, Text, Widget};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LAST: Color = Color::rgba(25, 171, 183, 255);

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn bounds(runtime: &Runtime, key: u64) -> Option<Rect> {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&key.into())?)
}

fn list(controller: &ScrollController, rows: &[(u64, f32)]) -> Widget {
    scene(
        ListView::new(rows.iter().map(|&(key, height)| {
            Widget::box_(
                Size::new(50., height),
                if key == 3 { LAST } else { Color::WHITE },
            )
            .with_key(key)
        }))
        .controller(controller.clone()),
    )
}

fn update(runtime: &mut Runtime, widget: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), widget)
        .unwrap();
}

fn frame(runtime: &mut Runtime) -> incular_rendering::DisplayList {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap().0
}

#[test]
fn nested_shrink_wrapped_lists_lay_out_all_six_text_children() {
    let inner = |group: u64| {
        Widget::from(
            ListView::new((0_u64..3).map(|row| {
                let id = group * 3 + row;
                Widget::from(Text::new(format!("{}", id + 1))).with_key(id)
            }))
            .shrink_wrap(true),
        )
        .with_key(100 + group)
    };
    let mut runtime =
        Runtime::new(scene(ListView::new([inner(0), inner(1)]).shrink_wrap(true))).unwrap();
    frame(&mut runtime);
    let first = bounds(&runtime, 100).unwrap();
    let second = bounds(&runtime, 101).unwrap();
    assert!(first.size.height > 0. && second.size.height > 0.);
    assert!((first.origin.y + first.size.height - second.origin.y).abs() < 0.001);
    for index in 0..6 {
        assert!(bounds(&runtime, index).unwrap().size.height > 0.);
    }
}

#[test]
fn appending_to_an_underfilled_list_places_the_new_child_in_view() {
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(list(&controller, &[(1, 100.)])).unwrap();
    frame(&mut runtime);
    assert!(bounds(&runtime, 2).is_none());
    update(&mut runtime, list(&controller, &[(1, 100.), (2, 200.)]));
    frame(&mut runtime);
    assert_eq!(
        bounds(&runtime, 2),
        Some(Rect::from_origin_size(
            Offset::new(0., 100.),
            Size::new(800., 200.)
        ))
    );
}

#[test]
fn underfilled_content_extent_tracks_append_and_clear_without_remounting() {
    let controller = ScrollController::new();
    let original = list(&controller, &[(1, 100.)]);
    let mut runtime = Runtime::new(original).unwrap();
    frame(&mut runtime);
    let attached = controller.attachment_id().unwrap();
    assert_eq!(controller.content_extent(), 100.);

    for (rows, extent) in [(&[(1, 100.), (2, 200.)][..], 300.), (&[][..], 0.)] {
        update(&mut runtime, list(&controller, rows));
        frame(&mut runtime);
        assert_eq!(controller.content_extent(), extent);
        assert_eq!(controller.attachment_id(), Some(attached));
    }
}

#[test]
fn removing_overflowing_rows_removes_their_rendered_elements() {
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(list(&controller, &[(1, 300.), (2, 400.)])).unwrap();
    frame(&mut runtime);
    assert!(bounds(&runtime, 1).is_some() && bounds(&runtime, 2).is_some());
    update(&mut runtime, list(&controller, &[(1, 300.)]));
    frame(&mut runtime);
    assert!(bounds(&runtime, 1).is_some() && bounds(&runtime, 2).is_none());
    update(&mut runtime, list(&controller, &[]));
    frame(&mut runtime);
    assert!(bounds(&runtime, 1).is_none() && bounds(&runtime, 2).is_none());
}

#[test]
fn appending_after_existing_overflow_does_not_paint_the_trailing_child() {
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(list(&controller, &[(1, 300.), (2, 400.)])).unwrap();
    frame(&mut runtime);
    let before = [1, 2].map(|id| bounds(&runtime, id));
    assert!(before.into_iter().all(|rect| rect.is_some()));
    update(
        &mut runtime,
        list(&controller, &[(1, 300.), (2, 400.), (3, 100.)]),
    );
    let paint = frame(&mut runtime);
    assert_eq!([1, 2].map(|id| bounds(&runtime, id)), before);
    assert!(
        !paint.commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color, .. } if *color == LAST)
        })
    );
}

#[test]
fn adding_overflow_to_an_underfilled_list_updates_its_position_limit() {
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(list(&controller, &[(1, 100.)])).unwrap();
    frame(&mut runtime);
    let attached = controller.attachment_id().unwrap();
    assert_eq!(controller.metrics().max_scroll_extent, 0.);
    update(
        &mut runtime,
        list(&controller, &[(1, 100.), (2, 200.), (3, 400.)]),
    );
    frame(&mut runtime);
    assert_eq!(controller.metrics().max_scroll_extent, 100.);
    assert_eq!(controller.attachment_id(), Some(attached));
}
