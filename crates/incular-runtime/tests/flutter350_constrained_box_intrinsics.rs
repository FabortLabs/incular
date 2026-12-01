//! Pinned widgets/constrained_box_test.dart: query the actual render boxes.
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Center, ConstrainedBox, Placeholder, SizedBox, Widget};

fn mount(child: impl Into<Widget>, viewport: Size) -> Runtime {
    let root = Widget::from(child.into().with_key("measured"));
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
    for (fill_width, fill_height, intrinsic, expected_size) in [
        (true, false, [0., 0., 20., 20.], Size::new(800., 20.)),
        (false, true, [20., 20., 0., 0.], Size::new(20., 600.)),
        (true, true, [0., 0., 0., 0.], Size::new(800., 600.)),
    ] {
        // SizedBox already represents an infinite additional constraint on
        // one axis without smuggling an infinite length into layout bounds.
        let proxy = SizedBox::new()
            .width(if fill_width { f32::INFINITY } else { 20. })
            .height(if fill_height { f32::INFINITY } else { 20. });
        let runtime = mount(proxy.child(Placeholder::new()), Size::new(800., 600.));
        assert_eq!(measured(&runtime), intrinsic.map(Some));
        let tree = runtime.tree();
        let element = tree.element_with_key(&"measured".into()).unwrap();
        assert_eq!(tree.element_bounds(element).unwrap().size, expected_size);
    }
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
