//! state_setting_in_scrollables_test.dart:84, real tap and retained relayout.
use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::Curve;
use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, DecoratedBox, Directionality, GestureDetector, LayoutBuilder, ListView,
    ScrollBehavior, ScrollConfiguration, ScrollController, SizedBox, Widget,
};

fn row() -> DecoratedBox {
    DecoratedBox::new(SizedBox::new().height(200.))
        .decoration(BoxDecoration::new().color(Color::TRANSPARENT))
}

fn verify_same_turn_scroll(notify_configuration: bool) {
    let controller = ScrollController::new();
    let revision = Rc::new(Cell::new(0));
    let builds = Rc::new(Cell::new(0));
    let root = Directionality::new(
        TextDirection::Ltr,
        Widget::stateful_builder(revision.clone(), {
            let (controller, revision, builds) =
                (controller.clone(), revision.clone(), builds.clone());
            move |_| {
                let current = revision.get();
                let (controller, revision, builds) =
                    (controller.clone(), revision.clone(), builds.clone());
                LayoutBuilder::new(move |_, constraints| {
                    assert_eq!(constraints, Constraints::tight(Size::new(800., 600.)));
                    builds.set(builds.get() + 1);
                    let first = GestureDetector::new(row()).on_tap({
                        let (controller, revision) = (controller.clone(), revision.clone());
                        move || {
                            revision.set(1);
                            assert!(controller.animate_to(
                                200.,
                                Duration::from_millis(500),
                                Curve::Linear
                            ));
                        }
                    });
                    let list = ListView::new(
                        std::iter::once(Widget::from(first))
                            .chain((1..6).map(|_| Widget::from(row()))),
                    )
                    .controller(controller.clone());
                    // The original reuses its constant behavior. The
                    // second control also changes an inert color to send
                    // a real inherited notification to the mounted list.
                    let color = if notify_configuration && current != 0 {
                        Color::BLACK
                    } else {
                        Color::WHITE
                    };
                    let behavior = ScrollBehavior::new()
                        .platform(TargetPlatform::Android)
                        .glow_color(color);
                    ScrollConfiguration::new(Widget::from(list).with_key("animated list"))
                        .behavior(behavior)
                        .into()
                })
                .rebuild_key(current)
                .into()
            }
        }),
    );
    let start = Instant::now();
    let mut runtime = Runtime::new(root.into()).unwrap();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                start + Duration::from_millis(millis),
            )
            .unwrap();
    };
    frame(&mut runtime, 0);
    assert_eq!(controller.offset(), 0.);
    assert_eq!(controller.max_offset(), 600.);
    let list_key = "animated list".into();
    let initial_list = runtime.tree().element_with_key(&list_key).unwrap();
    let initial_builds = builds.get();

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input_at(
            InputEvent::Pointer {
                phase,
                position: Offset::new(400., 100.),
            },
            start,
        );
    }
    assert_eq!(revision.get(), 1, "the real tap must schedule the rebuild");
    frame(&mut runtime, 0);
    assert!(builds.get() > initial_builds);
    assert_eq!(
        runtime.tree().element_with_key(&list_key),
        Some(initial_list)
    );
    for index in 1..=4 {
        frame(&mut runtime, 125 * index);
        assert_eq!(controller.offset(), 50. * index as f32, "quarter {index}");
    }
    frame(&mut runtime, 516);
    assert_eq!(controller.offset(), 200.);
    assert!(!controller.is_scrolling());
    assert_eq!(
        runtime.tree().element_with_key(&list_key),
        Some(initial_list)
    );
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn one_tap_can_rebuild_the_same_list_and_start_a_driven_scroll() {
    verify_same_turn_scroll(false);
}

#[test]
fn a_new_scroll_configuration_does_not_drop_the_same_turn_scroll() {
    verify_same_turn_scroll(true);
}
