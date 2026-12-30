//! Viewport constraint diagnostics must run before attaching controllers.

use incular_config::{Axis, Constraints};
use incular_core::Size;
use incular_widgets::{
    Directionality, ListView, ScrollController, SizedBox, TextDirection,
    internal::{TreeError, WidgetTree},
};

fn nested_lists(
    outer_axis: Axis,
    inner_axis: Axis,
    shrink_wrap: bool,
    has_child: bool,
) -> (WidgetTree, ScrollController) {
    let inner_controller = ScrollController::new();
    let inner = ListView::new(has_child.then(|| SizedBox::new().width(50.).height(50.)))
        .controller(inner_controller.clone())
        .scroll_direction(inner_axis)
        .shrink_wrap(shrink_wrap);
    let outer = ListView::new([inner]).scroll_direction(outer_axis);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, outer).into())
        .unwrap();
    (tree, inner_controller)
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

#[cfg(debug_assertions)]
#[test]
fn expanding_viewport_identifies_which_axis_is_unbounded() {
    for (outer, inner, headline, main_axis) in [
        (
            Axis::Vertical,
            Axis::Horizontal,
            "Horizontal viewport was given unbounded height.",
            false,
        ),
        (
            Axis::Horizontal,
            Axis::Horizontal,
            "Horizontal viewport was given unbounded width.",
            true,
        ),
        (
            Axis::Horizontal,
            Axis::Vertical,
            "Vertical viewport was given unbounded width.",
            false,
        ),
        (
            Axis::Vertical,
            Axis::Vertical,
            "Vertical viewport was given unbounded height.",
            true,
        ),
    ] {
        let (mut tree, controller) = nested_lists(outer, inner, false, false);
        let TreeError::UnboundedViewport(error) = tree.layout(bounds()).unwrap_err().into_cause()
        else {
            panic!("expected a viewport constraint diagnostic");
        };
        assert!(!error.shrink_wrap);
        let reason = error.to_string();
        assert!(reason.starts_with(headline), "{reason}");
        let explanation = if main_axis {
            "Viewports expand in the scrolling direction"
        } else {
            "Viewports expand in the cross axis"
        };
        assert!(reason.contains(explanation), "{reason}");
        assert!(!controller.has_clients());
    }
}

#[cfg(debug_assertions)]
#[test]
fn shrink_wrapping_still_requires_a_bounded_cross_axis_even_when_empty() {
    for (outer, inner, has_child) in [
        (Axis::Horizontal, Axis::Vertical, true),
        (Axis::Vertical, Axis::Horizontal, true),
        (Axis::Horizontal, Axis::Vertical, false),
    ] {
        let (mut tree, controller) = nested_lists(outer, inner, true, has_child);
        let TreeError::UnboundedViewport(error) = tree.layout(bounds()).unwrap_err().into_cause()
        else {
            panic!("expected a shrink-wrapping viewport constraint diagnostic");
        };
        assert!(error.shrink_wrap);
        let reason = error.to_string();
        assert!(
            reason.contains("Viewports expand in the cross axis"),
            "{reason}"
        );
        assert!(!controller.has_clients());
    }
}

#[test]
fn shrink_wrapping_accepts_an_unbounded_main_axis_when_cross_axis_is_bounded() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let (mut tree, controller) = nested_lists(axis, axis, true, true);
        tree.layout(bounds()).unwrap();
        assert!(controller.has_clients());
        assert_eq!(controller.viewport_extent(), 50.);
        assert_eq!(controller.max_offset(), 0.);
    }
}

#[test]
fn checked_intrinsic_queries_reject_lazy_viewports_without_building_children() {
    use std::{cell::Cell, rc::Rc};

    use incular_widgets::{ShrinkWrappingViewport, Sliver, SliverList, Viewport, Widget};

    const EXPANDING: &str = "FlutterError
   RenderViewport does not support returning intrinsic dimensions.
   Calculating the intrinsic dimensions would require instantiating
   every child of the viewport, which defeats the point of viewports
   being lazy.
   If you are merely trying to shrink-wrap the viewport in the main
   axis direction, consider a RenderShrinkWrappingViewport render
   object (ShrinkWrappingViewport widget), which achieves that
   effect without implementing the intrinsic dimension API.
";
    const SHRINK_WRAP: &str = "FlutterError
   RenderShrinkWrappingViewport does not support returning intrinsic
   dimensions.
   Calculating the intrinsic dimensions would require instantiating
   every child of the viewport, which defeats the point of viewports
   being lazy.
   If you are merely trying to shrink-wrap the viewport in the main
   axis direction, you should be able to achieve that effect by just
   giving the viewport loose constraints, without needing to measure
   its intrinsic dimensions.
";
    for shrink_wrap in [false, true] {
        let builds = Rc::new(Cell::new(0));
        let counted = builds.clone();
        let sliver: Box<dyn Sliver> = Box::new(SliverList::builder(1000, move |_| {
            counted.set(counted.get() + 1);
            SizedBox::new().height(40.)
        }));
        let controller = ScrollController::new();
        let viewport: Widget = if shrink_wrap {
            ShrinkWrappingViewport::new([sliver])
                .controller(controller.clone())
                .into()
        } else {
            Viewport::new([sliver])
                .controller(controller.clone())
                .into()
        };
        let mut tree = WidgetTree::new();
        let element = tree.mount(viewport).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(builds.get(), 0);
        assert!(!controller.has_clients());
        let expected = if shrink_wrap { SHRINK_WRAP } else { EXPANDING };
        let check = |tree: &WidgetTree| {
            for query in [
                tree.try_min_intrinsic_height(render, 0.),
                tree.try_max_intrinsic_height(render, f32::INFINITY),
                tree.try_min_intrinsic_width(render, 100.),
                tree.try_max_intrinsic_width(render, 100.),
            ] {
                let error = query.unwrap_err();
                assert_eq!(error.diagnostics().len(), 3);
                if cfg!(debug_assertions) {
                    assert_eq!(error.to_string_deep(), expected);
                }
            }
            assert_eq!(tree.min_intrinsic_height(render, 0.), None);
        };
        check(&tree);
        assert_eq!(builds.get(), 0);
        assert!(!controller.has_clients());

        tree.layout(bounds()).unwrap();
        let measured = builds.get();
        let viewport = controller.viewport_extent();
        assert!((1..1000).contains(&measured));
        assert!(controller.has_clients());
        check(&tree);
        assert_eq!(builds.get(), measured);
        assert_eq!(controller.viewport_extent(), viewport);
    }
}
