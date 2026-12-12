//! Matched Flutter 3.50 cached-intrinsic and baseline contracts.
use std::{cell::Cell, rc::Rc};

use incular_widgets::{ConstraintsTransformBox, SizedBox, Widget, internal::WidgetTree};

#[test]
fn intrinsic_measurements_are_memoized_by_axis_kind_and_cross_extent() {
    let calls = Rc::new(Cell::new(0));
    let widget = |width| {
        let calls = Rc::clone(&calls);
        Widget::from(ConstraintsTransformBox::new(
            move |input| {
                calls.set(calls.get() + 1);
                input
            },
            SizedBox::new().width(width).height(18.),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(14.)).unwrap();
    let render = tree.render_id(root).unwrap();
    let queries: [fn(&WidgetTree, _, f32) -> Option<f32>; 4] = [
        WidgetTree::min_intrinsic_width,
        WidgetTree::max_intrinsic_width,
        WidgetTree::min_intrinsic_height,
        WidgetTree::max_intrinsic_height,
    ];

    assert_eq!(calls.get(), 0);
    for (index, probe) in queries.iter().enumerate() {
        let expected = Some(if index < 2 { 14. } else { 18. });
        for extent in [0., 100., 200.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
        assert_eq!(calls.get(), (index + 1) * 3);
        for extent in [0., 100., 200.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
        assert_eq!(
            calls.get(),
            (index + 1) * 3,
            "same inputs reuse their dry result"
        );
    }
    for (index, probe) in queries.iter().enumerate().rev() {
        let expected = Some(if index < 2 { 14. } else { 18. });
        for extent in [200., 100., 0.] {
            assert_eq!(probe(&tree, render, extent), expected);
        }
    }
    assert_eq!(calls.get(), 12);
    assert_eq!(tree.element_layout_size(root), None);

    // Updating the existing render object's configuration invalidates all
    // four query classes without first requiring a layout pass.
    tree.update(root, widget(28.)).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(28.));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(28.));
    assert_eq!(calls.get(), 13);

    // An update below the same wrapper must also refresh its dry answer.
    let child = tree.children(root).unwrap()[0];
    tree.update(child, SizedBox::new().width(36.).height(19.).into())
        .unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(36.));
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(36.));
    assert_eq!(calls.get(), 14);
}

#[test]
fn actual_baselines_follow_constraint_changes_and_reuse_unchanged_child_layout() {
    use incular_config::{Alignment, Constraints, TextDirection};
    use incular_core::Size;
    use incular_widgets::{Align, Baseline, Text};

    let calls = Rc::new(Cell::new(0));
    let measure = || {
        let calls = Rc::clone(&calls);
        Widget::from(ConstraintsTransformBox::new(
            move |bounds| {
                calls.set(calls.get() + 1);
                Constraints::tight(bounds.biggest())
            },
            Align::new(
                Alignment::CENTER,
                Text::new("Hello").text_direction(TextDirection::Ltr),
            ),
        ))
        .with_key("measured-child")
    };
    let baseline_parent =
        |target, measure| Widget::from(Baseline::new(target, measure)).with_key("baseline-parent");
    let box_for =
        |height, child| Widget::from(SizedBox::new().width(200.).height(height).child(child));
    let measured = measure();
    let parent = baseline_parent(0., measured.clone());
    let view = Constraints::loose(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(box_for(200., parent.clone())).unwrap();
    tree.layout(view).unwrap();
    let parent_element = tree.element_with_key(&"baseline-parent".into()).unwrap();
    let measured_element = tree.element_with_key(&"measured-child".into()).unwrap();
    let parent_render = tree.render_id(parent_element).unwrap();
    let measured_render = tree.render_id(measured_element).unwrap();
    let check = |tree: &WidgetTree, target: f32| {
        let child = tree.element_bounds(measured_element).unwrap();
        let parent = tree.element_bounds(parent_element).unwrap();
        let native_baseline = tree.baseline(measured_render).unwrap();
        assert!((child.origin.y - parent.origin.y - (target - native_baseline)).abs() < 1e-4);
        assert_eq!(tree.baseline(parent_render), Some(target));
        native_baseline
    };
    assert_eq!(calls.get(), 1);
    let first = check(&tree, 0.);

    tree.update(root, box_for(300., parent)).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(calls.get(), 2);
    let second = check(&tree, 0.);
    assert!((second - first - 50.).abs() < 1e-4);
    assert_eq!(tree.render_needs_layout(parent_render), Some(false));

    let measured = measure();
    tree.update(measured_element, measured.clone()).unwrap();
    assert_eq!(tree.render_needs_layout(parent_render), Some(true));
    tree.layout(view).unwrap();
    assert_eq!(tree.render_needs_layout(parent_render), Some(false));
    assert_eq!(calls.get(), 3);
    assert_eq!(check(&tree, 0.), second);

    tree.update(parent_element, baseline_parent(7., measured))
        .unwrap();
    assert_eq!(tree.render_needs_layout(parent_render), Some(true));
    tree.layout(view).unwrap();
    assert_eq!(
        calls.get(),
        3,
        "the child's input constraints did not change"
    );
    assert_eq!(check(&tree, 7.), second);
}

#[test]
fn a_dry_baseline_at_future_constraints_shares_its_constraint_probe_with_wet_layout() {
    use incular_config::{Alignment, Constraints, TextDirection};
    use incular_core::Size;
    use incular_widgets::{Align, Baseline, Text};

    let calls = Rc::new(Cell::new(0));
    let measured = Widget::from(ConstraintsTransformBox::new(
        {
            let calls = Rc::clone(&calls);
            move |bounds| {
                calls.set(calls.get() + 1);
                Constraints::tight(bounds.biggest())
            }
        },
        Align::new(
            Alignment::CENTER,
            Text::new("Hello").text_direction(TextDirection::Ltr),
        ),
    ))
    .with_key("bridge");
    let layout =
        |side| Widget::from(SizedBox::square(side).child(Baseline::new(0., measured.clone())));
    let mut tree = WidgetTree::new();
    let root = tree.mount(layout(200.)).unwrap();
    let child = tree.element_with_key(&"bridge".into()).unwrap();
    let render = tree.render_id(child).unwrap();
    let view = Constraints::loose(Size::new(800., 600.));

    tree.layout(view).unwrap();
    let previous = tree.baseline(render).unwrap();
    assert_eq!(calls.get(), 1);
    let original = Constraints::at_most(200., 200.);
    for _ in 0..2 {
        assert_eq!(
            tree.dry_alphabetic_baseline(render, original),
            Some(previous)
        );
    }
    assert_eq!(calls.get(), 1, "same-constraint dry queries reuse wet work");

    let future = Constraints::at_most(10., 10.);
    let dry = tree.dry_alphabetic_baseline(render, future).unwrap();
    assert_ne!(dry, previous);
    assert_eq!(
        tree.baseline(render),
        Some(previous),
        "dry never moves a mounted box"
    );
    assert_eq!(calls.get(), 2);
    assert_eq!(tree.dry_alphabetic_baseline(render, future), Some(dry));
    assert_eq!(calls.get(), 2);

    tree.update(root, layout(10.)).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(tree.render_id(child), Some(render));
    assert_eq!(tree.baseline(render), Some(dry));
    assert_eq!(
        calls.get(),
        2,
        "wet layout reuses the exact prior dry constraint probe"
    );
}
