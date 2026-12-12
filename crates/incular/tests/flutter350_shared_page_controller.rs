//! Multiple attached PageViews keep independent positions.
use std::time::Duration;

use incular_animation::Curve;
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Expanded, PageController, PageControllerError, PageReadError, PageView,
    TextDirection, Widget, internal::Key,
};

fn branch(controller: &PageController, slot: u64) -> Widget {
    let pages = (0..3).map(|page| {
        Widget::box_(Size::new(1., 1.), Color::WHITE).with_key(Key::Value(slot + page))
    });
    Widget::from(Expanded::new(
        PageView::new(pages).controller(controller.clone()),
    ))
    .with_key(Key::Value(slot - 1))
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn shared_scene(controller: &PageController, include_first: bool) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Column::new(
            include_first
                .then(|| branch(controller, 10))
                .into_iter()
                .chain([branch(controller, 20)]),
        ),
    )
    .into()
}

#[test]
fn both_page_views_mount_and_ambiguous_page_commands_leave_them_unchanged() {
    let controller = PageController::new();
    let mut runtime = Runtime::new(shared_scene(&controller, true)).unwrap();
    frame(&mut runtime);
    for key in [10, 20] {
        let id = runtime.tree().element_with_key(&Key::Value(key)).unwrap();
        assert_eq!(
            runtime.tree().element_bounds(id).unwrap().size,
            Size::new(800., 300.)
        );
    }
    let positions = controller.positions();
    assert_eq!(positions.len(), 2);
    assert_ne!(positions[0], positions[1]);
    assert_eq!(
        positions
            .iter()
            .map(|position| position.offset())
            .collect::<Vec<_>>(),
        [0., 0.]
    );
    let ambiguity = Err(PageControllerError::MultipleAttachedPageViews);
    assert_eq!(controller.try_jump_to_page(2), ambiguity);
    assert_eq!(
        controller.try_jump_to_page(2).unwrap_err().to_string(),
        "Multiple PageViews are attached to the same PageController."
    );
    assert_eq!(
        controller.try_animate_to_page(2, Duration::from_millis(300), Curve::Ease),
        ambiguity
    );
    assert_eq!(
        controller.try_page(),
        Err(PageReadError::MultipleAttachedPageViews)
    );
    assert_eq!(
        controller.try_page().unwrap_err().to_string(),
        "The page property cannot be read when multiple PageViews are attached to the same PageController."
    );
    assert!(
        controller
            .animate_to_page_async(2, Duration::from_millis(300), Curve::Ease)
            .is_none()
    );
    assert!(!controller.jump_to_page(2));
    assert!(!controller.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
    frame(&mut runtime);
    for key in [10, 20] {
        assert!(runtime.tree().element_with_key(&Key::Value(key)).is_some());
    }
    assert!(runtime.tree().element_with_key(&Key::Value(12)).is_none());
    assert!(runtime.tree().element_with_key(&Key::Value(22)).is_none());
}

#[test]
fn a_surviving_view_keeps_its_position_and_accepts_page_commands() {
    let controller = PageController::new();
    let mut runtime = Runtime::new(shared_scene(&controller, true)).unwrap();
    frame(&mut runtime);
    let positions = controller.positions();
    let first_attachment = positions[0].attachment_id();
    assert!(positions[1].jump_to(800.));
    frame(&mut runtime);
    assert_eq!((positions[0].offset(), positions[1].offset()), (0., 800.));
    let second_page = runtime.tree().element_with_key(&Key::Value(21)).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, shared_scene(&controller, false))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(controller.positions(), [positions[1].clone()]);
    assert_eq!(
        runtime.tree().element_with_key(&Key::Value(21)),
        Some(second_page)
    );
    assert_eq!(controller.try_page(), Ok(Some(1.)));
    assert_eq!(controller.try_jump_to_page(2), Ok(true));
    frame(&mut runtime);
    assert_eq!(controller.try_page(), Ok(Some(2.)));
    assert!(runtime.tree().element_with_key(&Key::Value(22)).is_some());
    assert!(!positions[0].has_clients());
    runtime
        .schedule_update(root, shared_scene(&controller, true))
        .unwrap();
    frame(&mut runtime);
    let restored = controller.positions();
    assert_eq!(restored.len(), 2);
    assert_eq!(restored[0], positions[1]);
    assert_eq!((restored[0].offset(), restored[1].offset()), (1600., 0.));
    assert_ne!(restored[1].attachment_id(), first_attachment);
}
