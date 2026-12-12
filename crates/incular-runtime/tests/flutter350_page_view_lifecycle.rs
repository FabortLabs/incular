//! At the default zero cache extent, a PageView must evict an ordinary page
//! after it leaves the viewport, even if both pages were mounted mid-scroll.
//! The pinned Flutter test also checks disposal and fresh state on return.

use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{PageController, PageView, Widget, internal::Key};

#[test]
fn flutter_350_page_view_evicts_plain_page_after_partial_scroll_settles() {
    let page0 = Key::from("page0");
    let page1 = Key::from("page1");
    let extent = Size::new(800., 600.);
    let constraints = Constraints::tight(extent);
    for partial in [false, true] {
        let controller = PageController::new();
        let mut runtime = Runtime::new(
            PageView::new([
                Widget::box_(extent, Color::rgba(0x21, 0x96, 0xf3, 0xff)).with_key(page0.clone()),
                Widget::box_(extent, Color::rgba(0xff, 0x57, 0x22, 0xff)).with_key(page1.clone()),
                Widget::box_(extent, Color::rgba(0x4c, 0xaf, 0x50, 0xff)),
            ])
            .controller(controller.clone())
            .into(),
        )
        .unwrap();
        let start = Instant::now();
        let pump = |runtime: &mut Runtime, frame: u64| {
            runtime
                .run_frame_at(constraints, start + Duration::from_millis(frame * 16))
                .unwrap();
        };
        pump(&mut runtime, 0);
        let first = runtime.tree().element_with_key(&page0).unwrap();
        if partial {
            assert!(controller.jump_to(400.));
            pump(&mut runtime, 1);
            assert_eq!(controller.page(), Some(0.5));
            assert!(runtime.tree().element_exists(first));
            assert!(runtime.tree().element_with_key(&page1).is_some());
        }
        assert!(controller.jump_to_page(1));
        pump(&mut runtime, 2);
        assert_eq!(controller.page(), Some(1.0));
        assert!(runtime.tree().element_with_key(&page1).is_some());
        let still_mounted = runtime.tree().element_exists(first);
        assert!(controller.jump_to_page(0));
        pump(&mut runtime, 3);
        let returned = runtime.tree().element_with_key(&page0).unwrap();
        assert!(
            !still_mounted && returned != first,
            "page0 must unmount away and remount on return (partial={partial}, still_mounted={still_mounted}, same_element={})",
            returned == first
        );
    }
}

#[test]
fn page_cache_boundary_evicts_only_after_the_last_cached_pixel() {
    use incular_widgets::ScrollCacheExtent;

    let extent = Size::new(800., 600.);
    let constraints = Constraints::tight(extent);
    let key = Key::from("first");
    for reverse in [false, true] {
        let controller = PageController::new();
        let mut runtime = Runtime::new(
            PageView::new([
                Widget::box_(extent, Color::WHITE).with_key(key.clone()),
                Widget::box_(extent, Color::BLACK),
                Widget::box_(extent, Color::WHITE),
            ])
            .controller(controller.clone())
            .reverse(reverse)
            .page_snapping(false)
            .allow_implicit_scrolling(true)
            .scroll_cache_extent(ScrollCacheExtent::pixels(40.))
            .into(),
        )
        .unwrap();
        let t = Instant::now();
        runtime.run_frame_at(constraints, t).unwrap();
        let first = runtime.tree().element_with_key(&key).unwrap();
        assert!(controller.jump_to(800.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(16))
            .unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(first));
        assert!(controller.jump_to(839.));
        let (_, stats) = runtime
            .run_frame_at(constraints, t + Duration::from_millis(32))
            .unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(first));
        assert_eq!(
            stats.laid_out_render_objects, 0,
            "scroll stays compositor-only before crossing"
        );

        assert!(controller.jump_to(840.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(48))
            .unwrap();
        assert!(!runtime.tree().element_exists(first));
        assert!(runtime.tree().element_with_key(&key).is_none());
        assert!(controller.jump_to(839.));
        runtime
            .run_frame_at(constraints, t + Duration::from_millis(64))
            .unwrap();
        assert_ne!(runtime.tree().element_with_key(&key).unwrap(), first);
    }
}

#[test]
fn changing_scroll_axis_rebases_the_fractional_page_and_retains_the_child() {
    use incular_config::Axis;
    use incular_core::Offset;
    use std::{cell::RefCell, rc::Rc};

    let bounds = Constraints::tight(Size::new(200., 120.));
    for fraction in [0.75_f32, 1.25_f32] {
        let controller = PageController::new().with_viewport_fraction(fraction);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let key = Key::from("axis-page-2");
        let children: Vec<_> = (0..6)
            .map(|index| {
                let child = Widget::box_(Size::new(1., 1.), Color::WHITE);
                if index == 2 {
                    child.with_key(key.clone())
                } else {
                    child
                }
            })
            .collect();
        let build = |axis| {
            Widget::from(
                PageView::new(children.clone())
                    .controller(controller.clone())
                    .scroll_direction(axis)
                    .page_snapping(false)
                    .on_page_changed({
                        let changes = changes.clone();
                        move |page| changes.borrow_mut().push(page)
                    }),
            )
        };
        let mut runtime = Runtime::new(build(Axis::Horizontal)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let root = runtime.tree().root().unwrap();
        let pixels = |extent| extent * fraction * 1.6 + (fraction - 1.).max(0.) * extent * 0.5;
        assert!(controller.jump_to(pixels(200.)));
        runtime.run_frame(bounds).unwrap();
        assert!((controller.page().unwrap() - 1.6).abs() < 0.0001);
        let mounted = runtime.tree().element_with_key(&key).unwrap();
        let (vertical_page, vertical_pixels, return_page, return_pixels) = if fraction < 1. {
            (1.6, 144., 1.6, 240.)
        } else {
            (1.64, 261., 1.573_333_3, 418.333_34)
        };
        for (axis, extent, expected_page, expected_pixels) in [
            (Axis::Horizontal, 200., 1.6, pixels(200.)),
            (Axis::Vertical, 120., vertical_page, vertical_pixels),
            (Axis::Horizontal, 200., return_page, return_pixels),
        ] {
            runtime.schedule_update(root, build(axis)).unwrap();
            runtime.run_frame(bounds).unwrap();
            let page = controller.page().unwrap();
            let actual = controller.try_page_position().unwrap().offset();
            assert!(
                (page - expected_page).abs() < 0.0001,
                "{fraction} {axis:?}: page {page}, pixels {actual}"
            );
            assert!(
                (actual - expected_pixels).abs() < 0.0001,
                "{fraction} {axis:?}: {actual}"
            );
            assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
            let expected =
                (1. - fraction).max(0.) * extent * 0.5 + 2. * extent * fraction - expected_pixels;
            let origin = runtime.tree().element_bounds(mounted).unwrap().origin;
            let target = if axis == Axis::Horizontal {
                Offset::new(expected, 0.)
            } else {
                Offset::new(0., expected)
            };
            assert!(
                (origin.x - target.x).abs() < 0.0001 && (origin.y - target.y).abs() < 0.0001,
                "{fraction} {axis:?}: {origin:?} vs {target:?}"
            );
        }
        assert_eq!(*changes.borrow(), [2]);
    }
}

#[test]
fn changing_axis_during_a_drag_retires_that_contact_and_accepts_a_fresh_vertical_drag() {
    use incular_config::Axis;
    use incular_core::{
        InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
        PointerSampleMetadata,
    };

    let controller = PageController::new().with_initial_page(2);
    let viewport = Constraints::tight(Size::new(200., 120.));
    let scene = |axis| {
        Widget::from(
            PageView::new((0..6).map(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)))
                .controller(controller.clone())
                .page_snapping(false)
                .scroll_direction(axis),
        )
    };
    let mut runtime = Runtime::new(scene(Axis::Horizontal)).unwrap();
    let mut now = Instant::now();
    runtime.run_frame_at(viewport, now).unwrap();
    let root = runtime.tree().root().unwrap();
    let position = controller.try_page_position().unwrap();
    assert_eq!(position.offset(), 400.);
    let mut send = |runtime: &mut Runtime, pointer, phase, x, y, elapsed| {
        now += Duration::from_millis(elapsed);
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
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
        runtime.run_frame_at(viewport, now).unwrap();
        if pointer == 1 && phase == PointerPhase::Up {
            now += Duration::from_millis(300);
            runtime.run_frame_at(viewport, now).unwrap();
        }
        now
    };
    send(&mut runtime, 1, PointerPhase::Down, 130., 80., 0);
    send(&mut runtime, 1, PointerPhase::Move, 100., 80., 20);
    let time = send(&mut runtime, 1, PointerPhase::Move, 75., 80., 20);
    let horizontal = position.offset();
    assert!(horizontal > 400.);
    assert!(position.is_scrolling());
    runtime
        .schedule_update(root, scene(Axis::Vertical))
        .unwrap();
    runtime.run_frame_at(viewport, time).unwrap();
    let position = controller.try_page_position().unwrap();
    let vertical = position.offset();
    assert!((vertical - horizontal * 0.6).abs() < 0.001);
    assert!(
        !position.is_scrolling(),
        "the old drag ends at the axis change"
    );
    send(&mut runtime, 1, PointerPhase::Move, 75., 50., 20);
    assert_eq!(
        position.offset(),
        vertical,
        "the old finger cannot drive the rebased axis"
    );
    send(&mut runtime, 1, PointerPhase::Up, 75., 50., 20);
    assert_eq!(
        position.offset(),
        vertical,
        "release must not start a fling from the old axis"
    );
    send(&mut runtime, 2, PointerPhase::Down, 130., 80., 20);
    send(&mut runtime, 2, PointerPhase::Move, 100., 80., 20);
    send(&mut runtime, 2, PointerPhase::Move, 75., 80., 20);
    send(&mut runtime, 2, PointerPhase::Up, 75., 80., 20);
    assert_eq!(
        position.offset(),
        vertical,
        "the replacement recognizer rejects horizontal motion"
    );
    send(&mut runtime, 3, PointerPhase::Down, 130., 80., 20);
    send(&mut runtime, 3, PointerPhase::Move, 130., 50., 20);
    send(&mut runtime, 3, PointerPhase::Move, 130., 25., 20);
    assert!(
        position.offset() > vertical,
        "the next vertical contact scrolls immediately"
    );
    send(&mut runtime, 3, PointerPhase::Cancel, 130., 25., 20);
}

#[test]
fn changing_reverse_keeps_the_contact_and_uses_the_new_direction_immediately() {
    use incular_core::{
        InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
        PointerSampleMetadata,
    };

    let controller = PageController::new().with_initial_page(2);
    let viewport = Constraints::tight(Size::new(200., 120.));
    let scene = |reverse| {
        Widget::from(
            PageView::new((0..6).map(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)))
                .controller(controller.clone())
                .page_snapping(false)
                .reverse(reverse),
        )
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let mut now = Instant::now();
    runtime.run_frame_at(viewport, now).unwrap();
    let root = runtime.tree().root().unwrap();
    let position = controller.try_page_position().unwrap();
    assert_eq!(position.offset(), 400.);
    let mut send = |runtime: &mut Runtime, phase, x| {
        now += Duration::from_millis(20);
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 0,
                kind: PointerDeviceKind::Touch,
                buttons: if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(x, 70.),
            },
            now,
        );
        runtime.run_frame_at(viewport, now).unwrap();
        now
    };
    send(&mut runtime, PointerPhase::Down, 140.);
    send(&mut runtime, PointerPhase::Move, 110.);
    let time = send(&mut runtime, PointerPhase::Move, 85.);
    let before = position.offset();
    assert!(before > 400. && position.is_scrolling());
    let activity = position.current_activity_id();
    runtime.schedule_update(root, scene(true)).unwrap();
    runtime.run_frame_at(viewport, time).unwrap();
    assert_eq!(position.offset(), before);
    assert_eq!(
        position.current_activity_id(),
        activity,
        "same axis keeps the active drag"
    );
    send(&mut runtime, PointerPhase::Move, 65.);
    assert_eq!(position.offset(), before - 20.);
    send(&mut runtime, PointerPhase::Move, 75.);
    assert_eq!(position.offset(), before - 10.);
    for x in [55., 35., 15.] {
        send(&mut runtime, PointerPhase::Move, x);
    }
    let release = position.offset();
    let time = send(&mut runtime, PointerPhase::Up, 15.);
    runtime
        .run_frame_at(viewport, time + Duration::from_millis(100))
        .unwrap();
    assert!(
        position.offset() < release,
        "the release velocity is expressed in the live direction"
    );
}

#[test]
fn page_semantics_change_axes_without_changing_extent_or_native_node_id() {
    for (fraction, snap, initial, settled, page) in [
        (1., true, 240., 360., 3.),
        (1., false, 240., 336., 2.8),
        (0.75, true, 180., 270., 3.),
        (1.25, true, 315., 465., 3.),
        (2., true, 540., 540., 2.),
        (2., false, 540., 636., 2.4),
    ] {
        verify_page_semantics_direction_and_snap(fraction, snap, initial, settled, page);
    }
}

fn verify_page_semantics_direction_and_snap(
    fraction: f32,
    snap: bool,
    initial: f32,
    settled: f32,
    expected_page: f32,
) {
    use incular_config::Axis;
    use incular_semantics::{SemanticAction, SemanticActionKind};
    use incular_widgets::Semantics;
    use std::{cell::RefCell, rc::Rc};
    let controller = PageController::new()
        .with_initial_page(2)
        .with_viewport_fraction(fraction);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let viewport = Constraints::tight(Size::new(120., 120.));
    let scene = |axis| {
        Widget::from(
            PageView::new((0..6).map(|i| {
                Semantics::new(Widget::box_(Size::new(1., 1.), Color::WHITE))
                    .label(format!("page {i}"))
            }))
            .controller(controller.clone())
            .page_snapping(snap)
            .on_page_changed({
                let changes = changes.clone();
                move |page| changes.borrow_mut().push(page)
            })
            .scroll_direction(axis),
        )
    };
    let mut runtime = Runtime::new(scene(Axis::Horizontal)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let t = Instant::now();
    runtime.run_frame_at(viewport, t).unwrap();
    let root = runtime.tree().root().unwrap();
    let position = controller.try_page_position().unwrap();
    let (id, horizontal) = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.actions.contains(&SemanticActionKind::ScrollLeft))
        .unwrap();
    assert!(
        horizontal
            .actions
            .contains(&SemanticActionKind::ScrollRight)
    );
    assert!(!horizontal.actions.contains(&SemanticActionKind::ScrollUp));
    assert_eq!(position.offset(), initial);

    runtime
        .schedule_update(root, scene(Axis::Vertical))
        .unwrap();
    runtime
        .run_frame_at(viewport, t + Duration::from_millis(16))
        .unwrap();
    let vertical = runtime.tree().semantics().node(id).unwrap();
    assert!(vertical.actions.contains(&SemanticActionKind::ScrollUp));
    assert!(vertical.actions.contains(&SemanticActionKind::ScrollDown));
    assert!(!vertical.actions.contains(&SemanticActionKind::ScrollLeft));
    assert!(!vertical.actions.contains(&SemanticActionKind::ScrollRight));
    assert_eq!(position.offset(), initial);
    assert!(!runtime.dispatch_semantic_action(id, SemanticAction::ScrollLeft));
    assert_eq!(position.offset(), initial);
    assert!(runtime.dispatch_semantic_action(id, SemanticAction::ScrollUp));
    assert_eq!(
        position.offset(),
        initial + 96.,
        "apply the usual 80% accessibility step"
    );
    assert_eq!(position.has_pending_settle(), snap);
    for frame in 2..=65 {
        runtime
            .run_frame_at(viewport, t + Duration::from_millis(frame * 16))
            .unwrap();
    }
    assert!(
        (controller.page().unwrap() - expected_page).abs() < 0.0001,
        "{fraction} {snap}"
    );
    assert_eq!(position.offset(), settled, "{fraction} {snap}");
    let expected_callbacks: &[usize] = if snap && fraction == 2. {
        &[3, 2]
    } else {
        &[3]
    };
    assert_eq!(
        changes.borrow().as_slice(),
        expected_callbacks,
        "{fraction} {snap}"
    );
}

#[test]
fn absolute_accessibility_page_offset_respects_the_snap_policy() {
    use incular_config::Axis;
    use incular_semantics::{SemanticAction, SemanticActionKind};

    for snap in [true, false] {
        let controller = PageController::new().with_initial_page(2);
        let mut runtime = Runtime::new(
            PageView::new((0..6).map(|_| Widget::box_(Size::new(1., 1.), Color::WHITE)))
                .controller(controller.clone())
                .scroll_direction(Axis::Vertical)
                .page_snapping(snap)
                .allow_implicit_scrolling(true)
                .into(),
        )
        .unwrap();
        let viewport = Constraints::tight(Size::new(120., 120.));
        let t = Instant::now();
        runtime.set_platform_semantics_enabled(true);
        runtime.run_frame_at(viewport, t).unwrap();
        let position = controller.try_page_position().unwrap();
        let (id, _) = runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, n)| n.actions.contains(&SemanticActionKind::ScrollToOffset))
            .unwrap();
        assert_eq!(position.offset(), 240.);
        assert!(
            runtime
                .dispatch_semantic_action(id, SemanticAction::ScrollToOffset { x: 199., y: 96. })
        );
        assert_eq!(position.offset(), 96.);
        for frame in 1..=65 {
            runtime
                .run_frame_at(viewport, t + Duration::from_millis(frame * 16))
                .unwrap();
        }
        assert_eq!(position.offset(), if snap { 120. } else { 96. });
    }
}
