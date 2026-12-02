use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, CustomScrollView, DecoratedSliver, Directionality, ScrollController, SizedBox,
    Sliver, SliverClipRect, SliverLayoutBuilder, SliverList, SliverMainAxisGroup, SliverOpacity,
    SliverToBoxAdapter, SliverVisibility,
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

fn check_prefix(wrap: impl FnOnce(SliverList) -> Box<dyn Sliver>, open: bool) {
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
    assert_eq!(seen.get(), Some(if open { f32::INFINITY } else { 300. }));
    if !open {
        return;
    }

    // The real trailing row becomes measurable while this offset is in
    // range. Its discovery publishes the finite prefix to the same tail.
    assert!(controller.jump_to(14_850.));
    runtime.run_frame(bounds).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(seen.get(), Some(15_300.));
}
