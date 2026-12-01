//! Real mounted controller validation and its timing versus Flutter 3.50.

use std::time::{Duration, Instant};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, PrimaryScrollController, RawScrollbar, RawScrollbarStyle, Row, ScrollBehavior,
    ScrollConfiguration, SingleChildScrollView, SizedBox, Widget, internal::TreeError,
};

fn constraints() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn mobile_primary_scope(primary: ScrollController, child: Widget) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(PrimaryScrollController::new(primary, child)).behavior(
            ScrollBehavior::new()
                .platform(TargetPlatform::Android)
                .scrollbars(false),
        ),
    )
    .into()
}

fn tall_child() -> Widget {
    Widget::box_(Size::new(100., 4_000.), Color::WHITE)
}

#[test]
fn the_second_shared_position_is_rejected_before_any_raw_scrollbar_interaction() {
    let primary = ScrollController::new();
    let overlay = || {
        SizedBox::new().width(100.).child(
            RawScrollbar::new(primary.clone()).with_child(SingleChildScrollView::new(tall_child())),
        )
    };
    let scene = mobile_primary_scope(primary.clone(), Row::new([overlay(), overlay()]).into());
    let mut runtime = Runtime::new(scene).unwrap();
    let at = Instant::now();

    // Unlike Flutter, which initially attaches both positions and raises the
    // error only when the drag reveals a thumb, Incular leases exactly one
    // metrics writer and reports the competing viewport during first layout.
    let error = runtime
        .run_frame_at(constraints(), at)
        .err()
        .expect("second position fails");
    let TreeError::DuplicateScrollAttachment {
        owner: Some(first),
        attempted,
        ..
    } = error
    else {
        panic!("expected the specific conflicting viewport leases, got {error}");
    };
    assert_ne!(first, attempted);
    assert!(primary.has_clients());
}

fn drag(runtime: &mut Runtime, at: Instant) {
    let touch = |phase, y| InputEvent::PointerWithMetadata {
        pointer: 1,
        device: 2,
        phase,
        position: Offset::new(50., y),
        kind: PointerDeviceKind::Touch,
        buttons: PRIMARY_POINTER_BUTTON,
        button: (phase == PointerPhase::Down).then_some(PRIMARY_POINTER_BUTTON),
        sample: Default::default(),
    };
    let _ = runtime.handle_input_at(
        touch(PointerPhase::Down, 200.),
        at + Duration::from_millis(10),
    );
    let _ = runtime.handle_input_at(
        touch(PointerPhase::Move, 180.),
        at + Duration::from_millis(20),
    );
}

#[test]
fn the_hidden_bar_does_not_error_until_a_descendant_reveals_it() {
    for interactive in [true, false] {
        let primary = ScrollController::new();
        let child_controller = ScrollController::new();
        let view = SingleChildScrollView::new(tall_child()).controller(child_controller.clone());
        let scene = mobile_primary_scope(
            primary.clone(),
            RawScrollbar::using_primary_controller(
                RawScrollbarStyle {
                    interactive,
                    ..Default::default()
                },
                view,
            ),
        );
        let at = Instant::now();
        let mut runtime = Runtime::new(scene).unwrap();
        assert!(runtime.run_frame_at(constraints(), at).is_ok());
        assert!(!primary.has_clients());
        assert!(child_controller.has_clients());

        drag(&mut runtime, at);
        assert!(child_controller.offset() > 0.);
        let error = runtime
            .run_frame_at(constraints(), at + Duration::from_millis(20))
            .err();
        if cfg!(debug_assertions) && interactive {
            let Some(TreeError::InvalidWidgetConfiguration {
                widget: "RawScrollbar",
                reason,
            }) = error
            else {
                panic!(
                    "expected an attachment diagnostic from the revealed scrollbar, got {error:?}"
                );
            };
            assert_eq!(
                reason,
                concat!(
                    "The Scrollbar's ScrollController has no ScrollPosition attached.\n",
                    "A Scrollbar cannot be painted without a ScrollPosition.\n",
                    "The Scrollbar attempted to use the PrimaryScrollController. This ScrollController should be associated with the ScrollView that the Scrollbar is being applied to.\n",
                    "If a ScrollController has not been provided, the PrimaryScrollController is used by default on mobile platforms for ScrollViews with an Axis.vertical scroll direction.\n",
                    "To use the PrimaryScrollController explicitly, set ScrollView.primary to true on the Scrollable widget.",
                )
            );
        } else {
            assert!(error.is_none());
        }
    }
}

#[test]
fn a_matching_primary_scope_does_not_raise_an_interaction_error() {
    let primary = ScrollController::new();
    let view = SingleChildScrollView::new(tall_child());
    let scene = mobile_primary_scope(
        primary.clone(),
        RawScrollbar::using_primary_controller(RawScrollbarStyle::default(), view),
    );
    let at = Instant::now();
    let mut runtime = Runtime::new(scene).unwrap();
    assert!(runtime.run_frame_at(constraints(), at).is_ok());
    assert!(primary.has_clients());
    drag(&mut runtime, at);
    assert!(primary.offset() > 0.);
    assert!(
        runtime
            .run_frame_at(constraints(), at + Duration::from_millis(20))
            .is_ok()
    );
}
