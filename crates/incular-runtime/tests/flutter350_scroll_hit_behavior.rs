use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, GestureDetector, GridView, HitTestBehavior, ListView,
    ListWheelScrollView, PageView, Positioned, RawPointerEvent, ScrollController,
    SingleChildScrollView, SizedBox, Sliver, Stack, TextDirection, WheelChildDelegate, Widget,
    internal::{ElementId, WidgetTree},
};

fn tap(runtime: &mut Runtime, point: Offset) {
    let now = Instant::now();
    for (phase, buttons, time) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON, now),
        (PointerPhase::Up, 0, now + Duration::from_millis(1)),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            buttons,
            point,
            phase,
            time,
        ));
    }
}

fn mount_layered(top: Widget) -> (Runtime, Rc<Cell<bool>>) {
    let tapped = Rc::new(Cell::new(false));
    let observed = tapped.clone();
    let back = GestureDetector::new(SizedBox::new().height(300.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move || observed.set(true));
    let stack = Stack::new([Positioned::fill(back), Positioned::fill(top)]);
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, stack).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    (runtime, tapped)
}

#[test]
fn a_translucent_empty_scroll_view_passes_taps_to_the_widget_behind() {
    let view = SingleChildScrollView::new(SizedBox::shrink())
        .hit_test_behavior(HitTestBehavior::Translucent);
    let (mut runtime, tapped) = mount_layered(view.into());
    tap(&mut runtime, Offset::new(400., 300.));
    assert!(tapped.get());
}

#[test]
fn the_default_opaque_scroll_view_does_not_pass_its_empty_surface_through() {
    let view = SingleChildScrollView::new(SizedBox::shrink());
    let (mut runtime, tapped) = mount_layered(view.into());
    tap(&mut runtime, Offset::new(400., 300.));
    assert!(!tapped.get());
}

fn scroll_policy(tree: &WidgetTree, node: ElementId) -> Option<HitTestBehavior> {
    tree.scroll_hit_test_behavior(node).or_else(|| {
        tree.children(node)?
            .iter()
            .find_map(|&child| scroll_policy(tree, child))
    })
}

#[test]
fn every_scroll_view_forwards_its_configured_hit_behavior() {
    for policy in [HitTestBehavior::Translucent, HitTestBehavior::Opaque] {
        let views: [Widget; 6] = [
            SingleChildScrollView::new(SizedBox::shrink())
                .hit_test_behavior(policy)
                .into(),
            CustomScrollView::new(Vec::<Box<dyn Sliver>>::new())
                .hit_test_behavior(policy)
                .into(),
            ListView::new(Vec::<Widget>::new())
                .hit_test_behavior(policy)
                .into(),
            GridView::extent(1., Vec::<Widget>::new())
                .hit_test_behavior(policy)
                .into(),
            PageView::new(Vec::<Widget>::new())
                .hit_test_behavior(policy)
                .into(),
            ListWheelScrollView::new(
                ScrollController::new(),
                10.,
                WheelChildDelegate::children(Vec::<Widget>::new()),
            )
            .hit_test_behavior(policy)
            .into(),
        ];
        for (index, view) in views.into_iter().enumerate() {
            let (mut runtime, tapped) = mount_layered(view);
            let tree = runtime.tree();
            assert_eq!(
                scroll_policy(tree, tree.root().unwrap()),
                Some(policy),
                "view {index}"
            );
            tap(&mut runtime, Offset::new(400., 300.));
            assert_eq!(
                tapped.get(),
                policy == HitTestBehavior::Translucent,
                "view {index}"
            );
        }
    }
}

#[test]
fn a_blank_translucent_surface_can_drag_but_does_not_receive_wheel_signals() {
    let controller = ScrollController::new();
    let view = SingleChildScrollView::new(SizedBox::new().height(1200.))
        .controller(controller.clone())
        .hit_test_behavior(HitTestBehavior::Translucent);
    let (mut runtime, tapped) = mount_layered(view.into());
    let point = Offset::new(400., 400.);
    let _ = runtime.handle_input(InputEvent::ScrollAt {
        position: point,
        delta: Offset::new(0., 72.),
    });
    assert_eq!(controller.offset(), 0.);

    let now = Instant::now();
    for (phase, y, time) in [
        (PointerPhase::Down, 400., 0),
        (PointerPhase::Move, 320., 20),
        (PointerPhase::Move, 240., 40),
        (PointerPhase::Up, 240., 60),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(400., y),
            phase,
            now + Duration::from_millis(time),
        ));
        if time == 40 {
            assert_eq!(controller.offset(), 80.);
        }
    }
    assert!(!tapped.get());
}

#[test]
fn a_translucent_two_dimensional_scroll_surface_does_not_block_a_tap_behind_it() {
    use incular_config::TargetPlatform;
    use incular_widgets::{TwoDimensionalChildDelegate, TwoDimensionalScrollView};

    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        for policy in [HitTestBehavior::Translucent, HitTestBehavior::Opaque] {
            let delegate = TwoDimensionalChildDelegate::new(6, 6, |_| {
                Some(Widget::from(
                    SizedBox::new()
                        .width(200.)
                        .height(200.)
                        .child(SizedBox::new().width(50.).height(50.)),
                ))
            });
            let top = TwoDimensionalScrollView::new(delegate, 200., 200.).hit_test_behavior(policy);
            let (mut runtime, tapped) =
                mount_layered(Widget::environment_scope(platform, top.into()));
            tap(&mut runtime, Offset::new(400., 300.));
            assert_eq!(
                tapped.get(),
                policy == HitTestBehavior::Translucent,
                "{platform:?}, {policy:?}"
            );
        }
    }
}
