use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollController, SizedBox, Sliver, SliverLayoutBuilder,
    SliverList, SliverMainAxisGroup, SliverToBoxAdapter,
};

/// Flutter sliver_constraints_test.dart:10.
#[test]
fn the_unresolved_prefix_reaches_the_mounted_tail_as_infinity() {
    check_prefix(false);
}

/// Native group propagation and true-end detection are extra controls.
#[test]
fn a_grouped_lazy_prefix_keeps_its_logical_unknown_until_the_end_is_found() {
    check_prefix(true);
}

fn check_prefix(grouped: bool) {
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
    let lazy: Box<dyn Sliver> = Box::new(SliverList::builder_unbounded(|index| {
        (index < 100).then(|| SizedBox::new().height(150.))
    }));
    let lazy = if grouped {
        Box::new(SliverMainAxisGroup::new([lazy])) as Box<dyn Sliver>
    } else {
        lazy
    };
    let slivers = [adapter(), adapter(), lazy, Box::new(measured_tail)];
    let root = Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new(slivers).controller(controller.clone()),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let bounds = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(bounds).unwrap();
    assert_eq!(seen.get(), Some(f32::INFINITY));

    // The real trailing row becomes measurable while this offset is in
    // range. Its discovery publishes the finite prefix to the same tail.
    assert!(controller.jump_to(14_850.));
    runtime.run_frame(bounds).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert_eq!(seen.get(), Some(15_300.));
}
