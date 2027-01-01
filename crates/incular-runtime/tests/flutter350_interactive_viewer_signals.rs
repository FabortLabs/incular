use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind as Device, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::internal::{
    PointerData, PointerDataChange as Change, PointerDataSignal as Signal,
};
use incular_widgets::{
    Center, GestureDetector, InteractiveViewer, Listener, SizedBox, TransformationController,
    Widget,
};

const DPR: f64 = 2.;
const VIEW: u64 = 4;
const CENTER: Offset = Offset::new(400., 300.);

fn physical(value: Offset) -> Offset {
    let scale = DPR as f32;
    Offset::new(value.x * scale, value.y * scale)
}

struct Scene {
    runtime: Runtime,
    controller: TransformationController,
    time: Instant,
}

fn viewer(controller: &TransformationController) -> InteractiveViewer {
    InteractiveViewer::new(SizedBox::square(200.))
        .boundary_margin(EdgeInsets::all(50.))
        .transformation_controller(controller.clone())
}

impl Scene {
    fn new(
        controller: TransformationController,
        viewer: impl Into<incular_widgets::Widget>,
    ) -> Self {
        let mut scene = Self {
            runtime: Runtime::new(Center::new(viewer).into()).unwrap(),
            controller,
            time: Instant::now(),
        };
        scene.frame();
        scene
    }

    fn frame(&mut self) {
        self.time += Duration::from_millis(17);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.time)
            .unwrap();
    }

    fn send(&mut self, kind: Device, change: Change, signal: Signal) {
        self.send_at(CENTER, kind, change, signal);
    }

    fn send_at(&mut self, at: Offset, kind: Device, change: Change, signal: Signal) {
        self.runtime.handle_pointer_data_packet(
            VIEW,
            DPR,
            [PointerData {
                view_id: VIEW,
                device: 13,
                pointer: 7,
                physical_position: physical(at),
                kind,
                signal,
                ..PointerData::new(change, self.time)
            }],
        );
        self.frame();
    }

    fn scroll(&mut self, kind: Device, vector: Offset) {
        self.send(kind, Change::Hover, Signal::Scroll(physical(vector)));
    }

    fn state(&self) -> (f32, Offset) {
        let value = self.controller.value();
        (
            value.to_kurbo().as_coeffs()[0] as f32,
            value.translation_offset(),
        )
    }
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
}

#[test]
fn mouse_wheel_zooms_but_trackpad_scroll_pans_in_both_axes() {
    let controller = TransformationController::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let recorded = events.clone();
    let child = Listener::new(viewer(&controller)).on_pointer_signal(move |event| {
        recorded.borrow_mut().push(event);
    });
    let mut scene = Scene::new(controller, child);
    scene.scroll(Device::Mouse, Offset::new(300., -200.));
    assert_eq!(scene.state(), (2.5, Offset::new(-150., -150.)));
    scene.scroll(Device::Trackpad, Offset::new(100., -25.));
    assert_eq!(scene.state(), (2.5, Offset::new(-250., -125.)));
    scene.scroll(Device::Trackpad, Offset::new(-10., 0.));
    near(scene.state().1.x, -240.);

    let trace = events.borrow();
    assert_eq!(trace.len(), 3);
    assert_eq!(trace[1].kind, Device::Trackpad);
    assert_eq!(trace[1].device, 13);
    assert_eq!(trace[1].position, CENTER);
    assert_eq!(trace[1].local_position, Offset::new(100., 100.));
    assert_eq!(trace[1].scroll_delta, Offset::new(100., -25.));
}

#[test]
fn trackpad_discrete_scroll_can_opt_into_zoom_without_horizontal_drift() {
    let controller = TransformationController::new();
    let widget = viewer(&controller).trackpad_scroll_causes_scale(true);
    let mut scene = Scene::new(controller, widget);
    scene.scroll(Device::Trackpad, Offset::new(0., -138.));
    let (scale, translation) = scene.state();
    near(scale, 1.993_715_5);
    near(translation.x, -99.371_55);
    near(translation.y, -99.371_55);
    let previous = scene.state();
    scene.scroll(Device::Trackpad, Offset::new(-138., 0.));
    assert_eq!(scene.state(), previous);
}

#[test]
fn trackpad_pan_zoom_stream_uses_absolute_scroll_to_scale_gain() {
    let controller = TransformationController::new();
    let widget = viewer(&controller).trackpad_scroll_causes_scale(true);
    let mut scene = Scene::new(controller, widget);
    scene.send(Device::Trackpad, Change::PanZoomStart, Signal::None);
    assert_eq!(scene.state().0, 1.);
    for (pan, delta) in [
        (Offset::new(0., -81.), Offset::new(0., -81.)),
        (Offset::new(81., -81.), Offset::new(81., 0.)),
    ] {
        scene.send(
            Device::Trackpad,
            Change::PanZoomUpdate {
                physical_pan: physical(pan),
                physical_pan_delta: physical(delta),
                scale: 1.,
                rotation: 0.,
            },
            Signal::None,
        );
        near(scene.state().0, 1.499_302_5);
    }
    scene.send(Device::Trackpad, Change::PanZoomEnd, Signal::None);
}

#[test]
fn callbacks_include_global_local_and_zero_velocity_when_wheel_or_pan_disabled() {
    let controller = TransformationController::new();
    let start = Rc::new(RefCell::new(Vec::new()));
    let update = Rc::new(RefCell::new(Vec::new()));
    let end = Rc::new(RefCell::new(Vec::new()));
    let child = viewer(&controller)
        .scale_enabled(false)
        .pan_enabled(false)
        .on_interaction_start({
            let out = start.clone();
            move |event| out.borrow_mut().push(event)
        })
        .on_interaction_update({
            let out = update.clone();
            move |event| out.borrow_mut().push(event)
        })
        .on_interaction_end({
            let out = end.clone();
            move |event| out.borrow_mut().push(event)
        });
    let mut scene = Scene::new(controller, child);
    scene.scroll(Device::Mouse, Offset::new(0., -20.));
    scene.scroll(Device::Trackpad, Offset::new(20., -10.));
    assert_eq!(scene.state(), (1., Offset::ZERO));
    assert_eq!(start.borrow().len(), 2);
    let updates = update.borrow();
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[0].focal_point, CENTER);
    assert_eq!(updates[0].local_focal_point, Offset::new(100., 100.));
    near(updates[0].scale, 1.105_171);
    assert_eq!(updates[1].scale, 1.);
    assert_eq!(updates[1].local_focal_point, Offset::new(80., 110.));
    assert_eq!(updates[1].focal_point_delta, Offset::new(-20., 10.));
    assert_eq!(
        end.borrow()
            .iter()
            .map(|event| event.velocity.pixels_per_second)
            .collect::<Vec<_>>(),
        [Offset::ZERO; 2]
    );
}

#[test]
fn mouse_zoom_reports_start_scale_and_unchanged_pointer_scene_location() {
    let controller = TransformationController::new();
    let starts = Rc::new(RefCell::new(Vec::new()));
    let updates = Rc::new(RefCell::new(Vec::new()));
    let ends = Rc::new(RefCell::new(Vec::new()));
    let child = viewer(&controller)
        .on_interaction_start({
            let out = starts.clone();
            move |event| out.borrow_mut().push(event)
        })
        .on_interaction_update({
            let out = updates.clone();
            move |event| out.borrow_mut().push(event)
        })
        .on_interaction_end({
            let out = ends.clone();
            move |event| out.borrow_mut().push(event)
        });
    let mut scene = Scene::new(controller, child);
    scene.scroll(Device::Mouse, Offset::new(0., -20.));
    let [event] = *updates.borrow().as_slice() else {
        panic!("expected one update")
    };
    assert_eq!(starts.borrow().len(), 1);
    assert!(event.scale > 1.);
    near(scene.state().0, event.scale);
    assert_eq!(event.focal_point, CENTER);
    assert_eq!(event.local_focal_point, Offset::new(100., 100.));
    let transformed = scene.controller.to_scene(event.local_focal_point);
    near(transformed.x, 100.);
    near(transformed.y, 100.);
    assert_eq!(ends.borrow().len(), 1);
    assert_eq!(ends.borrow()[0].velocity.pixels_per_second, Offset::ZERO);
}

#[test]
fn discrete_trackpad_scale_accumulates_then_clamps_at_the_maximum() {
    let controller = TransformationController::new();
    let widget = viewer(&controller);
    let mut scene = Scene::new(controller, widget);
    assert_eq!(scene.state().0, 1.);
    for scale in [1.5, 2.25, 2.5] {
        scene.send(Device::Trackpad, Change::Hover, Signal::Scale(1.5));
        near(scene.state().0, scale);
        let point = scene.controller.to_scene(Offset::new(100., 100.));
        near(point.x, 100.);
        near(point.y, 100.);
    }
    let before = scene.state();
    for invalid in [0., -1., f32::NAN, f32::INFINITY] {
        scene.send(Device::Trackpad, Change::Hover, Signal::Scale(invalid));
        assert_eq!(scene.state(), before);
    }
}

#[test]
fn equal_forward_and_backward_mouse_wheels_cancel_without_clamps() {
    let controller = TransformationController::new();
    let widget = InteractiveViewer::new(SizedBox::square(1000.))
        .constrained(false)
        .min_scale(0.01)
        .max_scale(100_000.)
        .transformation_controller(controller.clone());
    let mut scene = Scene::new(controller, widget);
    for (delta, expected) in [
        (-200., std::f32::consts::E),
        (-200., 2.0_f32.exp()),
        (200., std::f32::consts::E),
        (200., 1.),
    ] {
        scene.scroll(Device::Mouse, Offset::new(0., delta));
        near(scene.state().0, expected);
    }
}

#[test]
fn callbacks_and_scene_mapping_agree_for_off_center_mouse_zoom() {
    let controller = TransformationController::new();
    let updates = Rc::new(RefCell::new(Vec::new()));
    let widget = viewer(&controller).on_interaction_update({
        let out = updates.clone();
        move |event| out.borrow_mut().push(event)
    });
    let mut scene = Scene::new(controller, widget);
    let focus = CENTER - Offset::new(20., 20.);
    scene.send_at(
        focus,
        Device::Mouse,
        Change::Hover,
        Signal::Scroll(physical(Offset::new(0., -20.))),
    );
    let [event] = *updates.borrow().as_slice() else {
        panic!("expected one callback")
    };
    assert_eq!(event.focal_point, focus);
    assert_eq!(event.local_focal_point, Offset::new(80., 80.));
    near(scene.state().0, event.scale);
    let scene_origin = scene.controller.to_scene(Offset::ZERO);
    assert!(scene_origin.x > 0. && scene_origin.y > 0.);
    let under_pointer = scene.controller.to_scene(event.local_focal_point);
    near(under_pointer.x, 80.);
    near(under_pointer.y, 80.);
}

impl Scene {
    fn contact(&mut self, pointer: u64, at: Offset, change: Change) {
        self.contact_kind(pointer, at, change, Device::Touch);
    }

    fn contact_kind(&mut self, pointer: u64, at: Offset, change: Change, kind: Device) {
        self.runtime.handle_pointer_data_packet(
            VIEW,
            DPR,
            [PointerData {
                view_id: VIEW,
                device: 15,
                pointer,
                kind,
                buttons: if kind == Device::Mouse && matches!(change, Change::Down | Change::Move) {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                physical_position: physical(at),
                ..PointerData::new(change, self.time)
            }],
        );
        self.frame();
    }

    fn drag(&mut self, kind: Device, from: Offset, to: Offset) {
        self.contact_kind(1, from, Change::Down, kind);
        self.contact_kind(1, to, Change::Move, kind);
        self.time += Duration::from_millis(300);
        self.contact_kind(1, to, Change::Up, kind);
    }

    fn pinch_or_rotate(&mut self, start: [Offset; 2], end: [Offset; 2]) {
        self.contact(1, start[0], Change::Down);
        self.contact(2, start[1], Change::Down);
        self.contact(1, end[0], Change::Move);
        self.contact(2, end[1], Change::Move);
        self.time += Duration::from_millis(300);
        self.contact(1, end[0], Change::Up);
        self.contact(2, end[1], Change::Up);
    }
}

#[test]
fn infinite_boundary_preserves_all_pan_axis_rules() {
    use incular_widgets::PanAxis;
    let top_left = CENTER - Offset::new(100., 100.);
    for (axis, offset, expected) in [
        (
            PanAxis::Free,
            Offset::new(20., 20.),
            Offset::new(-20., -20.),
        ),
        (
            PanAxis::Aligned,
            Offset::new(20., 20.),
            Offset::new(0., -20.),
        ),
        (
            PanAxis::Aligned,
            Offset::new(20., 10.),
            Offset::new(-20., 0.),
        ),
        (
            PanAxis::Horizontal,
            Offset::new(20., 20.),
            Offset::new(-20., 0.),
        ),
        (
            PanAxis::Horizontal,
            Offset::new(20., 10.),
            Offset::new(-20., 0.),
        ),
        (PanAxis::Horizontal, Offset::new(0., 10.), Offset::ZERO),
        (
            PanAxis::Vertical,
            Offset::new(20., 20.),
            Offset::new(0., -20.),
        ),
        (
            PanAxis::Vertical,
            Offset::new(20., 10.),
            Offset::new(0., -10.),
        ),
        (PanAxis::Vertical, Offset::new(10., 0.), Offset::ZERO),
    ] {
        let controller = TransformationController::new();
        let widget = viewer(&controller)
            .boundary_margin(EdgeInsets::all(f32::INFINITY))
            .pan_axis(axis);
        let mut scene = Scene::new(controller, widget);
        assert_eq!(scene.state(), (1., Offset::ZERO));
        scene.contact(1, top_left + offset, Change::Down);
        scene.contact(1, top_left, Change::Move);
        scene.time += Duration::from_millis(300);
        scene.contact(1, top_left, Change::Up);
        assert_eq!(scene.state(), (1., expected), "{axis:?} at {offset:?}");
    }
}

#[test]
fn infinite_boundary_allows_panning_and_zooming_out_past_the_child() {
    let controller = TransformationController::new();
    let widget = viewer(&controller).boundary_margin(EdgeInsets::all(f32::INFINITY));
    let mut scene = Scene::new(controller, widget);
    let edge = CENTER - Offset::new(100., 100.);
    let interior = edge + Offset::new(20., 20.);
    scene.contact(1, interior, Change::Down);
    scene.contact(1, edge, Change::Move);
    scene.time += Duration::from_millis(300);
    scene.contact(1, edge, Change::Up);
    assert_eq!(scene.state(), (1., Offset::new(-20., -20.)));

    scene.contact(1, interior, Change::Down);
    scene.contact(2, interior + Offset::new(20., 0.), Change::Down);
    scene.contact(1, interior + Offset::new(5., 0.), Change::Move);
    scene.contact(2, interior - Offset::new(5., 0.), Change::Move);
    scene.time += Duration::from_millis(300);
    scene.contact(1, interior + Offset::new(5., 0.), Change::Up);
    scene.contact(2, interior - Offset::new(5., 0.), Change::Up);
    near(scene.state().0, 0.8);
}

#[test]
fn finite_margin_constrains_drag_and_zoom_at_the_child_edges() {
    let edge = CENTER - Offset::new(100., 100.);
    let interior = edge + Offset::new(20., 20.);
    for margin in [0., 10.] {
        let controller = TransformationController::new();
        let widget = viewer(&controller).boundary_margin(EdgeInsets::all(margin));
        let mut scene = Scene::new(controller, widget);
        assert_eq!(scene.state(), (1., Offset::ZERO));

        scene.contact(1, interior, Change::Down);
        scene.contact(1, edge, Change::Move);
        scene.time += Duration::from_millis(300);
        scene.contact(1, edge, Change::Up);
        assert_eq!(scene.state(), (1., Offset::new(-margin, -margin)));

        let (start_second, end_first, end_second) = if margin == 0. {
            (10., -10., 20.)
        } else {
            (20., 5., 15.)
        };
        scene.contact(1, interior, Change::Down);
        scene.contact(2, interior + Offset::new(start_second, 0.), Change::Down);
        scene.contact(1, interior + Offset::new(end_first, 0.), Change::Move);
        scene.contact(2, interior + Offset::new(end_second, 0.), Change::Move);
        scene.time += Duration::from_millis(300);
        scene.contact(1, interior + Offset::new(end_first, 0.), Change::Up);
        scene.contact(2, interior + Offset::new(end_second, 0.), Change::Up);
        if margin == 0. {
            assert!(scene.state().0 > 1.);
        } else {
            near(scene.state().0, 200. / 220.);
        }
    }
}

#[test]
fn wheel_scale_factor_is_updated_for_a_reused_viewer_controller() {
    use incular_core::Transform;
    let controller = TransformationController::new();
    let configure = |factor| {
        viewer(&controller)
            .boundary_margin(EdgeInsets::all(f32::INFINITY))
            .scale_factor(factor)
    };
    let mut scene = Scene::new(controller.clone(), configure(200.));
    let mut observations = Vec::new();
    for factor in [200., 100., 400.] {
        controller.set_value(Transform::IDENTITY);
        let id = scene.runtime.tree().root().unwrap();
        scene
            .runtime
            .schedule_update(id, Center::new(configure(factor)).into())
            .unwrap();
        scene.frame();
        assert_eq!(scene.state().0, 1.);
        scene.scroll(Device::Mouse, Offset::new(0., 30.));
        let out = scene.state().0;
        scene.scroll(Device::Mouse, Offset::new(0., -30.));
        let back = scene.state().0;
        assert!(out < 1. && back > out);
        observations.push((out, back - out));
    }
    let [(normal, normal_delta), (low, low_delta), (high, high_delta)] = observations.as_slice()
    else {
        unreachable!()
    };
    assert!(low < normal && normal < high);
    assert!(low_delta > normal_delta && normal_delta > high_delta);
}

#[test]
fn oversized_unconstrained_child_starts_at_the_viewport_corner_and_pans_inward() {
    let controller = TransformationController::new();
    let child = Widget::from(SizedBox::square(2000.)).with_key(120_u64);
    let widget = InteractiveViewer::new(child)
        .constrained(false)
        .scale_enabled(false)
        .transformation_controller(controller.clone());
    let mut scene = Scene::new(controller, widget);
    let tree = scene.runtime.tree();
    let child = tree.element_with_key(&120_u64.into()).unwrap();
    let bounds = tree.element_bounds(child).unwrap();
    assert_eq!(bounds.origin, Offset::ZERO);
    assert_eq!(bounds.size, Size::new(2000., 2000.));

    let corner = Offset::ZERO;
    let inside = Offset::new(20., 20.);
    let initial = (1., Offset::ZERO);
    assert_eq!(scene.state(), initial);
    scene.drag(Device::Touch, corner, inside);
    assert_eq!(scene.state(), initial);
    scene.pinch_or_rotate(
        [inside, inside + Offset::new(10., 0.)],
        [inside - Offset::new(10., 0.), inside + Offset::new(20., 0.)],
    );
    assert_eq!(scene.state(), initial);
    scene.pinch_or_rotate(
        [inside, inside + Offset::new(10., 0.)],
        [inside + Offset::new(5., 5.), inside - Offset::new(5., 5.)],
    );
    assert_eq!(scene.state(), initial);
    scene.drag(Device::Touch, inside, corner);
    assert_eq!(scene.state(), (1., Offset::new(-20., -20.)));
}

#[test]
fn a_drag_on_a_zero_size_unconstrained_child_remains_a_safe_noop() {
    let controller = TransformationController::new();
    let widget = InteractiveViewer::new(SizedBox::shrink())
        .constrained(false)
        .scale_enabled(false)
        .transformation_controller(controller.clone());
    let mut scene = Scene::new(controller, widget);
    scene.drag(Device::Touch, Offset::ZERO, Offset::new(20., 20.));
    assert_eq!(scene.state(), (1., Offset::ZERO));
}

#[test]
fn a_small_unconstrained_child_stays_at_unit_scale_with_the_viewport_larger_than_its_bounds() {
    let controller = TransformationController::new();
    let child = Widget::from(SizedBox::square(200.)).with_key(1174_u64);
    let widget = InteractiveViewer::new(child)
        .constrained(false)
        .min_scale(1.)
        .max_scale(1.)
        .transformation_controller(controller.clone());
    let mut scene = Scene::new(controller, widget);
    let tree = scene.runtime.tree();
    let id = tree.element_with_key(&1174_u64.into()).unwrap();
    let bounds = tree.element_bounds(id).unwrap();
    let child_center = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    scene.pinch_or_rotate(
        [
            child_center - Offset::new(10., 10.),
            child_center + Offset::new(10., 10.),
        ],
        [
            child_center - Offset::new(20., 20.),
            child_center + Offset::new(20., 20.),
        ],
    );
    assert_eq!(scene.state(), (1., Offset::ZERO));
}

#[test]
fn touch_and_mouse_still_get_all_callbacks_when_the_transform_does_not_change() {
    let controller = TransformationController::new();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let widget = viewer(&controller)
        .boundary_margin(EdgeInsets::ZERO)
        .scale_enabled(false)
        .on_interaction_start({
            let trace = trace.clone();
            move |_| trace.borrow_mut().push("start")
        })
        .on_interaction_update({
            let trace = trace.clone();
            move |_| trace.borrow_mut().push("update")
        })
        .on_interaction_end({
            let trace = trace.clone();
            move |_| trace.borrow_mut().push("end")
        });
    let mut scene = Scene::new(controller, widget);
    let edge = CENTER - Offset::new(100., 100.);
    let inside = edge + Offset::new(20., 20.);
    let verify = |scene: &Scene| {
        assert_eq!(scene.state(), (1., Offset::ZERO));
        let mut trace = trace.borrow_mut();
        assert_eq!(trace.first(), Some(&"start"));
        assert_eq!(trace.last(), Some(&"end"));
        assert!(trace.contains(&"update"));
        trace.clear();
    };
    scene.drag(Device::Touch, edge, inside);
    verify(&scene);
    scene.pinch_or_rotate(
        [inside, inside + Offset::new(10., 0.)],
        [inside - Offset::new(10., 0.), inside + Offset::new(20., 0.)],
    );
    verify(&scene);
    scene.drag(Device::Mouse, edge, inside);
    verify(&scene);
    scene.send_at(
        inside,
        Device::Mouse,
        Change::Hover,
        Signal::Scroll(physical(Offset::new(0., -20.))),
    );
    verify(&scene);
}

#[test]
fn a_started_pan_can_become_a_pinch_with_a_second_finger() {
    let controller = TransformationController::new();
    let mut scene = Scene::new(controller.clone(), viewer(&controller));
    scene.contact(1, CENTER, Change::Down);
    scene.contact(1, CENTER + Offset::new(5., 5.), Change::Move);
    assert!(scene.state().1.x > 0. && scene.state().1.y > 0.);
    scene.contact(2, CENTER - Offset::new(5., 5.), Change::Down);
    scene.contact(1, CENTER + Offset::new(25., 25.), Change::Move);
    scene.contact(2, CENTER - Offset::new(25., 25.), Change::Move);
    scene.time += Duration::from_millis(300);
    scene.contact(1, CENTER + Offset::new(25., 25.), Change::Up);
    scene.contact(2, CENTER - Offset::new(25., 25.), Change::Up);
    assert!(scene.state().0 > 1.);
}

#[test]
fn enclosing_tap_recognizer_defers_a_small_pinch_and_a_large_pinch_starts_at_one() {
    let controller = TransformationController::new();
    let updates = Rc::new(RefCell::new(Vec::new()));
    let child = InteractiveViewer::new(SizedBox::square(200.))
        .transformation_controller(controller.clone())
        .on_interaction_update({
            let updates = updates.clone();
            move |details| updates.borrow_mut().push(details.scale)
        });
    let mut scene = Scene::new(controller, GestureDetector::new(child).on_tap_up(|_| {}));
    let inside = CENTER - Offset::new(80., 80.);
    let start = [inside, inside + Offset::new(10., 0.)];
    scene.pinch_or_rotate(
        start,
        [inside - Offset::new(10., 0.), inside + Offset::new(20., 0.)],
    );
    assert_eq!(scene.state(), (1., Offset::ZERO));
    assert!(updates.borrow().is_empty(), "{:?}", updates.borrow());
    scene.pinch_or_rotate(
        start,
        [inside - Offset::new(38., 0.), inside + Offset::new(48., 0.)],
    );
    assert_eq!(updates.borrow().first(), Some(&1.));
    assert!(updates.borrow().last().is_some_and(|&scale| scale > 1.));
    assert!(scene.state().0 > 1.);
}

impl Scene {
    fn tick_after(&mut self, delta: Duration) {
        self.time += delta;
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(800., 600.)), self.time)
            .unwrap();
    }

    fn settle_inertia(&mut self) {
        for _ in 0..20 {
            self.tick_after(Duration::from_millis(100));
            if !self.runtime.frame_requested() {
                return;
            }
        }
        panic!("viewer did not settle after two seconds");
    }

    fn fling(&mut self, kind: Device, from: Offset, by: Offset, speed: f64) {
        let origin = self.time;
        let step = 1_000_000. * f64::from(by.x.hypot(by.y)) / (50. * speed);
        let mut last_frame = 0.;
        let send = |scene: &mut Scene, t: f64, at: Offset, change| {
            scene.runtime.handle_pointer_data_packet(
                VIEW,
                DPR,
                [PointerData {
                    view_id: VIEW,
                    device: 21,
                    pointer: 21,
                    kind,
                    physical_position: physical(at),
                    ..PointerData::new(change, origin + Duration::from_micros(t.round() as u64))
                }],
            );
        };
        let trackpad = kind == Device::Trackpad;
        send(
            self,
            0.,
            from,
            if trackpad {
                Change::PanZoomStart
            } else {
                Change::Down
            },
        );
        for i in 0..=50 {
            let fraction = i as f32 / 50.;
            let pan = Offset::new(by.x * fraction, by.y * fraction);
            let delta = if i == 0 {
                Offset::ZERO
            } else {
                Offset::new(by.x * 0.02, by.y * 0.02)
            };
            let (pos, change) = if trackpad {
                (
                    from,
                    Change::PanZoomUpdate {
                        physical_pan: physical(pan),
                        physical_pan_delta: physical(delta),
                        scale: 1.,
                        rotation: 0.,
                    },
                )
            } else {
                (from + pan, Change::Move)
            };
            send(self, step * f64::from(i), pos, change);
            let next = step * f64::from(i + 1);
            if next - last_frame > 16_000. {
                self.tick_after(Duration::from_micros((next - last_frame) as u64));
                last_frame = next;
            }
        }
        send(
            self,
            51. * step,
            if trackpad { from } else { from + by },
            if trackpad {
                Change::PanZoomEnd
            } else {
                Change::Up
            },
        );
        self.tick_after(Duration::ZERO);
    }
}

#[test]
fn an_oblique_fling_keeps_sliding_after_the_first_boundary() {
    let controller = TransformationController::new();
    let mut scene = Scene::new(controller.clone(), viewer(&controller));
    scene.fling(
        Device::Touch,
        CENTER - Offset::new(100., 100.),
        Offset::new(20., 15.),
        1000.,
    );
    let initial = scene.state().1;
    near(initial.x, 20.);
    near(initial.y, 15.);
    scene.tick_after(Duration::from_millis(10));
    let moved = scene.state().1;
    near(moved.x, 24.819_313);
    near(moved.y, 18.614_485);
    scene.tick_after(Duration::from_millis(60));
    let at_edge = scene.state().1;
    near(at_edge.x, 50.);
    near(at_edge.y, 37.647_404);
    scene.tick_after(Duration::from_millis(30));
    let slid = scene.state().1;
    near(slid.x, 50.);
    near(slid.y, 45.457_72);
    assert!(slid.y > at_edge.y && slid.y < 50.);
    scene.tick_after(Duration::from_millis(20));
    // Flutter's y at 120ms is 49.999999999787256, indistinguishable
    // from the exact boundary at the retained f32 coordinate resolution.
    near(scene.state().1.y, 50.);
    scene.settle_inertia();
    let corner = scene.state().1;
    near(corner.x, 50.);
    near(corner.y, 50.);
}

#[test]
fn trackpad_scaling_inertia_uses_the_reference_curve_and_stops() {
    let controller = TransformationController::new();
    let mut scene = Scene::new(
        controller.clone(),
        viewer(&controller).trackpad_scroll_causes_scale(true),
    );
    scene.fling(Device::Trackpad, CENTER, Offset::new(0., -100.), 3000.);
    near(scene.state().0, 1.648_721_3);
    scene.tick_after(Duration::from_millis(80));
    near(scene.state().0, 1.796_683_8);
    scene.settle_inertia();
    near(scene.state().0, 1.998_451);
    let settled = scene.state();
    scene.tick_after(Duration::from_secs(10));
    assert_eq!(scene.state(), settled);
}

#[test]
fn the_fling_friction_coefficient_changes_the_end_translation() {
    let at = CENTER - Offset::new(40., 40.);
    let mut ends = Vec::new();
    for coefficient in [None, Some(0.01)] {
        let controller = TransformationController::new();
        let mut viewer = InteractiveViewer::new(SizedBox::square(2000.))
            .constrained(false)
            .transformation_controller(controller.clone());
        if let Some(coefficient) = coefficient {
            viewer = viewer.interaction_end_friction_coefficient(coefficient);
        }
        let mut scene = Scene::new(controller, SizedBox::square(200.).child(viewer));
        scene.fling(Device::Touch, at, Offset::new(0., -50.), 100.);
        scene.settle_inertia();
        ends.push(scene.state().1.y);
    }
    assert!(ends[0] < -58. && ends[1] < ends[0], "{ends:?}");
}

#[test]
fn a_pinch_centers_the_zoomed_out_child_from_the_corner_with_or_without_axis_lock() {
    use incular_widgets::PanAxis;

    let edge = CENTER - Offset::new(100., 100.);
    for axis in [PanAxis::Free, PanAxis::Aligned] {
        let controller = TransformationController::new();
        let widget = viewer(&controller).min_scale(0.1).pan_axis(axis);
        let mut scene = Scene::new(controller, widget);
        if axis == PanAxis::Free {
            scene.fling(Device::Touch, edge, Offset::new(20., 15.), 1000.);
            scene.settle_inertia();
        } else {
            scene.fling(Device::Touch, edge, Offset::new(20., 0.), 1000.);
            scene.settle_inertia();
            scene.tick_after(Duration::from_secs(5));
            scene.fling(
                Device::Touch,
                edge + Offset::new(50., 0.),
                Offset::new(0., 15.),
                1000.,
            );
            scene.settle_inertia();
        }
        let corner_translation = scene.state().1;
        near(corner_translation.x, 50.);
        near(corner_translation.y, 50.);
        let child_center = CENTER + corner_translation;
        scene.pinch_or_rotate(
            [
                child_center - Offset::new(40., 0.),
                child_center + Offset::new(40., 0.),
            ],
            [
                child_center - Offset::new(10., 0.),
                child_center + Offset::new(10., 0.),
            ],
        );
        scene.settle_inertia();
        let (scale, moved) = scene.state();
        assert!(scale < 1.);
        assert!(moved.x > 0. && moved.x < 50.);
        assert!(moved.y > 0. && moved.y < 50.);
        near(moved.x, moved.y);

        let focus = child_center - Offset::new(40., 0.);
        let scene_before = scene.controller.to_scene(focus - edge);
        scene.pinch_or_rotate(
            [focus - Offset::new(10., 0.), focus + Offset::new(10., 0.)],
            [focus - Offset::new(11., 0.), focus + Offset::new(11., 0.)],
        );
        scene.settle_inertia();
        let after = scene.controller.to_scene(focus - edge);
        assert!(
            (after.x - scene_before.x).abs() <= 1.,
            "{axis:?}: {after:?} from {scene_before:?}"
        );
        assert!(
            (after.y - scene_before.y).abs() <= 1.,
            "{axis:?}: {after:?} from {scene_before:?}"
        );
    }
}

#[test]
fn repeated_flings_keep_one_inertia_controller_until_unmount() {
    use incular_widgets::internal::RenderKind;

    #[cfg(debug_assertions)]
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    #[cfg(debug_assertions)]
    let events = Rc::new(RefCell::new(Vec::new()));
    #[cfg(debug_assertions)]
    let _subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.library == "animation" && event.class_name == "AnimationController" {
                events.borrow_mut().push(event);
            }
        }
    });

    let controller = TransformationController::new();
    let build = |factor| {
        viewer(&controller)
            .boundary_margin(EdgeInsets::all(f32::INFINITY))
            .scale_factor(factor)
    };
    let mut scene = Scene::new(controller.clone(), build(200.));
    let tickers = |scene: &Scene| {
        let tree = scene.runtime.tree();
        let mut pending = vec![tree.root().unwrap()];
        let mut result = Vec::new();
        while let Some(element) = pending.pop() {
            if let Some(RenderKind::AnimationTicker { controller, .. }) = tree
                .render_id(element)
                .and_then(|id| tree.render_object_kind(id))
            {
                result.push(controller.clone());
            }
            pending.extend_from_slice(tree.children(element).unwrap_or_default());
        }
        result
    };
    let before = tickers(&scene);
    assert_eq!(before.len(), 1);
    #[cfg(debug_assertions)]
    assert_eq!(events.borrow().len(), 1);
    let root = scene.runtime.tree().root().unwrap();
    for iteration in 0..10 {
        if iteration == 5 {
            scene
                .runtime
                .schedule_update(root, Center::new(build(100.)).into())
                .unwrap();
            scene.tick_after(Duration::ZERO);
        }
        scene.fling(Device::Touch, CENTER, Offset::new(0., -100.), 3000.);
        scene.tick_after(Duration::ZERO);
        assert_eq!(tickers(&scene), before);
    }
    scene.settle_inertia();
    assert_eq!(tickers(&scene), before);
    assert!(!scene.runtime.frame_requested());
    #[cfg(debug_assertions)]
    assert_eq!(
        events.borrow().len(),
        1,
        "no inertia allocation on a fling or rebuild"
    );

    // Remove the viewer while it is still moving. Even the inspector's
    // retained handle must see the original controller disposed once.
    scene.fling(Device::Touch, CENTER, Offset::new(0., -100.), 3000.);
    scene.tick_after(Duration::ZERO);
    assert!(before[0].is_active());
    scene
        .runtime
        .schedule_update(root, Center::new(SizedBox::square(10.)).into())
        .unwrap();
    scene.tick_after(Duration::ZERO);
    assert!(tickers(&scene).is_empty());
    assert!(before[0].is_disposed());
    let retired = controller.value();
    scene.tick_after(Duration::from_secs(1));
    assert_eq!(controller.value(), retired);
    #[cfg(debug_assertions)]
    {
        let events = events.borrow();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, ObjectEventKind::Created);
        assert_eq!(events[1].kind, ObjectEventKind::Disposed);
        assert_eq!(events[0].id, events[1].id);
    }
}

#[test]
fn internally_owned_viewer_transform_survives_descriptor_updates() {
    use std::cell::Cell;

    let reported = Rc::new(Cell::new(None::<incular_core::Rect>));
    let build = |pan_enabled| {
        let reported = reported.clone();
        SizedBox::new().width(200.).height(200.).child(
            InteractiveViewer::builder(move |_, viewport| {
                reported.set(Some(viewport.bounds()));
                SizedBox::square(1000.).into()
            })
            .pan_enabled(pan_enabled)
            .boundary_margin(EdgeInsets::all(f32::INFINITY)),
        )
    };
    let mut scene = Scene::new(TransformationController::new(), build(true));
    let initial = reported.get().unwrap();
    assert_eq!(initial.origin, Offset::ZERO);
    assert_eq!(initial.size, Size::new(200., 200.));
    scene.scroll(Device::Mouse, Offset::new(0., -100.));
    let zoomed = reported.get().unwrap();
    near(zoomed.origin.x, 39.346935);
    near(zoomed.size.width, 121.30613);

    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .schedule_update(root, Center::new(build(false)).into())
        .unwrap();
    scene.frame();
    assert_eq!(reported.get(), Some(zoomed));
}

#[test]
fn an_active_fling_survives_a_viewer_configuration_change() {
    let controller = TransformationController::new();
    let build = |factor| {
        viewer(&controller)
            .boundary_margin(EdgeInsets::all(f32::INFINITY))
            .scale_factor(factor)
    };
    let mut scene = Scene::new(controller.clone(), build(200.));
    scene.fling(Device::Touch, CENTER, Offset::new(0., -100.), 3000.);
    scene.tick_after(Duration::ZERO);
    let at_release = scene.state().1.y;
    assert!(at_release < 0.);

    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .schedule_update(root, Center::new(build(100.)).into())
        .unwrap();
    scene.tick_after(Duration::ZERO);
    scene.tick_after(Duration::from_millis(20));
    assert!(scene.state().1.y < at_release);
    scene.settle_inertia();
    let settled = scene.state().1;
    scene.tick_after(Duration::from_secs(10));
    assert_eq!(scene.state().1, settled);
    assert!(!scene.runtime.frame_requested());
}

#[test]
fn cloned_immutable_viewer_descriptors_own_independent_transforms() {
    use incular_core::Transform;
    use incular_widgets::{Row, TextDirection, internal::RenderKind};

    let viewer: Widget = InteractiveViewer::new(SizedBox::square(200.))
        .boundary_margin(EdgeInsets::all(f32::INFINITY))
        .into();
    let build = |both| {
        let branch = |key| Widget::from(SizedBox::square(200.).child(viewer.clone())).with_key(key);
        let second = branch(54_002_u64);
        SizedBox::new().width(400.).height(200.).child(
            Row::new(if both {
                vec![branch(54_001_u64), second]
            } else {
                vec![second]
            })
            .text_direction(TextDirection::Ltr),
        )
    };
    let transform = |scene: &Scene, key| -> Transform {
        let tree = scene.runtime.tree();
        let mut stack = vec![tree.element_with_key(&key).unwrap()];
        while let Some(element) = stack.pop() {
            if let Some(RenderKind::Transform { transform, .. }) = tree
                .render_id(element)
                .and_then(|id| tree.render_object_kind(id))
            {
                return *transform;
            }
            stack.extend_from_slice(tree.children(element).unwrap_or_default());
        }
        panic!("viewer transform missing");
    };
    let left = || 54_001_u64.into();
    let right = || 54_002_u64.into();
    let scale_of = |value: Transform| value.to_kurbo().as_coeffs()[0] as f32;
    let mut scene = Scene::new(TransformationController::new(), build(true));
    assert_eq!(transform(&scene, left()), Transform::IDENTITY);
    assert_eq!(transform(&scene, right()), Transform::IDENTITY);

    let wheel = |scene: &mut Scene, x, delta| {
        scene.send_at(
            Offset::new(x, 300.),
            Device::Mouse,
            Change::Hover,
            Signal::Scroll(physical(Offset::new(0., delta))),
        );
    };
    wheel(&mut scene, 300., -100.);
    let zoomed = transform(&scene, left());
    near(scale_of(zoomed), 1.6487213);
    assert_eq!(transform(&scene, right()), Transform::IDENTITY);
    wheel(&mut scene, 500., -200.);
    assert_eq!(transform(&scene, left()), zoomed);
    near(scale_of(transform(&scene, right())), 2.5);

    let root = scene.runtime.tree().root().unwrap();
    scene
        .runtime
        .schedule_update(root, Center::new(build(false)).into())
        .unwrap();
    scene.frame();
    near(scale_of(transform(&scene, right())), 2.5);
    wheel(&mut scene, 300., 100.);
    near(scale_of(transform(&scene, right())), 1.5163267);
}

#[test]
fn shared_pointer_scroll_routes_pan_scale_and_wheel_exactly_once() {
    use incular_core::{InputEvent, PointerScrollEvent};

    let controller = TransformationController::new();
    let records = Rc::new(RefCell::new(Vec::new()));
    let observed = records.clone();
    let child = Listener::new(viewer(&controller)).on_pointer_signal(move |event| {
        observed.borrow_mut().push(event);
    });
    let mut scene = Scene::new(controller, child);
    let send = |scene: &mut Scene, sample| {
        let _ = scene
            .runtime
            .handle_input(InputEvent::PointerScroll(sample));
        scene.frame();
    };
    send(
        &mut scene,
        PointerScrollEvent::new(CENTER, Offset::new(0., -200.), Device::Mouse),
    );
    assert_eq!(scene.state(), (2.5, Offset::new(-150., -150.)));
    // Browser-delivered inertia is ordinary additional discrete scroll.
    // There is no synthetic gesture/inertia for either the first or later sample.
    for delta in [
        Offset::new(13.25, -6.5),
        Offset::new(4.5, 2.25),
        Offset::new(0.75, -0.25),
    ] {
        send(
            &mut scene,
            PointerScrollEvent::new(CENTER, delta, Device::Trackpad),
        );
    }
    near(scene.state().0, 2.5);
    near(scene.state().1.x, -168.5);
    near(scene.state().1.y, -145.5);
    let before = scene.state();
    let mut pinch = PointerScrollEvent::new(CENTER, Offset::new(99., -40.), Device::Trackpad);
    pinch.scale = Some(0.8);
    pinch.device = 9;
    send(&mut scene, pinch);
    near(scene.state().0, before.0 * 0.8);
    let after_pinch = scene.state();
    for _ in 0..10 {
        scene.frame();
    }
    assert_eq!(scene.state(), after_pinch, "no extra synthesized inertia");
    let trace = records.borrow();
    assert_eq!(trace.len(), 5);
    assert_eq!(trace[1].kind, Device::Trackpad);
    assert_eq!(trace[1].scroll_delta, Offset::new(13.25, -6.5));
    assert_eq!(trace[4].device, 9);
    assert_eq!(trace[4].scale_signal, Some(0.8));
    assert_eq!(trace[4].scroll_delta, Offset::ZERO);
    drop(trace);
    let settled = scene.state();
    pinch.scale = Some(f32::NAN);
    send(&mut scene, pinch);
    assert_eq!(scene.state(), settled);
    assert_eq!(records.borrow().len(), 5);
}
