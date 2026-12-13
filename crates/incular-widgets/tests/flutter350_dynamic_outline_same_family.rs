//! Dynamic interpolation must not fall back to an endpoint within one family.

use std::rc::Rc;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, Canvas, PaintCommand};
use incular_widgets::{
    BeveledRectangleBorder, BorderRadiusDirectional, BorderSide, BorderStyle,
    ContinuousRectangleBorder, DecoratedShapeBox, Directionality, LinearBorder, LinearBorderEdge,
    OutlinedBorder, Radius, ShapeBorder, ShapeDecoration, SizedBox, Widget, internal::WidgetTree,
    lerp_outlined_border, lerp_shape_border,
};

const COLOR: Color = Color::rgba(28, 230, 71, 255);

fn side(width: f32) -> BorderSide {
    BorderSide::new(COLOR, width, BorderStyle::Solid)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[test]
fn a_top_to_bottom_linear_border_paints_only_the_interpolated_segments() {
    let top: Rc<dyn OutlinedBorder> = Rc::new(LinearBorder {
        side: side(2.),
        top: Some(LinearBorderEdge::default()),
        ..LinearBorder::NONE
    });
    let bottom: Rc<dyn OutlinedBorder> = Rc::new(LinearBorder {
        side: side(6.),
        bottom: Some(LinearBorderEdge::default()),
        ..LinearBorder::NONE
    });
    for (from, to, t) in [(&top, &bottom, 0.25), (&bottom, &top, 0.75)] {
        let typed = lerp_outlined_border(Some(from), Some(to), t)
            .unwrap()
            .unwrap();
        let from = from.clone() as Rc<dyn ShapeBorder>;
        let to = to.clone() as Rc<dyn ShapeBorder>;
        let direct = from.lerp_to(Some(to.as_ref()), t).unwrap();
        let general = lerp_shape_border(Some(&from), Some(&to), t).unwrap();
        assert_eq!(typed.outline_side(), side(3.));
        for outline in [typed as Rc<dyn ShapeBorder>, general, direct] {
            let mut canvas = Canvas::default();
            outline.paint(&mut canvas, rect(0., 0., 100., 60.));
            let list = canvas.finish();
            assert_eq!(
                list.expanded().commands().len(),
                2,
                "no extra edge may paint"
            );
            for (command, expected) in list
                .expanded()
                .commands()
                .iter()
                .zip([rect(12.5, 0., 75., 3.), rect(37.5, 57., 25., 3.)])
            {
                let PaintCommand::FillPath { path, brush, .. } = command else {
                    panic!("a nonzero linear border should fill its edge rectangle");
                };
                assert_eq!(path.bounds(), Some(expected));
                assert_eq!(*brush, Brush::Solid(COLOR));
            }
        }
    }
}

fn direction_check<B: OutlinedBorder + 'static>(
    build: impl Fn(BorderSide, BorderRadiusDirectional) -> B,
) {
    let radius = |top_start, bottom_end| BorderRadiusDirectional {
        top_start: Radius::circular(top_start),
        bottom_end: Radius::circular(bottom_end),
        ..BorderRadiusDirectional::ZERO
    };
    let a: Rc<dyn OutlinedBorder> = Rc::new(build(side(2.), radius(20., 4.)));
    let b: Rc<dyn OutlinedBorder> = Rc::new(build(side(6.), radius(40., 12.)));
    let expected = build(side(3.), radius(25., 6.));
    let bounds = rect(10., 20., 100., 60.);
    for (from, to, t) in [(&a, &b, 0.25), (&b, &a, 0.75)] {
        let value = lerp_outlined_border(Some(from), Some(to), t)
            .unwrap()
            .unwrap();
        let direct = from.lerp_to(Some(to.as_ref()), t).unwrap();
        assert_eq!(value.outline_side(), side(3.));
        assert!(value.needs_text_direction());
        for direction in [Some(TextDirection::Ltr), Some(TextDirection::Rtl)] {
            assert_eq!(
                value.outer_path_with_direction(bounds, direction),
                expected.outer_path_with_direction(bounds, direction)
            );
            assert_eq!(
                value.inner_path_with_direction(bounds, direction),
                expected.inner_path_with_direction(bounds, direction)
            );
            assert_eq!(
                direct.outer_path_with_direction(bounds, direction),
                expected.outer_path_with_direction(bounds, direction)
            );
            let mut actual_paint = Canvas::default();
            let mut expected_paint = Canvas::default();
            value.paint_with_direction(&mut actual_paint, bounds, direction);
            expected.paint_with_direction(&mut expected_paint, bounds, direction);
            assert_eq!(
                actual_paint.finish().commands(),
                expected_paint.finish().commands()
            );
        }
    }

    let a = ShapeDecoration::new(build(side(2.), radius(20., 4.)));
    let b = ShapeDecoration::new(build(side(6.), radius(40., 12.)));
    let decoration = ShapeDecoration::lerp_optional(Some(&a), Some(&b), 0.25)
        .unwrap()
        .into_owned();
    let key = "intermediate outline";
    let scene = |direction| -> Widget {
        Directionality::new(
            direction,
            Widget::from(DecoratedShapeBox::new(
                decoration.clone(),
                SizedBox::expand(),
            ))
            .with_key(key),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TextDirection::Ltr)).unwrap();
    let size = Size::new(100., 60.);
    tree.layout(Constraints::tight(size)).unwrap();
    let before = tree.element_with_key(&key.into()).unwrap();
    for direction in [TextDirection::Ltr, TextDirection::Rtl, TextDirection::Ltr] {
        tree.update(root, scene(direction)).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(tree.element_with_key(&key.into()), Some(before));
        let painted = tree.paint();
        let strokes = painted
            .expanded()
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCommand::StrokePath { .. }))
            .cloned()
            .collect::<Vec<_>>();
        let mut expected_canvas = Canvas::default();
        expected.paint_with_direction(
            &mut expected_canvas,
            rect(0., 0., 100., 60.),
            Some(direction),
        );
        assert_eq!(strokes, expected_canvas.finish().commands());
    }
}

#[test]
fn both_dynamic_rounded_corner_families_keep_their_exact_directional_morph() {
    direction_check(BeveledRectangleBorder::new);
    direction_check(ContinuousRectangleBorder::new);
}

#[test]
fn an_absent_endpoint_still_scales_but_incompatible_families_keep_the_endpoint() {
    let a: Rc<dyn OutlinedBorder> = Rc::new(BeveledRectangleBorder::new(
        side(8.),
        BorderRadiusDirectional::ZERO,
    ));
    let b: Rc<dyn OutlinedBorder> = Rc::new(ContinuousRectangleBorder::new(
        side(6.),
        BorderRadiusDirectional::ZERO,
    ));
    assert!(Rc::ptr_eq(
        &a,
        &lerp_outlined_border(Some(&a), Some(&b), 0.25)
            .unwrap()
            .unwrap()
    ));
    assert!(Rc::ptr_eq(
        &b,
        &lerp_outlined_border(Some(&a), Some(&b), 0.75)
            .unwrap()
            .unwrap()
    ));
    let growing = lerp_outlined_border(None, Some(&a), 0.25).unwrap().unwrap();
    let shrinking = lerp_outlined_border(Some(&a), None, 0.75).unwrap().unwrap();
    assert_eq!(growing.outline_side(), side(2.));
    assert_eq!(shrinking.outline_side(), side(2.));
}
