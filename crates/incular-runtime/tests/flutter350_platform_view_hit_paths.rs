use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    HitTestBehavior, MetaData, PlatformViewController, PlatformViewHitTestBehavior,
    PlatformViewSurface, SizedBox, Stack, Widget,
};

const POINT: Offset = Offset::new(1., 1.);

fn runtime(root: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    runtime
}

fn native(behavior: PlatformViewHitTestBehavior) -> Widget {
    PlatformViewSurface::new(PlatformViewController::new(
        "view",
        vec![],
        TextDirection::Ltr,
    ))
    .hit_test_behavior(behavior)
    .into()
}

fn ordinary() -> Widget {
    MetaData::new("ordinary")
        .behavior(HitTestBehavior::Translucent)
        .child(SizedBox::expand())
        .into()
}

#[test]
fn an_empty_hit_path_contains_no_platform_view() {
    let runtime = runtime(native(PlatformViewHitTestBehavior::Opaque));
    assert!(!runtime.hit_test_contains_platform_view(Offset::new(101., 1.)));
}

#[test]
fn an_ordinary_hit_path_contains_no_platform_view() {
    let runtime = runtime(ordinary());
    assert_eq!(runtime.tree().hit_test_meta_data(POINT).len(), 1);
    assert!(!runtime.hit_test_contains_platform_view(POINT));
}

fn both_targets(front_is_native: bool) {
    let embedded = native(PlatformViewHitTestBehavior::Translucent);
    let paint_order = if front_is_native {
        [ordinary(), embedded]
    } else {
        [embedded, ordinary()]
    };
    let mut runtime = runtime(Stack::new(paint_order));
    let _ = runtime.take_platform_view_commands();
    let path = runtime.tree().hit_test_meta_data(POINT);
    assert_eq!(path.len(), 2);
    assert_eq!(path[0].is::<&str>(), !front_is_native);
    assert_eq!(path[1].is::<&str>(), front_is_native);
    assert!(runtime.hit_test_contains_platform_view(POINT));
    assert!(runtime.take_platform_view_commands().is_empty());
}

#[test]
fn a_platform_surface_behind_an_ordinary_translucent_hit_is_found() {
    both_targets(false);
}

#[test]
fn a_platform_surface_in_front_of_an_ordinary_hit_is_found() {
    both_targets(true);
}

#[test]
fn a_transparent_platform_surface_does_not_accept_the_gesture() {
    let runtime = runtime(Stack::new([
        ordinary(),
        native(PlatformViewHitTestBehavior::Transparent),
    ]));
    assert!(!runtime.hit_test_contains_platform_view(POINT));
}

#[test]
fn mounted_platform_view_policy_reconciles_stationary_hover_without_forwarding_a_new_sample() {
    use incular_core::{InputEvent, PointerDeviceKind, PointerPhase, PointerSampleMetadata};
    use incular_platform::PlatformViewCommand;
    use incular_widgets::{Center, MouseCursor, MouseRegion};
    use std::{cell::RefCell, rc::Rc};

    let logs = Rc::new(RefCell::new(Vec::new()));
    let controller = PlatformViewController::new("view", Vec::new(), TextDirection::Ltr);
    let scene = |behavior| -> Widget {
        let region = |child: Widget, enter, exit, cursor| {
            MouseRegion::new(child)
                .cursor(cursor)
                .on_enter({
                    let logs = logs.clone();
                    move |_| logs.borrow_mut().push(enter)
                })
                .on_exit({
                    let logs = logs.clone();
                    move |_| logs.borrow_mut().push(exit)
                })
        };
        let middle: Widget = region(
            SizedBox::expand().into(),
            "enter2",
            "exit2",
            MouseCursor::Text,
        )
        .into();
        let platform = PlatformViewSurface::new(controller.clone()).hit_test_behavior(behavior);
        Center::new(
            SizedBox::square(600.).child(region(
                Stack::new([
                    Center::new(SizedBox::square(400.).child(middle)).into(),
                    Widget::from(Center::new(SizedBox::square(200.).child(platform))),
                ])
                .into(),
                "enter1",
                "exit1",
                MouseCursor::NotAllowed,
            )),
        )
        .into()
    };
    let constraints = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(PlatformViewHitTestBehavior::Opaque)).unwrap();
    runtime.run_frame(constraints).unwrap();
    let _ = runtime.take_platform_view_commands();
    let hover = |runtime: &mut Runtime, point| {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 0,
            device: 0,
            kind: PointerDeviceKind::Mouse,
            buttons: 0,
            button: None,
            sample: PointerSampleMetadata::default(),
            phase: PointerPhase::Move,
            position: point,
        });
    };
    let update = |runtime: &mut Runtime, behavior| {
        runtime
            .schedule_update(runtime.tree().root().unwrap(), scene(behavior))
            .unwrap();
        runtime.run_frame(constraints).unwrap();
        assert!(runtime.take_platform_view_commands().is_empty());
    };
    let expect_native_hover = |runtime: &mut Runtime, x, y| {
        let commands = runtime.take_platform_view_commands();
        assert!(
            matches!(
                commands.as_slice(),
                [PlatformViewCommand::Pointer { id, event }]
                    if *id == controller.id() && event.phase == PointerPhase::Move
                    && event.local_position == Offset::new(x, y)
            ),
            "{commands:?}"
        );
    };

    hover(&mut runtime, Offset::new(400., 300.));
    assert_eq!(logs.take(), ["enter1"]);
    expect_native_hover(&mut runtime, 100., 100.);
    update(&mut runtime, PlatformViewHitTestBehavior::Opaque);
    assert!(logs.borrow().is_empty());

    update(&mut runtime, PlatformViewHitTestBehavior::Translucent);
    assert_eq!(logs.take(), ["enter2"]);
    hover(&mut runtime, Offset::new(401., 301.));
    assert!(logs.borrow().is_empty());
    expect_native_hover(&mut runtime, 101., 101.);

    update(&mut runtime, PlatformViewHitTestBehavior::Transparent);
    assert!(logs.borrow().is_empty());
    hover(&mut runtime, Offset::new(402., 302.));
    assert!(logs.borrow().is_empty());
    assert!(runtime.take_platform_view_commands().is_empty());

    update(&mut runtime, PlatformViewHitTestBehavior::Opaque);
    assert_eq!(logs.take(), ["exit2"]);
    hover(&mut runtime, Offset::new(403., 303.));
    assert!(logs.borrow().is_empty());
    expect_native_hover(&mut runtime, 103., 103.);
}

#[test]
fn embedded_view_is_placed_by_the_host_and_uses_its_actual_view_to_local_transform() {
    use incular_core::{InputEvent, PointerDeviceKind, PointerPhase, Rect, Transform as Affine};
    use incular_platform::PlatformViewCommand;
    use incular_widgets::{Align, Transform};

    let controller = PlatformViewController::new("map", Vec::new(), TextDirection::Ltr);
    let surface = PlatformViewSurface::new(controller.clone());
    let mut runtime = Runtime::new(
        Align::new(
            incular_config::Alignment::TOP_LEFT,
            Transform::new(
                Affine::translation(Offset::new(20., 30.)).then(Affine::scale(2.)),
                SizedBox::from_size(Size::new(100., 80.)).child(surface),
            ),
        )
        .into(),
    )
    .unwrap();
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert!(
        paint.commands().is_empty(),
        "the real view is drawn by the host, not in a WGPU layer"
    );
    let commands = runtime.take_platform_view_commands();
    let [
        PlatformViewCommand::Create { id, .. },
        PlatformViewCommand::Place {
            id: placed,
            bounds,
            visible,
            ..
        },
    ] = commands.as_slice()
    else {
        panic!("expected create and placement, got {commands:?}");
    };
    assert_eq!((*id, *placed), (controller.id(), controller.id()));
    assert!(*visible);
    assert_eq!(
        *bounds,
        Rect::from_origin_size(Offset::new(20., 30.), Size::new(200., 160.))
    );

    let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
        pointer: 1,
        device: 1,
        kind: PointerDeviceKind::Mouse,
        buttons: 0,
        button: None,
        sample: Default::default(),
        phase: PointerPhase::Move,
        position: Offset::new(80., 100.),
    });
    let commands = runtime.take_platform_view_commands();
    assert!(
        matches!(
            commands.as_slice(),
            [PlatformViewCommand::Pointer { id, event }]
                if *id == controller.id() && event.phase == PointerPhase::Move
                    && event.local_position == Offset::new(30., 35.)
        ),
        "{commands:?}"
    );
}
