use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_rendering::{DisplayList, FilterQuality, ImageSampling, PaintCommand};
use incular_widgets::{Center, ColoredBox, SizedBox, Transform, Widget, internal::WidgetTree};
use std::f32::consts::FRAC_PI_4;

fn mount(widget: impl Into<Widget>) -> (WidgetTree, incular_widgets::internal::ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget.into()).unwrap();
    (tree, root)
}

fn paint(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.paint()
}

fn matrix_stages(list: &DisplayList) -> Vec<([f64; 6], ImageSampling)> {
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushMatrixFilter {
                matrix,
                stage,
                sampling,
                ..
            } => Some((
                stage
                    .then(**matrix)
                    .then(stage.inverse().unwrap())
                    .to_kurbo()
                    .as_coeffs(),
                *sampling,
            )),
            _ => None,
        })
        .collect()
}

fn assert_matrix(widget: impl Into<Widget>, expected: [f64; 6]) {
    let (mut tree, _) = mount(widget);
    let list = paint(&mut tree);
    let stages = matrix_stages(&list);
    let [(matrix, sampling)] = stages.as_slice() else {
        panic!("one resampling stage: {stages:?}")
    };
    assert_eq!(*sampling, ImageSampling::Linear);
    for (axis, (actual, expected)) in matrix.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() <= 0.00015,
            "coefficient {axis}: {actual} != {expected}"
        );
    }
}

fn sized() -> SizedBox {
    SizedBox::new()
        .width(100.)
        .height(100.)
        .child(ColoredBox::empty(Color::WHITE))
}

#[test]
#[expect(
    clippy::approx_constant,
    reason = "3.14159 is the reference scale whose matrix Flutter recorded"
)]
fn translate_and_scale_send_the_reference_matrices_to_resampling() {
    assert_matrix(
        Transform::translation(Offset::new(25., 25.), sized()).filter_quality(FilterQuality::Low),
        [1., 0., 0., 1., 25., 25.],
    );
    assert_matrix(
        Transform::scale(3.14159, sized()).filter_quality(FilterQuality::Low),
        [3.14159, 0., 0., 3.14159, -856.636, -642.477],
    );
}

#[test]
fn rotated_filters_resample_about_the_same_world_pivot_when_offset() {
    let angle = std::f64::consts::FRAC_1_SQRT_2;
    let expected = [
        angle,
        angle,
        -angle,
        angle,
        329.28932188134524,
        -194.97474683058329,
    ];
    let filtered = || Transform::rotation(FRAC_PI_4, sized()).filter_quality(FilterQuality::Low);
    assert_matrix(filtered(), expected);
    assert_matrix(
        SizedBox::square(400.).child(Center::new(filtered())),
        expected,
    );
}

#[test]
fn filter_is_removed_without_quality_or_a_child_and_recreated_after_insertion() {
    let scene = |quality, child| -> Widget {
        let mut widget = Transform::rotation_without_child(FRAC_PI_4);
        if child {
            widget = widget.child(sized());
        }
        if quality {
            widget = widget.filter_quality(FilterQuality::Low);
        }
        widget.into()
    };
    let (mut tree, root) = mount(scene(true, true));
    assert_eq!(matrix_stages(&paint(&mut tree)).len(), 1);
    let mounted = tree.render_id(root).unwrap();
    let old_child = tree.children(root).unwrap()[0];

    tree.update(root, scene(false, true)).unwrap();
    assert!(matrix_stages(&paint(&mut tree)).is_empty());
    assert_eq!(tree.children(root).unwrap(), [old_child]);

    tree.update(root, scene(true, false)).unwrap();
    assert!(matrix_stages(&paint(&mut tree)).is_empty());
    assert!(tree.children(root).unwrap().is_empty());
    assert!(!tree.element_exists(old_child));
    assert_eq!(tree.render_id(root), Some(mounted));
    assert_eq!(tree.element_layout_size(root), Some(Size::new(800., 600.)));

    tree.update(root, scene(true, true)).unwrap();
    assert_eq!(matrix_stages(&paint(&mut tree)).len(), 1);
    assert_ne!(tree.children(root).unwrap()[0], old_child);
    assert_eq!(tree.render_id(root), Some(mounted));
    tree.verify_invariants().unwrap();
}

#[test]
fn a_genuinely_childless_filtered_rotation_shrink_wraps_and_emits_no_filter() {
    let transform = Widget::from(
        Transform::rotation_without_child(FRAC_PI_4).filter_quality(FilterQuality::Low),
    )
    .with_key("empty transform");
    let (mut tree, _) = mount(Center::new(transform));
    assert!(matrix_stages(&paint(&mut tree)).is_empty());
    let empty = tree.element_with_key(&"empty transform".into()).unwrap();
    assert_eq!(tree.element_layout_size(empty), Some(Size::ZERO));
    assert!(tree.children(empty).unwrap().is_empty());
}

#[test]
fn high_matrix_quality_retains_cubic_policy_instead_of_low() {
    let (mut tree, _) = mount(Transform::scale(2., sized()).filter_quality(FilterQuality::High));
    assert_eq!(
        matrix_stages(&paint(&mut tree))[0].1,
        ImageSampling::MatrixCubic
    );
}
