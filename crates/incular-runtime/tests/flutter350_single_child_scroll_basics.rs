//! Runtime behavior from the pinned SingleChildScrollView originals.
use incular_config::{Axis, Clip, Constraints};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size, time::Instant,
};
use incular_platform::{PhysicalSize, PlatformEvent, WindowMetrics};
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Center, Directionality, LayoutBuilder, Placeholder, SingleChildScrollView, SizedBox,
    TextDirection, Widget,
    internal::{Key, RenderKind},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
fn scroll(axis: Axis, extent: f32, controller: Option<ScrollController>, child_key: Key) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        scroll_body(axis, extent, controller, child_key),
    )
    .into()
}

fn scroll_body(
    axis: Axis,
    extent: f32,
    controller: Option<ScrollController>,
    child_key: Key,
) -> Widget {
    let size = match axis {
        Axis::Horizontal => Size::new(extent, VIEW.height),
        Axis::Vertical => Size::new(VIEW.width, extent),
    };
    let child = Widget::box_(size, Color::rgba(0, 255, 0, 255)).with_key(child_key);
    let mut view = SingleChildScrollView::new(child).scroll_direction(axis);
    if let Some(controller) = controller {
        view = view.controller(controller);
    }
    view.into()
}

fn child_origin(runtime: &Runtime, key: &Key) -> Offset {
    let child = runtime.tree().element_with_key(key).unwrap();
    runtime.tree().element_bounds(child).unwrap().origin
}

fn viewport_clip(runtime: &Runtime, key: &Key) -> (impl Copy + Eq + std::fmt::Debug + use<>, Clip) {
    let tree = runtime.tree();
    let mut element = tree
        .element_with_key(key)
        .expect("scroll content is mounted");
    while let Some(parent) = tree.parent(element) {
        let render = tree.render_id(parent).unwrap();
        if let Some(RenderKind::Scroll { clip_behavior, .. }) = tree.render_object_kind(render) {
            return (render, *clip_behavior);
        }
        element = parent;
    }
    panic!("missing retained single-child viewport")
}

fn recorded_clips(list: &incular_rendering::DisplayList) -> Vec<(Rect, ClipCoverage)> {
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
            PaintCommand::PushClipRRect {
                rrect, coverage, ..
            } => Some((rrect.rect, *coverage)),
            _ => None,
        })
        .collect()
}

#[test]
fn default_scroller_clips_only_when_children_overflow() {
    let key = Key::Value(1);
    let viewport_rect = Rect::from_origin_size(Offset::ZERO, VIEW);
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let fit = axis.main_extent(VIEW);
        let mut runtime = Runtime::new(scroll(axis, fit, None, key.clone())).unwrap();
        let mut retained = None;
        for (size, overflows) in [(fit, false), (fit + 0.1, true)] {
            let root = runtime.tree().root().unwrap();
            runtime
                .schedule_update(root, scroll(axis, size, None, key.clone()))
                .unwrap();
            let (list, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
            let (id, mode) = viewport_clip(&runtime, &key);
            assert_eq!(mode, Clip::HardEdge);
            let old = retained.replace(id);
            assert!(old.is_none_or(|old| old == id));
            let expected = if overflows {
                &[(viewport_rect, ClipCoverage::HardEdge)][..]
            } else {
                &[][..]
            };
            assert_eq!(recorded_clips(&list), expected, "{axis:?} extent {size}");
        }
    }
}

#[test]
fn changing_scroll_clip_coverage_updates_the_same_retained_viewport() {
    let key = Key::Value(19);
    let build = |clip| {
        let scroller = SingleChildScrollView::new(
            Widget::box_(Size::new(VIEW.width, 2000.), Color::WHITE).with_key(key.clone()),
        );
        let scroller = match clip {
            None => scroller,
            Some(clip) => scroller.clip_behavior(clip),
        };
        Widget::from(Directionality::new(TextDirection::Ltr, scroller))
    };
    let mut runtime = Runtime::new(build(None)).unwrap();
    let (before, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    let (id, mode) = viewport_clip(&runtime, &key);
    let expected = Rect::from_origin_size(Offset::ZERO, VIEW);
    assert_eq!(mode, Clip::HardEdge);
    assert_eq!(
        recorded_clips(&before),
        [(expected, ClipCoverage::HardEdge)]
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, build(Some(Clip::AntiAlias)))
        .unwrap();
    let (after, _) = runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert_eq!(viewport_clip(&runtime, &key), (id, Clip::AntiAlias));
    assert_eq!(
        recorded_clips(&after),
        [(expected, ClipCoverage::AntiAlias)]
    );
}

#[test]
fn diagonal_touch_drag_moves_the_vertical_child_200_pixels_only() {
    let key = Key::Value(2);
    let mut runtime = Runtime::new(scroll(Axis::Vertical, 2000., None, key.clone())).unwrap();
    let constraints = Constraints::tight(VIEW);
    let now = Instant::now();
    runtime.run_frame_at(constraints, now).unwrap();
    assert_eq!(child_origin(&runtime, &key), Offset::ZERO);
    for (phase, x, y) in [
        (PointerPhase::Down, 400., 300.),
        (PointerPhase::Move, 380., 280.), // flutter_test.dragFrom's 20-pixel slop waypoint
        (PointerPhase::Move, 200., 100.),
        (PointerPhase::Up, 200., 100.),
    ] {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(x, y),
            },
            now,
        );
    }
    runtime.run_frame_at(constraints, now).unwrap();
    assert_eq!(child_origin(&runtime, &key), Offset::new(0., -200.));
}

#[test]
fn controller_handoff_keeps_the_mounted_offset_but_a_fresh_mount_uses_initial_offset() {
    let constraints = Constraints::tight(VIEW);
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let key = Key::Value(3);
        let first = ScrollController::new().with_initial_scroll_offset(72.);
        let second = ScrollController::new().with_initial_scroll_offset(450.);
        let scene = |controller, generation| {
            Directionality::new(
                TextDirection::Ltr,
                scroll_body(axis, 2000., controller, key.clone()).with_key(Key::Value(generation)),
            )
            .into()
        };
        let mut runtime = Runtime::new(scene(Some(first.clone()), 1)).unwrap();
        runtime.run_frame(constraints).unwrap();
        let child = runtime.tree().element_with_key(&key).unwrap();
        let render = runtime.tree().render_id(child).unwrap();
        let origin = |offset: f32| match axis {
            Axis::Vertical => Offset::new(0., -offset),
            Axis::Horizontal => Offset::new(-offset, 0.),
        };
        assert_eq!(child_origin(&runtime, &key), origin(72.));
        first.jump_to(208.);
        runtime.run_frame(constraints).unwrap();
        assert_eq!(child_origin(&runtime, &key), origin(208.));

        let update = |runtime: &mut Runtime, controller, generation| {
            runtime
                .schedule_update(
                    runtime.tree().root().unwrap(),
                    scene(controller, generation),
                )
                .unwrap();
            runtime.run_frame(constraints).unwrap();
        };
        update(&mut runtime, Some(second.clone()), 1);
        assert!(!first.has_clients());
        assert!(second.has_clients());
        assert_eq!(second.max_offset(), 2000. - axis.main_extent(VIEW));
        assert_eq!(second.offset(), 208., "{axis:?}");
        assert_eq!(runtime.tree().render_id(child), Some(render));
        first.jump_to(20.);
        runtime.run_frame(constraints).unwrap();
        assert_eq!(child_origin(&runtime, &key), origin(208.));

        second.jump_to(244.);
        runtime.run_frame(constraints).unwrap();
        assert_eq!(child_origin(&runtime, &key), origin(244.));
        update(&mut runtime, None, 1);
        assert!(!second.has_clients());
        assert_eq!(runtime.tree().render_id(child), Some(render));
        assert_eq!(child_origin(&runtime, &key), origin(244.));
        update(&mut runtime, Some(second.clone()), 1);
        assert_eq!(second.offset(), 244.);
        assert_eq!(child_origin(&runtime, &key), origin(244.));

        update(&mut runtime, Some(second.clone()), 2);
        let replacement = runtime.tree().element_with_key(&key).unwrap();
        assert_ne!(runtime.tree().render_id(replacement), Some(render));
        assert_eq!(second.offset(), 450.);
        assert_eq!(child_origin(&runtime, &key), origin(450.));
    }
}

#[test]
fn controller_can_be_attached_during_a_dirty_layout_builder() {
    let key = Key::Value(4);
    let controller = ScrollController::new();
    let scene = |width, selected: Option<ScrollController>| {
        let key = key.clone();
        Center::new(
            SizedBox::new()
                .width(width)
                .child(LayoutBuilder::new(move |_, _| {
                    scroll(Axis::Vertical, 2000., selected.clone(), key.clone())
                })),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(750., None)).unwrap();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame(constraints).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(700., Some(controller.clone())))
        .unwrap();
    runtime.run_frame(constraints).unwrap();
    assert_eq!(controller.max_offset(), 1400.);
}

#[test]
fn centered_scroll_view_can_lay_out_at_zero_area() {
    let key = Key::Value(5);
    let scene = Center::new(
        Widget::from(SingleChildScrollView::new(Placeholder::new())).with_key(key.clone()),
    );
    let scene = Directionality::new(TextDirection::Ltr, scene);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let mut retained = None;
    for (width, height, scale, expected) in [
        (0, 0, 1., Size::ZERO),
        (800, 600, 2., Size::new(400., 300.)),
        (0, 0, 2., Size::ZERO),
        (800, 600, 2., Size::new(400., 300.)),
    ] {
        let metrics = WindowMetrics::new(PhysicalSize::new(width, height), scale);
        runtime.handle_platform_event(PlatformEvent::Metrics(metrics));
        let view = runtime.environment();
        assert_eq!((view.physical_width, view.physical_height), (width, height));
        assert_eq!(view.scale_factor, scale);
        runtime
            .run_frame(Constraints::tight(view.viewport))
            .unwrap();
        let tree = runtime.tree();
        let viewport = tree.element_with_key(&key).unwrap();
        let identity = (viewport, tree.render_id(viewport).unwrap());
        assert_eq!(identity, *retained.get_or_insert(identity));
        assert_eq!(tree.element_bounds(viewport).unwrap().size, expected);
    }
}

#[test]
fn controller_handoff_keeps_an_in_flight_pixel_animation_and_completes_its_original_waiter() {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use incular_animation::Curve;

    let events = Rc::new(RefCell::new(Vec::new()));
    let first = ScrollController::new().with_on_detach({
        let events = events.clone();
        move |position| {
            events
                .borrow_mut()
                .push(("detach", position.offset(), position.is_scrolling()));
        }
    });
    let replacement = ScrollController::new()
        .with_initial_scroll_offset(450.)
        .with_on_attach({
            let events = events.clone();
            move |position| {
                events
                    .borrow_mut()
                    .push(("attach", position.offset(), position.is_scrolling()));
            }
        });
    let key = Key::Value(11);
    let scene = |controller: &ScrollController| {
        scroll(Axis::Vertical, 2000., Some(controller.clone()), key.clone())
    };
    let bounds = Constraints::tight(VIEW);
    let mut runtime = Runtime::new(scene(&first)).unwrap();
    let now = Instant::now();
    runtime.run_frame_at(bounds, now).unwrap();
    let completion = first
        .try_animate_to(400., Duration::from_secs(1), Curve::Linear)
        .unwrap();
    runtime.run_frame_at(bounds, now).unwrap();

    let at_250 = now + Duration::from_millis(250);
    runtime.run_frame_at(bounds, at_250).unwrap();
    assert_eq!(child_origin(&runtime, &key), Offset::new(0., -100.));
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(&replacement))
        .unwrap();
    runtime.run_frame_at(bounds, at_250).unwrap();
    assert!(!first.has_clients());
    assert_eq!(
        &*events.borrow(),
        &[("detach", 100., true), ("attach", 100., true)]
    );
    assert!(!completion.is_complete());
    assert_eq!(child_origin(&runtime, &key), Offset::new(0., -100.));

    runtime
        .run_frame_at(bounds, now + Duration::from_millis(500))
        .unwrap();
    assert_eq!(child_origin(&runtime, &key), Offset::new(0., -200.));
    assert!(!completion.is_complete());
    runtime
        .run_frame_at(bounds, now + Duration::from_secs(1))
        .unwrap();
    assert_eq!(child_origin(&runtime, &key), Offset::new(0., -400.));
    assert!(completion.is_complete());
}

#[test]
fn controller_handoff_keeps_the_same_accepted_touch_drag() {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use incular_core::DragStartBehavior;
    use incular_scroll::{ScrollNotificationType, ScrollPhysics};
    use incular_widgets::NotificationListener;

    let trace = Rc::new(RefCell::new(Vec::new()));
    let first = ScrollController::new().with_initial_scroll_offset(100.);
    let next = ScrollController::new().with_initial_scroll_offset(450.);
    let content = Key::Value(12);
    let scene = |controller: ScrollController| {
        let view = SingleChildScrollView::new(
            Widget::box_(Size::new(VIEW.width, 2000.), Color::WHITE).with_key(content.clone()),
        )
        .controller(controller)
        .drag_start_behavior(DragStartBehavior::Down)
        .physics(ScrollPhysics::clamping());
        let listener = NotificationListener::new(view).on_notification({
            let trace = trace.clone();
            move |event| {
                if matches!(
                    event.kind,
                    ScrollNotificationType::Start | ScrollNotificationType::End
                ) {
                    trace.borrow_mut().push(event.kind);
                }
                false
            }
        });
        Directionality::new(TextDirection::Ltr, listener).into()
    };
    let mut runtime = Runtime::new(scene(first.clone())).unwrap();
    let bounds = Constraints::tight(VIEW);
    let now = Instant::now();
    runtime.run_frame_at(bounds, now).unwrap();

    let touch = |runtime: &mut Runtime, phase, y, time| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Cancel {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase == PointerPhase::Down).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(400., y),
            },
            time,
        );
        runtime.run_frame_at(bounds, time).unwrap();
    };
    touch(&mut runtime, PointerPhase::Down, 300., now);
    let accepted = now + Duration::from_millis(16);
    touch(&mut runtime, PointerPhase::Move, 260., accepted);
    assert_eq!(first.offset(), 140.);
    assert_eq!(&*trace.borrow(), &[ScrollNotificationType::Start]);

    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(next.clone()))
        .unwrap();
    runtime.run_frame_at(bounds, accepted).unwrap();
    assert!(!first.has_clients());
    assert_eq!(next.offset(), 140.);
    assert!(next.is_scrolling(), "the same drag should still be active");
    assert_eq!(&*trace.borrow(), &[ScrollNotificationType::Start]);

    let moved = now + Duration::from_millis(32);
    touch(&mut runtime, PointerPhase::Move, 230., moved);
    assert_eq!(next.offset(), 170.);
    assert_eq!(child_origin(&runtime, &content), Offset::new(0., -170.));
    // The pointer has rested, so this cancel cannot start a velocity fling.
    touch(
        &mut runtime,
        PointerPhase::Cancel,
        230.,
        moved + Duration::from_millis(100),
    );
    assert!(!next.is_scrolling());
    assert_eq!(
        &*trace.borrow(),
        &[ScrollNotificationType::Start, ScrollNotificationType::End]
    );
    assert_eq!(next.offset(), 170.);
}

#[test]
fn replacement_on_attach_reads_and_drives_the_already_measured_position() {
    use std::{cell::RefCell, rc::Rc};

    let first = ScrollController::new().with_initial_scroll_offset(100.);
    let attachment = Rc::new(RefCell::new(Vec::new()));
    let next = ScrollController::new()
        .with_initial_scroll_offset(450.)
        .with_on_attach({
            let attachment = attachment.clone();
            move |position| {
                attachment.borrow_mut().push((
                    position.offset(),
                    position.has_content_dimensions(),
                    position.viewport_extent(),
                    position.max_offset(),
                ));
                position.jump_to(231.);
            }
        });
    let content = Key::Value(13);
    let scene = |controller| scroll(Axis::Vertical, 2000., Some(controller), content.clone());
    let mut runtime = Runtime::new(scene(first.clone())).unwrap();
    let bounds = Constraints::tight(VIEW);
    runtime.run_frame(bounds).unwrap();
    first.jump_to(208.);
    runtime.run_frame(bounds).unwrap();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(next.clone()))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(!first.has_clients());
    assert_eq!(&*attachment.borrow(), &[(208., true, 600., 1400.)]);
    assert_eq!(next.offset(), 231.);
    assert_eq!(child_origin(&runtime, &content), Offset::new(0., -231.));
}
