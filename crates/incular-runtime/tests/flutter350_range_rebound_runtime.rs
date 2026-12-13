use std::time::{Duration, Instant};

use incular_config::{Alignment, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Directionality, ListView, ScrollBehavior, ScrollConfiguration, ScrollController,
    ScrollPhysics, SizedBox, Widget,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn send_touch(runtime: &mut Runtime, phase: PointerPhase, y: f32, at: Instant) {
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Touch,
            position: Offset::new(400., y),
            phase,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                incular_core::PRIMARY_POINTER_BUTTON
            },
            button: (phase != PointerPhase::Move).then_some(incular_core::PRIMARY_POINTER_BUTTON),
            sample: incular_core::PointerSampleMetadata::default(),
        },
        at,
    );
}

#[test]
fn range_rebound_finishes_at_the_same_physical_frame_as_flutter() {
    let controller = ScrollController::new();
    let make = |two| {
        let items =
            (0..if two { 2 } else { 1 }).map(|_| Widget::box_(Size::new(100., 100.), Color::WHITE));
        let list = ListView::new(items).controller(controller.clone()).physics(
            ScrollPhysics::BOUNCING
                .always_scrollable()
                .range_maintaining(),
        );
        let sized = SizedBox::new().width(100.).height(100.).child(list);
        Widget::from(Directionality::new(
            TextDirection::Rtl,
            ScrollConfiguration::new(Align::new(Alignment::CENTER, sized))
                .behavior(ScrollBehavior::new().overscroll(false).scrollbars(false)),
        ))
    };
    let mut runtime = Runtime::new(make(true)).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: SIZE,
        scale_factor: 3.,
        ..Default::default()
    });
    runtime.set_platform_semantics_enabled(true);
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                start + Duration::from_millis(millis),
            )
            .unwrap();
    };
    frame(&mut runtime, 0);
    let root = runtime.tree().root().unwrap();
    assert!(controller.jump_to(50.));
    frame(&mut runtime, 1);
    let input = |runtime: &mut Runtime, phase, y, millis| {
        send_touch(runtime, phase, y, start + Duration::from_millis(millis));
    };
    input(&mut runtime, PointerPhase::Down, 275., 100);
    frame(&mut runtime, 100);
    input(&mut runtime, PointerPhase::Move, 175., 200);
    frame(&mut runtime, 200);
    assert_eq!((controller.offset(), controller.max_offset()), (150., 100.));
    runtime.schedule_update(root, make(false)).unwrap();
    frame(&mut runtime, 200);
    assert_eq!((controller.offset(), controller.max_offset()), (50., 0.));
    input(&mut runtime, PointerPhase::Up, 175., 300);

    let expected = [
        50.,
        18.575_115,
        6.900_628_6,
        2.563_573_6,
        0.952_363_97,
        0.353_801_85,
        0.,
        0.,
    ];
    let mut scheduled = Vec::new();
    for (index, expected) in expected.into_iter().enumerate() {
        frame(&mut runtime, 400 + index as u64 * 100);
        assert!((controller.offset() - expected).abs() < 0.00005);
        assert_eq!(controller.is_scrolling(), index < 6);
        scheduled.push(runtime.frame_requested());
    }
    // Incular consumes its terminal scroll/semantics work in the
    // settling frame. In particular a disabled scrollbar must not
    // leave an idle fade timer requesting redraws.
    assert_eq!(
        scheduled,
        [true, true, true, true, true, true, false, false]
    );
}

#[test]
fn holding_edge_overscroll_preserves_geometry_without_repainting_until_release() {
    use incular_config::TargetPlatform;
    use incular_widgets::{CustomScrollView, Sliver, SliverToBoxAdapter};

    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let controller = ScrollController::new();
        let content =
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.))) as Box<dyn Sliver>;
        let scroll = CustomScrollView::new([content]).controller(controller.clone());
        let widget = Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(scroll)
                .behavior(ScrollBehavior::new().platform(platform).scrollbars(false)),
        );
        let mut runtime = Runtime::new(widget.into()).unwrap();
        runtime.set_environment(RuntimeEnvironment {
            viewport: SIZE,
            scale_factor: 3.,
            ..Default::default()
        });
        runtime.set_platform_semantics_enabled(true);
        let start = Instant::now();
        let frame = |runtime: &mut Runtime, millis| {
            runtime
                .run_frame_at(
                    Constraints::tight(SIZE),
                    start + Duration::from_millis(millis),
                )
                .unwrap();
        };
        frame(&mut runtime, 0);
        let input = |runtime: &mut Runtime, phase, y, millis| {
            send_touch(runtime, phase, y, start + Duration::from_millis(millis));
        };
        input(&mut runtime, PointerPhase::Down, 300., 1);
        input(&mut runtime, PointerPhase::Move, 500., 1);
        input(&mut runtime, PointerPhase::Up, 500., 1);
        assert_eq!(controller.offset(), -200.);
        frame(&mut runtime, 1);
        frame(&mut runtime, 11);
        let held = controller.offset();
        assert!((-200. ..0.).contains(&held));
        input(&mut runtime, PointerPhase::Down, 300., 11);
        frame(&mut runtime, 111);
        assert_eq!(controller.offset(), held);
        assert!(!runtime.frame_requested());
        input(&mut runtime, PointerPhase::Up, 300., 111);
        let mut samples = Vec::new();
        for n in 1..=5 {
            frame(&mut runtime, 111 + n * 60_000);
            samples.push((controller.offset(), runtime.frame_requested()));
            if !runtime.frame_requested() {
                break;
            }
        }
        // A stationary follow-up frame is not needed by the native host.
        assert_eq!(samples, [(held, true), (0., false)], "{platform:?}");
    }
}
