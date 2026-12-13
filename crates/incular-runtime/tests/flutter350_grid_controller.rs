use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{Directionality, GridView, Widget, internal::Key};

#[test]
fn grid_controller_preserves_the_mounted_position_when_the_column_count_changes() {
    let controller = ScrollController::new().with_initial_scroll_offset(209.);
    let key = |index| Key::from(format!("grid cell {index}").as_str());
    let grid = |columns| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            GridView::count(
                columns,
                (0..50).map(|index| {
                    Widget::box_(Size::new(10., 10.), Color::BLACK).with_key(key(index))
                }),
            )
            .controller(controller.clone()),
        ))
    };
    let mut runtime = Runtime::new(grid(4)).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    let cell = |runtime: &Runtime, n| {
        let tree = runtime.tree();
        tree.element_bounds(tree.element_with_key(&key(n)).unwrap())
            .unwrap()
    };
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 209.);
    let mounted = controller.attachment_id().unwrap();
    assert_eq!(cell(&runtime, 4).origin, Offset::new(0., -9.));

    assert!(controller.jump_to(105.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 105.);
    assert_eq!(cell(&runtime, 4).origin, Offset::new(0., 95.));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, grid(2)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(controller.offset(), 105.);
    assert_eq!(controller.attachment_id(), Some(mounted));
    assert_eq!(cell(&runtime, 2).origin, Offset::new(0., 295.));
}
