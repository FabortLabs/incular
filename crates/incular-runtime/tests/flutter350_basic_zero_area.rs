//! Basic single-child widgets in a zero-area Flutter 3.50 view.

use incular_config::Constraints;
use incular_core::Size;
use incular_platform::{PhysicalSize, PlatformEvent, WindowMetrics};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Builder, Center, CustomPaint, Directionality, LimitedBox, Offstage, Padding,
    Placeholder, RawImage, SizedBox, TextDirection, Widget, internal::Key,
};

fn zero_area(child: Widget) {
    let key = Key::Value(350);
    let child = child.with_key(key.clone());
    let view = Directionality::new(TextDirection::Ltr, Center::new(child));
    let mut runtime = Runtime::new(view.into()).unwrap();
    runtime.run_frame(Constraints::tight(Size::ZERO)).unwrap();
    let tree = runtime.tree();
    let element = tree
        .element_with_key(&key)
        .expect("first frame mounts widget");
    assert_eq!(tree.element_bounds(element).unwrap().size, Size::ZERO);
}

#[test]
fn limited_box_under_zero_area_center() {
    zero_area(LimitedBox::new(Placeholder::new()).into());
}

#[test]
fn padding_larger_than_the_view_does_not_force_a_positive_size() {
    zero_area(Padding::all(5., Placeholder::new()).into());
}

#[test]
fn offstage_under_zero_area_center() {
    zero_area(Offstage::new(Placeholder::new()).into());
}

#[test]
fn raw_image_without_backing_image_under_zero_area_center() {
    zero_area(RawImage::new().into());
}

#[test]
fn builder_mounts_its_placeholder_in_a_zero_area_view() {
    zero_area(Builder::new(|_| Placeholder::new().into()).into());
}

#[test]
fn align_and_sized_box_track_a_zero_area_physical_view() {
    for child in [
        Widget::from(Align::builder().child(Placeholder::new()).build()),
        SizedBox::new().child(Placeholder::new()).into(),
    ] {
        let key = Key::Value(351);
        let view =
            Directionality::new(TextDirection::Ltr, Center::new(child.with_key(key.clone())));
        let mut runtime = Runtime::new(view.into()).unwrap();
        let mut original_element = None;
        for (width, height) in [(0, 0), (800, 600), (0, 0)] {
            let _ = runtime.handle_platform_event(PlatformEvent::Metrics(WindowMetrics::new(
                PhysicalSize::new(width, height),
                1.,
            )));
            let expected = Size::new(width as f32, height as f32);
            assert_eq!(runtime.environment().viewport, expected);
            runtime
                .run_frame(Constraints::tight(runtime.environment().viewport))
                .unwrap();
            let tree = runtime.tree();
            let element = tree.element_with_key(&key).unwrap();
            assert_eq!(*original_element.get_or_insert(element), element);
            assert_eq!(tree.element_bounds(element).unwrap().size, expected);
        }
    }
}

#[test]
fn baseline_driven_by_physical_view_metrics_survives_zero_area() {
    use incular_text::TextBaseline;
    use incular_widgets::{Baseline, internal::RenderKind};

    let key = Key::Value(180);
    let baseline = Widget::from(
        Baseline::new(180., Placeholder::new()).baseline_type(TextBaseline::Alphabetic),
    )
    .with_key(key.clone());
    let scene = Directionality::new(TextDirection::Ltr, Center::new(baseline));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let mut identity = None;
    for (width, height, expected) in [
        (0, 0, Size::ZERO),
        (800, 600, Size::new(800., 180.)),
        (0, 0, Size::ZERO),
    ] {
        runtime.handle_platform_event(PlatformEvent::Metrics(WindowMetrics::new(
            PhysicalSize::new(width, height),
            1.,
        )));
        runtime
            .run_frame(Constraints::tight(runtime.environment().viewport))
            .unwrap();
        let tree = runtime.tree();
        let element = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(
            *identity.get_or_insert((element, render)),
            (element, render)
        );
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::Baseline {
                baseline: 180.,
                baseline_type: TextBaseline::Alphabetic
            })
        ));
        assert_eq!(tree.element_bounds(element).unwrap().size, expected);
    }
}

#[test]
fn childless_center_can_mount_inside_a_list_with_an_unbounded_main_axis() {
    use incular_widgets::ListView;

    let key = Key::Value(409);
    let child = Widget::from(Center::empty()).with_key(key.clone());
    let scene = Directionality::new(TextDirection::Ltr, ListView::new([child]));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    let tree = runtime.tree();
    let element = tree.element_with_key(&key).unwrap();
    // The list constrains the cross axis but its child may shrink-wrap
    // the unbounded main axis to zero.
    assert_eq!(
        tree.element_bounds(element).unwrap().size,
        Size::new(800., 0.)
    );
}

#[test]
fn center_with_a_placeholder_accepts_zero_physical_view_size() {
    let key = Key::Value(418);
    let element = Widget::from(Center::new(Placeholder::new())).with_key(key.clone());
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, element).into()).unwrap();
    runtime.handle_platform_event(PlatformEvent::Metrics(WindowMetrics::new(
        PhysicalSize::new(0, 0),
        1.,
    )));
    assert_eq!(runtime.environment().viewport, Size::ZERO);
    runtime
        .run_frame(Constraints::tight(runtime.environment().viewport))
        .unwrap();
    let tree = runtime.tree();
    let center = tree.element_with_key(&key).unwrap();
    assert_eq!(tree.element_bounds(center).unwrap().size, Size::ZERO);
    assert_eq!(
        tree.element_bounds(tree.children(center).unwrap()[0])
            .unwrap()
            .size,
        Size::ZERO
    );
}

#[test]
fn empty_custom_paint_completes_a_frame_in_a_zero_sized_physical_view() {
    use std::{cell::Cell, rc::Rc};

    let key = Key::Value(214);
    let child =
        Widget::from(CustomPaint::new(Size::ZERO, DisplayList::new())).with_key(key.clone());
    let scene = Directionality::new(TextDirection::Ltr, Center::new(child));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let errors = Rc::new(Cell::new(0));
    let observed = errors.clone();
    runtime.observe_runtime_error(move |_| observed.set(observed.get() + 1));
    let mut initial = None;
    for (physical, scale, offset) in [
        (PhysicalSize::new(0, 0), 1., incular_core::Offset::ZERO),
        (
            PhysicalSize::new(1600, 1200),
            2.,
            incular_core::Offset::new(400., 300.),
        ),
        (PhysicalSize::new(0, 0), 2., incular_core::Offset::ZERO),
    ] {
        let _ = runtime
            .handle_platform_event(PlatformEvent::Metrics(WindowMetrics::new(physical, scale)));
        let logical = Size::new(
            physical.width as f32 / scale as f32,
            physical.height as f32 / scale as f32,
        );
        assert_eq!(runtime.environment().viewport, logical);
        let (display, _) = runtime
            .run_frame(Constraints::tight(runtime.environment().viewport))
            .unwrap();
        // Moving the painter draws it through a translation slot; expanding
        // applies the slot table so only transforms remain.
        assert!(
            display.expanded().commands().iter().all(|cmd| matches!(
                cmd,
                incular_rendering::PaintCommand::PushTransform { .. }
                    | incular_rendering::PaintCommand::PopTransform
            )),
            "empty painter must not introduce any ink or clip"
        );
        let tree = runtime.tree();
        let element = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(*initial.get_or_insert((element, render)), (element, render));
        let bounds = tree.element_bounds(element).unwrap();
        assert_eq!((bounds.origin, bounds.size), (offset, Size::ZERO));
        assert_eq!(errors.get(), 0);
    }
}

#[test]
fn stack_with_a_placeholder_tracks_the_physical_view_from_zero_and_back() {
    use incular_widgets::Stack;
    use std::{cell::Cell, rc::Rc};

    let stack = Key::Value(760);
    let placeholder = Key::Value(761);
    let contents = Widget::from(Stack::new([
        Widget::from(Placeholder::new()).with_key(placeholder.clone())
    ]))
    .with_key(stack.clone());
    let scene = Directionality::new(TextDirection::Ltr, Center::new(contents));
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let errors = Rc::new(Cell::new(0));
    let observed = errors.clone();
    runtime.observe_runtime_error(move |_| observed.set(observed.get() + 1));
    let mut identities = None;
    for (physical, ratio, expected) in [
        (PhysicalSize::new(0, 0), 1., Size::ZERO),
        (PhysicalSize::new(1600, 1200), 2., Size::new(800., 600.)),
        (PhysicalSize::new(0, 0), 2., Size::ZERO),
    ] {
        runtime.handle_platform_event(PlatformEvent::Metrics(WindowMetrics::new(physical, ratio)));
        assert_eq!(runtime.environment().viewport, expected);
        runtime
            .run_frame(Constraints::tight(runtime.environment().viewport))
            .unwrap();
        let tree = runtime.tree();
        let ids = [&stack, &placeholder].map(|key| {
            let element = tree.element_with_key(key).expect("retained layout child");
            let bounds = tree.element_bounds(element).unwrap();
            assert_eq!(bounds.size, expected);
            assert_eq!(bounds.origin, incular_core::Offset::ZERO);
            (element, tree.render_id(element).unwrap())
        });
        assert_eq!(*identities.get_or_insert(ids), ids);
        assert_eq!(errors.get(), 0);
    }
}
