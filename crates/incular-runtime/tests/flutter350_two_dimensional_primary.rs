use std::{cell::RefCell, panic::catch_unwind, rc::Rc};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, ChildVicinity, Directionality, PrimaryScrollController, ScrollBehavior,
    ScrollConfiguration, ScrollController, SizedBox, TwoDimensionalChildDelegate,
    TwoDimensionalScrollView, TwoDimensionalScrollable, TwoDimensionalScrollableState, Widget,
};

type Seen = Rc<RefCell<Option<(Rc<TwoDimensionalScrollableState>, bool)>>>;

fn observed_grid(seen: Seen) -> TwoDimensionalChildDelegate<Widget> {
    TwoDimensionalChildDelegate::new(100, 100, move |vicinity| {
        let cell = SizedBox::square(200.);
        if vicinity != ChildVicinity::new(0, 0) {
            return Some(cell.into());
        }
        let seen = seen.clone();
        Some(
            Builder::new(move |context| {
                let scope = TwoDimensionalScrollable::of(context);
                seen.replace(Some((
                    scope,
                    PrimaryScrollController::maybe_of(context).is_some(),
                )));
                cell.clone().into()
            })
            .into(),
        )
    })
}

fn mounting_shell(
    controller: &ScrollController,
    view: impl Into<Widget>,
    platform: TargetPlatform,
) -> Widget {
    let scope = PrimaryScrollController::new(controller.clone(), view);
    let ambient =
        ScrollConfiguration::new(scope).behavior(ScrollBehavior::new().platform(platform));
    Directionality::new(TextDirection::Ltr, ambient).into()
}

/// Flutter two_dimensional_scroll_view_test.dart:130.
#[test]
fn primary_attaches_only_the_main_axis_under_each_platform_and_mode() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            for primary in [None, Some(true), Some(false)] {
                let owner = ScrollController::new();
                let seen = Seen::default();
                let view = TwoDimensionalScrollView::new(observed_grid(seen.clone()), 200., 200.)
                    .main_axis(axis);
                let view = match primary {
                    Some(mode) => view.primary(mode),
                    None => view,
                };
                let mut runtime = Runtime::new(mounting_shell(&owner, view, platform)).unwrap();
                runtime
                    .run_frame(Constraints::tight(Size::new(800., 600.)))
                    .unwrap();
                let expect = primary.unwrap_or(
                    axis == Axis::Vertical && matches!(platform, Android | Fuchsia | Ios),
                );
                let (scope, visible) = seen.borrow().clone().expect("mounted cell");
                let horizontal = scope.horizontal_controller();
                let vertical = scope.vertical_controller();
                assert_eq!(
                    owner.has_clients(),
                    expect,
                    "{platform:?} / {axis:?} / {primary:?}"
                );
                assert_eq!(horizontal == owner, expect && axis == Axis::Horizontal);
                assert_eq!(vertical == owner, expect && axis == Axis::Vertical);
                assert_ne!(horizontal, vertical);
                assert_eq!(
                    visible, !expect,
                    "an adopted scope is masked from descendants"
                );
                if expect {
                    assert_eq!(
                        owner.max_offset(),
                        if axis == Axis::Horizontal {
                            19200.
                        } else {
                            19400.
                        }
                    );
                    assert!(owner.jump_to(100.));
                    runtime
                        .run_frame(Constraints::tight(Size::new(800., 600.)))
                        .unwrap();
                    assert_eq!(
                        horizontal.offset(),
                        if axis == Axis::Horizontal { 100. } else { 0. }
                    );
                    assert_eq!(
                        vertical.offset(),
                        if axis == Axis::Vertical { 100. } else { 0. }
                    );
                }
            }
        }
    }
}

#[test]
fn a_non_main_explicit_controller_does_not_block_the_primary_axis() {
    let owner = ScrollController::new();
    let independent = ScrollController::new();
    let seen = Seen::default();
    let view = TwoDimensionalScrollView::with_axis_controllers(
        observed_grid(seen.clone()),
        Some(independent.clone()),
        None,
        200.,
        200.,
    )
    .primary(true);
    let mut runtime = Runtime::new(mounting_shell(&owner, view, TargetPlatform::Linux)).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let (scope, visible) = seen.take().unwrap();
    assert_eq!(scope.horizontal_controller(), independent);
    assert_eq!(scope.vertical_controller(), owner);
    assert!(!visible);
}

#[cfg(debug_assertions)]
#[test]
fn explicit_primary_conflicts_with_an_explicit_main_controller_on_both_axes() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let error = catch_unwind(|| {
            let controller = Some(ScrollController::new());
            let (horizontal, vertical) = match axis {
                Axis::Horizontal => (controller, None),
                Axis::Vertical => (None, controller),
            };
            let we = TwoDimensionalScrollView::with_axis_controllers(
                observed_grid(Seen::default()),
                horizontal,
                vertical,
                200.,
                200.,
            )
            .main_axis(axis)
            .primary(true);
            let _: Widget = we.into();
        })
        .unwrap_err();
        let message = error
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| error.downcast_ref::<String>().map(String::as_str))
            .unwrap();
        assert!(message.contains("TwoDimensionalScrollView.primary was explicitly set to true"));
    }
}

#[test]
fn changing_the_main_axis_moves_the_existing_primary_lease() {
    let owner = ScrollController::new();
    let seen = Seen::default();
    let delegate = observed_grid(seen.clone());
    let scene = |axis| {
        mounting_shell(
            &owner,
            Widget::from(
                TwoDimensionalScrollView::new(delegate.clone(), 200., 200.)
                    .main_axis(axis)
                    .primary(true),
            )
            .with_key("moving-main-axis"),
            TargetPlatform::Linux,
        )
    };
    let mut runtime = Runtime::new(scene(Axis::Vertical)).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    let original_scope = seen.borrow().as_ref().unwrap().0.clone();
    assert_eq!(original_scope.vertical_controller(), owner);
    assert!(owner.jump_to(100.));
    runtime.run_frame(bounds).unwrap();
    let key = "moving-main-axis".into();
    let mounted = runtime.tree().element_with_key(&key).unwrap();
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(Axis::Horizontal))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    let (scope, scope_visible) = seen.take().unwrap();
    assert!(!scope_visible);
    assert!(Rc::ptr_eq(&scope, &original_scope));
    let horizontal = scope.horizontal_controller();
    let vertical = scope.vertical_controller();
    assert_eq!(horizontal, owner);
    assert_eq!(horizontal.offset(), 100.);
    assert_eq!(horizontal.max_offset(), 19200.);
    assert_eq!(vertical.offset(), 0.);
    assert_eq!(vertical.max_offset(), 19400.);
}

#[test]
fn an_animated_grid_handoff_keeps_the_outgoing_axis_snapshot_in_both_layout_orders() {
    use std::time::Duration;

    use incular_core::{ValueNotifier, time::Instant};
    use incular_widgets::{AnimatedSwitcher, Stack};

    for incoming_first in [false, true] {
        let owner = ScrollController::new();
        let departing = Seen::default();
        let arriving = Seen::default();
        let switch = ValueNotifier::new(false);
        let outgoing = Widget::from(
            TwoDimensionalScrollView::new(observed_grid(departing.clone()), 200., 200.)
                .primary(true),
        )
        .with_key("departing-grid");
        let incoming = Widget::from(
            TwoDimensionalScrollView::new(observed_grid(arriving.clone()), 200., 200.)
                .primary(true),
        )
        .with_key("arriving-grid");
        let scene = Builder::new({
            let switch = switch.clone();
            move |_| {
                let child = if switch.value() {
                    incoming.clone()
                } else {
                    outgoing.clone()
                };
                let mut animation = AnimatedSwitcher::new(Duration::from_millis(500), Some(child));
                if incoming_first {
                    animation = animation.layout_builder(|current, outgoing| {
                        Stack::new(current.into_iter().chain(outgoing)).into()
                    });
                }
                animation.into()
            }
        });
        let mut runtime =
            Runtime::new(mounting_shell(&owner, scene, TargetPlatform::Linux)).unwrap();
        let viewport = Constraints::tight(Size::new(800., 600.));
        let base = Instant::now();
        let draw = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(viewport, base + Duration::from_millis(ms))
                .unwrap();
        };
        draw(&mut runtime, 0);
        let departing = departing.borrow().as_ref().unwrap().0.clone();
        let orthogonal = departing.horizontal_controller();
        assert_eq!(departing.vertical_controller(), owner);
        assert!(owner.jump_to(120.));
        assert!(orthogonal.jump_to(61.));
        draw(&mut runtime, 16);
        let departing_key = "departing-grid".into();
        let departing_id = runtime.tree().element_with_key(&departing_key).unwrap();

        switch.set_value(true);
        draw(&mut runtime, 32);
        assert_eq!(
            runtime.tree().element_with_key(&departing_key),
            Some(departing_id)
        );
        let arriving = arriving.borrow().as_ref().unwrap().0.clone();
        assert_eq!(arriving.vertical_controller(), owner);
        let snapshot = departing.vertical_controller();
        assert_ne!(snapshot, owner);
        assert_eq!(snapshot.offset(), 120.);
        assert_eq!(departing.horizontal_controller(), orthogonal);
        assert_eq!(orthogonal.offset(), 61.);
        assert!(owner.jump_to(220.));
        draw(&mut runtime, 48);
        assert_eq!(snapshot.offset(), 120.);
        assert_eq!(arriving.vertical_controller().offset(), 220.);

        draw(&mut runtime, 650);
        assert!(runtime.tree().element_with_key(&departing_key).is_none());
        assert!(!snapshot.has_clients());
        assert!(!orthogonal.has_clients());
        assert!(owner.has_clients());
        assert_eq!(owner.offset(), 220.);
    }
}
