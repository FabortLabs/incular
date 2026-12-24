use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints, CrossAxisAlignment, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{GradientStops, PaintCommand};
use incular_widgets::{
    BoxDecoration, BoxRadialGradient, BoxShadow, Column, ConstraintsTransformBox,
    ConstraintsTransformPreset, DecoratedBox, Padding, SizedBox, Widget,
    internal::{ElementId, Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn bounds(tree: &WidgetTree, id: ElementId) -> Rect {
    tree.element_bounds(id).unwrap()
}

#[test]
fn constraint_transform_diagnostics_describe_the_preset_that_actually_lays_out() {
    use ConstraintsTransformPreset as Preset;
    let loose = ConstraintsTransformBox::from_preset(Preset::Unconstrained);
    assert_eq!(
        loose.to_string(),
        "ConstraintsTransformBox(alignment: Alignment.center, constraints transform: unconstrained)"
    );
    let wide = ConstraintsTransformBox::from_preset(Preset::WidthUnconstrained)
        .alignment(Alignment::TOP_RIGHT)
        .text_direction(TextDirection::Rtl)
        .child(Widget::box_(Size::new(200., 200.), GREEN));
    let expected = "ConstraintsTransformBox(alignment: Alignment.topRight, textDirection: rtl, constraints transform: width constraints removed)";
    assert_eq!(wide.to_string(), expected);
    assert_eq!(
        wide.clone()
            .debug_transform_label("diagnostic label")
            .debug_transform_label("")
            .to_string(),
        expected
    );

    let mut tree = WidgetTree::new();
    let root = tree.mount(wide.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let child = tree.children(root).unwrap()[0];
    assert_eq!(bounds(&tree, root).size, Size::new(100., 100.));
    assert_eq!(
        bounds(&tree, child),
        Rect::from_origin_size(Offset::new(-100., 0.), Size::new(200., 100.))
    );
}

#[test]
fn reporting_a_custom_transform_never_executes_it() {
    let calls = Rc::new(Cell::new(0));
    let scene = ConstraintsTransformBox::new(
        {
            let calls = calls.clone();
            move |constraints| {
                calls.set(calls.get() + 1);
                constraints
            }
        },
        Widget::box_(Size::new(30., 20.), GREEN),
    );
    assert_eq!(
        scene.to_string(),
        "ConstraintsTransformBox(alignment: Alignment.center)"
    );
    let scene = scene.debug_transform_label("preserve limits");
    assert_eq!(
        scene.to_string(),
        "ConstraintsTransformBox(alignment: Alignment.center, constraints transform: preserve limits)"
    );
    assert_eq!(calls.get(), 0);
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::at_most(100., 100.)).unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(tree.root_layout_size(), Some(Size::new(30., 20.)));
}

#[test]
fn the_gradient_and_shadow_root_sizes_to_the_entire_view() {
    let decoration = BoxDecoration::new()
        .color(GREEN)
        .aligned_radial_gradient(
            BoxRadialGradient::new(GradientStops::even(&[
                Color::rgba(255, 0, 255, 255),
                Color::rgba(255, 255, 0, 255),
            ]))
            .center(Alignment::TOP_LEFT)
            .radius(1.8),
        )
        .box_shadow([
            BoxShadow::new(Color::rgba(0, 0, 0, 51), Offset::new(0., 3.), 3., -2.),
            BoxShadow::new(Color::rgba(0, 0, 0, 36), Offset::new(0., 3.), 4., 0.),
            BoxShadow::new(Color::rgba(0, 0, 0, 31), Offset::new(0., 1.), 8., 0.),
        ]);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            DecoratedBox::new(SizedBox::shrink())
                .decoration(decoration)
                .into(),
        )
        .unwrap();
    assert_eq!(tree.element_layout_size(root), None);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(
        bounds(&tree, root),
        Rect::from_origin_size(Offset::ZERO, VIEW)
    );
    assert!(!tree.paint().is_empty());
}

#[test]
fn a_stretching_column_deflates_then_restores_fifty_pixel_padding() {
    let fixed = Widget::from(SizedBox::new().height(100.)).with_key(1_u64);
    let inner = Widget::from(DecoratedBox::new(fixed).background(GREEN)).with_key(2_u64);
    let padding = Widget::from(Padding::new(EdgeInsets::all(50.), inner)).with_key(3_u64);
    let flex =
        Widget::from(Column::new([padding]).cross_axis_alignment(CrossAxisAlignment::Stretch))
            .with_key(4_u64);
    let outer = Widget::from(DecoratedBox::new(flex).background(BLUE)).with_key(5_u64);
    let mut tree = WidgetTree::new();
    tree.mount(outer).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    for (key, origin, size) in [
        (1_u64, Offset::new(50., 50.), Size::new(700., 100.)),
        (2, Offset::new(50., 50.), Size::new(700., 100.)),
        (3, Offset::ZERO, Size::new(800., 200.)),
        (4, Offset::ZERO, VIEW),
        (5, Offset::ZERO, VIEW),
    ] {
        let id = tree.element_with_key(&Key::from(key)).unwrap();
        assert_eq!(bounds(&tree, id), Rect::from_origin_size(origin, size));
    }
}

#[test]
fn an_empty_decoration_still_takes_the_deflated_tight_size() {
    let leaf = Widget::from(DecoratedBox::new(SizedBox::shrink()).decoration(BoxDecoration::new()))
        .with_key(1_u64);
    let mut tree = WidgetTree::new();
    tree.mount(
        DecoratedBox::new(Padding::new(EdgeInsets::all(10.), leaf))
            .decoration(BoxDecoration::new())
            .into(),
    )
    .unwrap();
    let leaf = tree.element_with_key(&Key::from(1_u64)).unwrap();
    assert_eq!(tree.element_layout_size(leaf), None);
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(
        bounds(&tree, leaf),
        Rect::from_origin_size(Offset::new(10., 10.), Size::new(780., 580.))
    );
    assert!(
        !tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|cmd| matches!(
                cmd,
                PaintCommand::Rect { .. }
                    | PaintCommand::HardEdgeRect { .. }
                    | PaintCommand::RRect { .. }
            ))
    );
}

fn unconstrained_intrinsics(vertical: bool) {
    let child = if vertical {
        SizedBox::new().height(200.)
    } else {
        SizedBox::new().width(200.)
    };
    let scene = ConstraintsTransformBox::new(ConstraintsTransformBox::unconstrained, child)
        .alignment(Alignment::CENTER);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::at_most(100., 100.)).unwrap();
    let render = tree.render_id(root).unwrap();
    let (width, height) = if vertical { (0., 200.) } else { (200., 0.) };
    assert_eq!(tree.min_intrinsic_width(render, 100.), Some(width));
    assert_eq!(tree.max_intrinsic_width(render, 100.), Some(width));
    assert_eq!(tree.min_intrinsic_height(render, 100.), Some(height));
    assert_eq!(tree.max_intrinsic_height(render, 100.), Some(height));
}

#[test]
fn vertically_overflowing_unconstrained_box_keeps_intrinsic_height_without_inventing_width() {
    unconstrained_intrinsics(true);
}

#[test]
fn horizontally_overflowing_unconstrained_box_keeps_intrinsic_width_without_inventing_height() {
    unconstrained_intrinsics(false);
}

#[test]
fn a_constraint_mapper_transforms_cross_axis_probes_and_dry_baseline_without_layout() {
    use incular_config::TextDirection;
    use incular_widgets::Text;

    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            ConstraintsTransformBox::new(
                |_| Constraints::at_most(40., 200.),
                Text::new("word word word word").text_direction(TextDirection::Ltr),
            )
            .alignment(Alignment::CENTER)
            .into(),
        )
        .unwrap();
    let inner = tree.children(root).unwrap()[0];
    let child = tree.render_id(inner).unwrap();
    let outer = tree.render_id(root).unwrap();
    let wrapped_height = tree.min_intrinsic_height(child, 40.).unwrap();
    assert!(wrapped_height > tree.min_intrinsic_height(child, 150.).unwrap());
    assert_eq!(tree.min_intrinsic_height(outer, 150.), Some(wrapped_height));
    let natural_width = tree.max_intrinsic_width(child, 200.).unwrap();
    assert!(natural_width > 40.);
    assert_eq!(tree.max_intrinsic_width(outer, 100.), Some(natural_width));

    let transformed = Constraints::at_most(40., 200.);
    let loose_parent = Constraints::at_most(150., 200.);
    let child_size = tree.dry_layout_size(child, transformed).unwrap();
    assert_eq!(tree.dry_layout_size(outer, loose_parent), Some(child_size));
    let target_size = Size::new(150., 200.);
    let tight_parent = Constraints::tight(target_size);
    assert_eq!(tree.dry_layout_size(outer, tight_parent), Some(target_size));
    let baseline = tree.dry_alphabetic_baseline(child, transformed).unwrap();
    assert_eq!(
        tree.dry_alphabetic_baseline(outer, tight_parent),
        Some(baseline + (target_size.height - child_size.height) / 2.),
    );
    assert_eq!(tree.element_layout_size(root), None);
    assert_eq!(tree.element_layout_size(inner), None);
    tree.layout(tight_parent).unwrap();
    assert_eq!(tree.element_layout_size(root), Some(target_size));
    assert_eq!(tree.element_layout_size(inner), Some(child_size));
}

#[test]
fn empty_sized_box_expands_at_layout_but_contributes_no_intrinsic_extent() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(SizedBox::expand().into()).unwrap();
    let render = tree.render_id(root).unwrap();
    let limit = Size::new(180., 90.);
    let loose = Constraints::loose(limit);
    assert_eq!(tree.min_intrinsic_width(render, 90.), Some(0.));
    assert_eq!(tree.max_intrinsic_width(render, 90.), Some(0.));
    assert_eq!(tree.min_intrinsic_height(render, 180.), Some(0.));
    assert_eq!(tree.max_intrinsic_height(render, 180.), Some(0.));
    assert_eq!(tree.dry_layout_size(render, loose), Some(limit));
    assert_eq!(tree.element_layout_size(root), None);
    tree.layout(loose).unwrap();
    assert_eq!(tree.element_layout_size(root), Some(limit));

    tree.update(
        root,
        SizedBox::new().width(40.).height(f32::INFINITY).into(),
    )
    .unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.min_intrinsic_width(render, 90.), Some(40.));
    assert_eq!(tree.max_intrinsic_height(render, 180.), Some(0.));
    assert_eq!(
        tree.dry_layout_size(render, loose),
        Some(Size::new(40., 90.))
    );
    tree.layout(loose).unwrap();
    assert_eq!(tree.element_layout_size(root), Some(Size::new(40., 90.)));
}
