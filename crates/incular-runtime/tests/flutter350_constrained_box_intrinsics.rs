//! Pinned widgets/constrained_box_test.dart: query the actual render boxes.
use incular_config::{Constraints, ViewConstraints};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Center, ConstrainedBox, Placeholder, Widget};

fn mount(child: impl Into<Widget>, viewport: Size) -> Runtime {
    let root = child.into().with_key("measured");
    let mut runtime = Runtime::new(Center::new(root).into()).unwrap();
    runtime.run_frame(Constraints::tight(viewport)).unwrap();
    runtime
}

fn measured(runtime: &Runtime) -> [Option<f32>; 4] {
    let tree = runtime.tree();
    let element = tree.element_with_key(&"measured".into()).unwrap();
    let render = tree.render_id(element).unwrap();
    [
        tree.min_intrinsic_width(render, f32::INFINITY),
        tree.max_intrinsic_width(render, f32::INFINITY),
        tree.min_intrinsic_height(render, f32::INFINITY),
        tree.max_intrinsic_height(render, f32::INFINITY),
    ]
}

#[test]
fn placeholder_reports_zero_in_both_axes_instead_of_the_paint_fallback_size() {
    let runtime = mount(Placeholder::new(), Size::new(800., 600.));
    assert_eq!(measured(&runtime), [Some(0.); 4]);
}

#[test]
fn min_max_and_tight_constraints_apply_to_the_corresponding_intrinsic_axis() {
    let inf = f32::INFINITY;
    for (constraints, width, height) in [
        (Constraints::new(0., inf, 20., inf), 0., 20.),
        (Constraints::new(20., inf, 0., inf), 20., 0.),
        (Constraints::new(0., inf, 0., 20.), 0., 0.),
        (Constraints::new(0., 20., 0., inf), 0., 0.),
        (Constraints::tight(Size::new(10., 30.)), 10., 30.),
    ] {
        let runtime = mount(
            ConstrainedBox::new(constraints, Placeholder::new()),
            Size::new(800., 600.),
        );
        assert_eq!(
            measured(&runtime),
            [Some(width), Some(width), Some(height), Some(height)],
            "{constraints}"
        );
    }
}

#[test]
fn a_childless_constrained_box_in_a_zero_sized_view_remains_zero() {
    let runtime = mount(
        ConstrainedBox::empty(Constraints::new(200., 400., 0., f32::INFINITY)),
        Size::ZERO,
    );
    let tree = runtime.tree();
    let element = tree.element_with_key(&"measured".into()).unwrap();
    assert_eq!(tree.element_bounds(element).unwrap().size, Size::ZERO);
}

#[test]
fn filling_a_parent_is_not_an_intrinsic_infinity() {
    let inf = f32::INFINITY;
    for (bounds, intrinsic, expected_size) in [
        (
            ViewConstraints::new(inf, inf, 20., inf),
            [0., 0., 20., 20.],
            Size::new(800., 20.),
        ),
        (
            ViewConstraints::new(20., inf, inf, inf),
            [20., 20., 0., 0.],
            Size::new(20., 600.),
        ),
        (
            ViewConstraints::new(inf, inf, inf, inf),
            [0., 0., 0., 0.],
            Size::new(800., 600.),
        ),
    ] {
        // These are precisely the three original ConstrainedBox declarations.
        let widget = ConstrainedBox::new(Constraints::default(), Placeholder::new())
            .try_with_raw_additional_constraints(bounds)
            .unwrap();
        assert_eq!(widget.raw_additional_constraints(), bounds);
        let runtime = mount(widget, Size::new(800., 600.));
        assert_eq!(measured(&runtime), intrinsic.map(Some));

        // A non-expanding child demonstrates that the filled axis really
        // takes all the available space, while the other axis stays loose.
        let widget = ConstrainedBox::new(
            Constraints::default(),
            Widget::box_(Size::new(9., 11.), incular_core::Color::WHITE),
        )
        .try_with_raw_additional_constraints(bounds)
        .unwrap();
        let runtime = mount(widget, Size::new(800., 600.));
        let tree = runtime.tree();
        let element = tree.element_with_key(&"measured".into()).unwrap();
        let render = tree.render_id(element).unwrap();
        assert_eq!(tree.element_bounds(element).unwrap().size, expected_size);
        assert_eq!(
            tree.dry_layout_size(render, Constraints::at_most(800., 600.)),
            Some(expected_size)
        );
    }
}

#[test]
fn invalid_raw_bounds_are_rejected_and_finite_replacement_clears_fill() {
    let inf = f32::INFINITY;
    let empty = ConstrainedBox::empty(Constraints::default());
    for bounds in [
        ViewConstraints::new(inf, 100., 0., inf),
        ViewConstraints::new(0., inf, f32::NEG_INFINITY, inf),
        ViewConstraints::new(0., f32::NAN, 0., inf),
    ] {
        assert!(
            empty
                .clone()
                .try_with_raw_additional_constraints(bounds)
                .is_err()
        );
    }
    let tight = Constraints::tight(Size::new(55., 60.));
    let widget = empty
        .try_with_raw_additional_constraints(ViewConstraints::new(inf, inf, inf, inf))
        .unwrap()
        .with_additional_constraints(tight);
    assert_eq!(
        widget.raw_additional_constraints(),
        ViewConstraints::from(tight)
    );
    let runtime = mount(widget, Size::new(800., 600.));
    let tree = runtime.tree();
    let element = tree.element_with_key(&"measured".into()).unwrap();
    assert_eq!(
        tree.element_bounds(element).unwrap().size,
        Size::new(55., 60.)
    );
}

#[test]
fn limited_box_bounds_layout_without_replacing_the_childs_intrinsics() {
    let runtime = mount(
        incular_widgets::LimitedBox::new(Widget::box_(
            Size::new(100., 150.),
            incular_core::Color::WHITE,
        ))
        .max_width(20.)
        .max_height(30.),
        Size::new(800., 600.),
    );
    assert_eq!(
        measured(&runtime),
        [Some(100.), Some(100.), Some(150.), Some(150.)]
    );
    let tree = runtime.tree();
    let element = tree.element_with_key(&"measured".into()).unwrap();
    let render = tree.render_id(element).unwrap();
    assert_eq!(
        tree.element_bounds(element).unwrap().size,
        Size::new(100., 150.)
    );
    assert_eq!(
        tree.dry_layout_size(render, Constraints::default()),
        Some(Size::new(20., 30.)),
    );
    assert_eq!(
        tree.dry_layout_size(render, Constraints::at_most(25., 35.)),
        Some(Size::new(25., 35.)),
    );
    assert_eq!(
        tree.dry_layout_size(
            render,
            Constraints::new(40., f32::INFINITY, 50., f32::INFINITY)
        ),
        Some(Size::new(40., 50.)),
    );
    assert_eq!(
        tree.element_bounds(element).unwrap().size,
        Size::new(100., 150.)
    );
}
