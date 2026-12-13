use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, CustomScrollView, DecoratedSliver, Directionality, ScrollController, Semantics,
    SizedBox, Sliver, SliverAnimatedOpacity, SliverClipRect, SliverConstrainedCrossAxis,
    SliverCrossAxisExpanded, SliverCrossAxisGroup, SliverLayoutBuilder, SliverList,
    SliverMainAxisGroup, SliverOpacity, SliverOverlapAbsorber, SliverSemantics, SliverToBoxAdapter,
    SliverVisibility,
};

/// Flutter sliver_constraints_test.dart:10.
#[test]
fn the_unresolved_prefix_reaches_the_mounted_tail_as_infinity() {
    check_prefix(|lazy| Box::new(lazy), true);
}

/// Native group propagation and true-end detection are extra controls.
#[test]
fn a_grouped_lazy_prefix_keeps_its_logical_unknown_until_the_end_is_found() {
    check_prefix(
        |lazy| {
            Box::new(SliverMainAxisGroup::new(
                [Box::new(lazy) as Box<dyn Sliver>],
            ))
        },
        true,
    );
}

#[test]
fn a_builder_and_clip_wrapper_forward_unknown_extent_without_inventing_geometry() {
    check_prefix(
        |lazy| {
            Box::new(SliverLayoutBuilder::sliver(move |_| {
                Box::new(SliverClipRect::new(lazy.clone()))
            }))
        },
        true,
    );
}

#[test]
fn a_decoration_does_not_report_an_internal_seek_bound_as_a_real_prefix() {
    check_prefix(
        |lazy| Box::new(DecoratedSliver::new_box(BoxDecoration::default(), lazy)),
        true,
    );
}

#[test]
fn an_offstage_retained_list_without_size_has_no_logical_prefix() {
    check_prefix(
        |lazy| Box::new(SliverVisibility::new(false, lazy).maintain_state(true)),
        false,
    );
}

#[test]
fn invisible_slivers_that_keep_their_size_still_report_an_unknown_extent() {
    check_prefix(
        |lazy| Box::new(SliverVisibility::maintain(false, lazy)),
        true,
    );
    check_prefix(|lazy| Box::new(SliverOpacity::new(0., lazy)), true);
}

#[test]
fn parallel_flex_lanes_keep_the_extent_unknown_until_the_open_lane_ends() {
    check_prefix(
        |lazy| parallel_lanes(Box::new(SliverCrossAxisExpanded::new(1, lazy))),
        true,
    );
}

#[test]
fn a_cross_axis_constraint_keeps_the_open_lane_unknown() {
    check_prefix(
        |lazy| parallel_lanes(Box::new(SliverConstrainedCrossAxis::new(120., lazy))),
        true,
    );
}

#[test]
fn parallel_finite_lanes_contribute_their_maximum_not_their_sum() {
    check_prefix_extents(
        |_| {
            parallel_lanes(Box::new(SliverCrossAxisExpanded::new(
                1,
                SliverToBoxAdapter::new(SizedBox::new().height(750.)),
            )))
        },
        1_200.,
        None,
    );
}

#[test]
fn animated_opacity_preserves_unknown_prefix_even_at_zero_opacity() {
    check_prefix(
        |lazy| {
            Box::new(SliverAnimatedOpacity::new(
                0.,
                Duration::from_millis(100),
                lazy,
            ))
        },
        true,
    );
}

#[test]
fn semantic_annotations_preserve_unknown_prefix() {
    check_prefix(
        |lazy| {
            Box::new(SliverSemantics::new(
                || Semantics::new(SizedBox::shrink()).label("Rows"),
                lazy,
            ))
        },
        true,
    );
}

#[test]
fn overlap_absorber_preserves_unknown_prefix_when_no_obstruction_is_reported() {
    check_prefix(|lazy| Box::new(SliverOverlapAbsorber::new(lazy)), true);
}

fn parallel_lanes(first: Box<dyn Sliver>) -> Box<dyn Sliver> {
    Box::new(SliverCrossAxisGroup::new([
        first,
        Box::new(SliverCrossAxisExpanded::new(
            1,
            SliverToBoxAdapter::new(SizedBox::new().height(900.)),
        )) as Box<dyn Sliver>,
    ]))
}

fn check_prefix(wrap: impl FnOnce(SliverList) -> Box<dyn Sliver>, open: bool) {
    check_prefix_extents(
        wrap,
        if open { f32::INFINITY } else { 300. },
        open.then_some(15_300.),
    );
}

fn check_prefix_extents(
    wrap: impl FnOnce(SliverList) -> Box<dyn Sliver>,
    initial_extent: f32,
    discovered_extent: Option<f32>,
) {
    let controller = ScrollController::new();
    let adapter =
        || Box::new(SliverToBoxAdapter::new(SizedBox::new().height(150.))) as Box<dyn Sliver>;
    let seen = Rc::new(Cell::new(None));
    let measured_tail = SliverLayoutBuilder::sliver({
        let seen = seen.clone();
        move |constraints| {
            seen.set(Some(constraints.preceding_scroll_extent));
            adapter()
        }
    });
    let lazy = wrap(SliverList::builder_unbounded(|index| {
        (index < 100).then(|| SizedBox::new().height(150.))
    }));
    let slivers = [adapter(), adapter(), lazy, Box::new(measured_tail)];
    let root = Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new(slivers).controller(controller.clone()),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(seen.get(), Some(initial_extent));
    let Some(discovered_extent) = discovered_extent else {
        return;
    };

    // The real trailing row becomes measurable while this offset is in
    // range. Its discovery publishes the finite prefix to the same tail.
    assert!(controller.jump_to(14_850.));
    runtime.run_frame(bounds).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(seen.get(), Some(discovered_extent));
}
