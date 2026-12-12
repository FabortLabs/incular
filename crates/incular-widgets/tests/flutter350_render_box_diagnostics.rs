use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints};
use incular_core::{Color, DiagnosticLevel, Offset, Size};
use incular_widgets::{
    Baseline, ConstraintsTransformBox, CustomSingleChildLayout, Padding, SingleChildLayoutDelegate,
    SizedBox, Text, TextDirection, Widget,
    internal::{RenderKind, WidgetTree},
};

#[test]
fn hit_test_distinguishes_unlaid_geometry_from_an_ordinary_or_zero_size_miss() {
    let mut tree = WidgetTree::new();
    assert_eq!(tree.try_hit_test(Offset::ZERO), Ok(None));
    let root = tree
        .mount(Widget::box_(Size::new(100., 100.), Color::WHITE))
        .unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.hit_test(Offset::ZERO), None);
    let error = tree.try_hit_test(Offset::ZERO).unwrap_err();
    assert_eq!(
        error.diagnostics()[0].as_str(),
        "Cannot hit test a render box that has never been laid out."
    );
    assert_eq!(error.diagnostics()[2].level(), DiagnosticLevel::Hint);
    assert_eq!(
        error.diagnostics()[2].as_str(),
        "If you are trying to perform a hit test during the layout phase itself, make sure you only hit test nodes that have completed layout (e.g. the node's children, after their layout() method has been called)."
    );

    tree.layout(Constraints::tight(Size::ZERO)).unwrap();
    assert_eq!(tree.try_hit_test(Offset::ZERO), Ok(None));
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    assert_eq!(tree.try_hit_test(Offset::new(99., 99.)), Ok(Some(render)));
    assert_eq!(tree.try_hit_test(Offset::new(100., 100.)), Ok(None));
}

#[test]
fn a_failed_initial_layout_can_be_retried_before_measuring_an_actual_baseline() {
    let reject = Rc::new(Cell::new(true));
    let transform = {
        let reject = reject.clone();
        move |bounds| {
            if reject.get() {
                Constraints::try_new(100., 50., 0., 50.)
            } else {
                Ok(bounds)
            }
        }
    };
    let text = Text::new("X").text_direction(TextDirection::Ltr);
    let baseline = Widget::from(Baseline::new(20., text)).with_key("baseline");
    let mut tree = WidgetTree::new();
    tree.mount(ConstraintsTransformBox::try_new(transform, baseline).into())
        .unwrap();
    let bounds = Constraints::tight(Size::new(100., 80.));
    assert!(tree.layout(bounds).is_err());
    assert!(tree.try_hit_test(Offset::ZERO).is_err());
    reject.set(false);
    tree.layout(bounds).unwrap();
    let baseline = tree.element_with_key(&"baseline".into()).unwrap();
    assert_eq!(tree.baseline(tree.render_id(baseline).unwrap()), Some(20.));
}

#[test]
fn later_layout_failure_preserves_the_last_valid_baseline_and_can_retry_in_place() {
    let reject = Rc::new(Cell::new(false));
    let scene = |target| {
        let reject = reject.clone();
        let child =
            Widget::from(Text::new("X").text_direction(TextDirection::Ltr)).with_key("leaf");
        let baseline = Widget::from(Baseline::new(target, child)).with_key("baseline");
        Widget::from(ConstraintsTransformBox::try_new(
            move |bounds| {
                if reject.get() {
                    Constraints::try_new(100., 50., 0., 50.)
                } else {
                    Ok(bounds)
                }
            },
            baseline,
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(20.)).unwrap();
    let bounds = Constraints::tight(Size::new(100., 80.));
    tree.layout(bounds).unwrap();
    let baseline = tree.element_with_key(&"baseline".into()).unwrap();
    let render = tree.render_id(baseline).unwrap();
    let leaf = tree.element_with_key(&"leaf".into()).unwrap();
    let previous_leaf_bounds = tree.element_bounds(leaf).unwrap();
    assert_eq!(tree.baseline(render), Some(20.));

    reject.set(true);
    tree.update(root, scene(26.)).unwrap();
    assert!(tree.layout(bounds).is_err());
    assert_eq!(tree.baseline(render), Some(20.));
    assert_eq!(tree.element_bounds(leaf), Some(previous_leaf_bounds));

    reject.set(false);
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_id(baseline), Some(render));
    assert_eq!(tree.baseline(render), Some(26.));
    assert_eq!(tree.element_with_key(&"leaf".into()), Some(leaf));
    let now = tree.element_bounds(leaf).unwrap();
    assert_eq!(now.size, previous_leaf_bounds.size);
    assert_eq!(
        now.origin,
        previous_leaf_bounds.origin + Offset::new(0., 6.)
    );
}

#[test]
fn childless_constraints_transform_exposes_a_real_centered_render_kind_before_layout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            ConstraintsTransformBox::empty(ConstraintsTransformBox::unconstrained)
                .alignment(Alignment::CENTER)
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    assert!(tree.children(root).unwrap().is_empty());
    assert_eq!(tree.render_needs_layout(render), Some(true));
    assert_eq!(tree.render_needs_paint(render), Some(true));
    assert!(
        matches!(tree.render_object_kind(render), Some(RenderKind::Unconstrained {
        constrained_axis: None,
        alignment,
        transform: Some(_),
        ..
    }) if *alignment == Alignment::CENTER)
    );
    assert!(tree.try_hit_test(Offset::ZERO).is_err());
    tree.layout(Constraints::at_most(100., 100.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::ZERO));
}

#[test]
fn actual_baseline_layout_can_read_its_measured_padding_child_size() {
    let mut tree = WidgetTree::new();
    let leaf = Widget::from(Padding::all(10., SizedBox::shrink())).with_key("measured");
    let root = tree.mount(Baseline::new(75., leaf).into()).unwrap();
    tree.layout(Constraints::at_most(800., 600.)).unwrap();
    let leaf = tree.element_with_key(&"measured".into()).unwrap();
    let child = tree.element_bounds(leaf).unwrap();
    assert_eq!(child.size, Size::new(20., 20.));
    assert_eq!(child.origin.y + child.size.height, 75.);
    assert_eq!(tree.root_layout_size(), Some(Size::new(20., 75.)));
    assert_eq!(tree.baseline(tree.render_id(root).unwrap()), None);
}

#[test]
fn tight_child_size_remains_exact_under_loose_parent_constraints() {
    let mut tree = WidgetTree::new();
    tree.mount(SizedBox::square(100.).into()).unwrap();
    tree.layout(Constraints::at_most(f32::INFINITY, f32::INFINITY))
        .unwrap();
    let size = tree.root_layout_size().unwrap();
    assert_eq!(size.width, 100.);
    assert_eq!(size.height, 100.);
    assert_eq!(size, Size::new(100., 100.));
}

#[test]
fn a_default_layout_delegate_supplies_size_even_without_a_custom_layout_callback() {
    struct DefaultSize;
    impl SingleChildLayoutDelegate for DefaultSize {
        fn should_relayout(&self, _: &Self) -> bool {
            false
        }
    }
    let mut tree = WidgetTree::new();
    let leaf = Widget::from(SizedBox::square(10.)).with_key("leaf");
    tree.mount(CustomSingleChildLayout::new(DefaultSize, leaf).into())
        .unwrap();
    tree.layout(Constraints::at_most(80., 60.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(80., 60.)));
    let leaf = tree.element_with_key(&"leaf".into()).unwrap();
    let bounds = tree.element_bounds(leaf).unwrap();
    assert_eq!(
        (bounds.origin, bounds.size),
        (Offset::ZERO, Size::new(10., 10.))
    );
}

#[test]
fn four_zero_insets_fill_a_retained_stack_and_respect_the_trailing_hit_edges() {
    use incular_core::Rect;
    use incular_widgets::{Positioned, Stack};

    let key = "fill".into();
    let scene = |width, height| {
        let child = Widget::box_(Size::new(13., 7.), Color::WHITE).with_key("fill");
        let fill = Positioned::new(child).left(0.).top(0.).right(0.).bottom(0.);
        SizedBox::new()
            .width(width)
            .height(height)
            .child(Stack::new([fill]).text_direction(TextDirection::Ltr))
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(100., 100.)).unwrap();
    let loose = Constraints::loose(Size::new(400., 400.));
    let mut retained = None;
    for (width, height) in [(100., 100.), (80., 120.)] {
        tree.update(root, scene(width, height)).unwrap();
        tree.layout(loose).unwrap();
        let child = tree.element_with_key(&key).unwrap();
        let render = tree.render_id(child).unwrap();
        assert_eq!(render, *retained.get_or_insert(render));
        assert_eq!(
            tree.element_bounds(child),
            Some(Rect::from_origin_size(
                Offset::ZERO,
                Size::new(width, height)
            ))
        );
        assert_eq!(
            tree.try_hit_test(Offset::new(width - 0.25, height - 0.25)),
            Ok(Some(render))
        );
        assert_eq!(
            tree.try_hit_test(Offset::new(width, height - 0.25)),
            Ok(None)
        );
        assert_eq!(
            tree.try_hit_test(Offset::new(width - 0.25, height)),
            Ok(None)
        );
    }
}

#[test]
fn measured_padding_relayouts_around_a_real_retained_text_baseline() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    const FAMILY: &str = "Pinned Actual Baseline Ahem";
    incular_text::register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let scene = |inset| {
        let text = Text::new("X").text_direction(TextDirection::Ltr).style(
            incular_text::TextStyle::new()
                .font_family(FAMILY)
                .font_size(10.)
                .height(Some(1.)),
        );
        let leaf = Widget::from(text).with_key("glyph");
        let padded = Widget::from(Padding::all(inset, leaf)).with_key("padded");
        Baseline::new(75., padded).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(10.)).unwrap();
    let mut retained = None;
    for inset in [10., 16.] {
        tree.update(root, scene(inset)).unwrap();
        tree.layout(Constraints::at_most(400., 400.)).unwrap();
        let padded = tree.element_with_key(&"padded".into()).unwrap();
        let render = tree.render_id(padded).unwrap();
        assert_eq!(render, *retained.get_or_insert(render));
        let rect = tree.element_bounds(padded).unwrap();
        assert_eq!(rect.size, Size::new(10. + 2. * inset, 10. + 2. * inset));
        assert_eq!(rect.origin, Offset::new(0., 67. - inset));
        assert_eq!(tree.baseline(render), Some(8. + inset));
        let glyph = tree.element_with_key(&"glyph".into()).unwrap();
        assert_eq!(
            tree.element_bounds(glyph).unwrap().origin,
            Offset::new(inset, 67.)
        );
    }
}
