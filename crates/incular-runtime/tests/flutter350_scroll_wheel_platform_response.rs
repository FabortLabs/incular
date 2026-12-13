//! Host fallback for pinned Flutter 3.50.0 Scrollable pointer signals.

use incular_config::{Axis, Constraints, TargetPlatform};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PointerDeviceKind,
    Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, RawPointerEvent, ScrollBehavior, ScrollConfiguration,
    ScrollController, ScrollPhysics, SizedBox, Sliver, SliverToBoxAdapter, TextDirection,
};

const PLATFORMS: [TargetPlatform; 6] = [
    TargetPlatform::Android,
    TargetPlatform::Fuchsia,
    TargetPlatform::Ios,
    TargetPlatform::Linux,
    TargetPlatform::MacOs,
    TargetPlatform::Windows,
];

fn scene(platform: TargetPlatform, axis: Axis, scrollable: bool) -> (Runtime, ScrollController) {
    let controller = ScrollController::new();
    let content = match axis {
        Axis::Horizontal => SizedBox::new().width(2000.),
        Axis::Vertical => SizedBox::new().height(2000.),
    };
    let sliver: Box<dyn Sliver> = Box::new(SliverToBoxAdapter::new(content));
    let mut viewport = CustomScrollView::new([sliver])
        .controller(controller.clone())
        .scroll_direction(axis);
    if !scrollable {
        viewport = viewport.physics(ScrollPhysics::clamping().never_scrollable());
    }
    let scoped =
        ScrollConfiguration::new(viewport).behavior(ScrollBehavior::new().platform(platform));
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scoped).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    (runtime, controller)
}

fn wheel(y: f32) -> RawPointerEvent {
    RawPointerEvent::scroll(
        1,
        1,
        PointerDeviceKind::Mouse,
        Offset::new(400., 300.),
        Offset::new(0., y),
        Instant::now(),
    )
}

#[test]
fn disabled_scroll_physics_report_the_platform_may_scroll_on_every_platform() {
    for platform in PLATFORMS {
        let (mut runtime, controller) = scene(platform, Axis::Vertical, false);
        let mut responses = Vec::new();
        assert!(controller.max_offset() > 0., "{platform:?}");
        assert!(
            !runtime.handle_pointer_scroll_with_platform_response(wheel(20.), |allowed| responses
                .push(allowed))
        );
        assert_eq!(responses, [true], "{platform:?}");
        assert_eq!(controller.offset(), 0.);
    }
}

#[test]
fn the_host_gets_one_handled_and_one_default_response_on_every_platform() {
    for platform in PLATFORMS {
        let (mut runtime, controller) = scene(platform, Axis::Horizontal, true);
        let shift = KeyboardKey::Named(NamedKey::Shift);
        let mut down = KeyboardEvent::key_down(shift.clone(), Code::ShiftLeft);
        down.modifiers = Modifiers::SHIFT;
        let _ = runtime.handle_input(InputEvent::Key(down));
        let mut responses = Vec::new();
        assert!(
            runtime.handle_pointer_scroll_with_platform_response(wheel(10.), |allowed| responses
                .push(allowed))
        );
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_up(
            shift,
            Code::ShiftLeft,
        )));
        runtime
            .run_frame(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        assert_eq!(controller.offset(), 10.);
        assert!(
            !runtime.handle_pointer_scroll_with_platform_response(wheel(20.), |allowed| responses
                .push(allowed))
        );
        assert_eq!(controller.offset(), 10.);
        assert_eq!(responses, [false, true], "{platform:?}");
    }
}
