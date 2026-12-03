use std::{cell::RefCell, rc::Rc};

use incular_config::TextDirection;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, FillRule, PaintCommand, Path, Stroke};
use incular_widgets::{
    BorderDirectional, BorderSide, BorderStyle, CircleBorder, OutlinedBorder,
    OutlinedBorderLerpError, RoundedRectangleBorder, ShapeBorder, ShapeDecoration,
    lerp_outlined_border, lerp_shape_border,
};

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(100., 60.))
}

struct Fraction(f32);

impl OutlinedBorder for Fraction {
    fn outline_side(&self) -> BorderSide {
        BorderSide::new(Color::WHITE, 4. * self.0, BorderStyle::Solid)
    }
}

impl ShapeBorder for Fraction {
    fn into_outlined<'a>(self: Rc<Self>) -> Option<Rc<dyn OutlinedBorder + 'a>>
    where
        Self: 'a,
    {
        Some(self)
    }

    fn outer_path(&self, rect: Rect) -> Path {
        RoundedRectangleBorder::default().outer_path(Rect::from_origin_size(
            rect.origin,
            Size::new(rect.size.width * self.0, rect.size.height),
        ))
    }

    fn inner_path(&self, rect: Rect) -> Path {
        self.outer_path(rect)
    }

    fn paint(&self, canvas: &mut Canvas, rect: Rect) {
        let side = self.outline_side();
        canvas.stroke_path(
            self.outer_path(rect).into(),
            side.color,
            Stroke {
                width: side.width,
                ..Stroke::default()
            },
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hook {
    From,
    To,
}

type Calls = Rc<RefCell<Vec<(char, Hook, f32)>>>;

struct Custom {
    name: char,
    supported: Option<Hook>,
    calls: Calls,
}

impl OutlinedBorder for Custom {
    fn outline_side(&self) -> BorderSide {
        BorderSide::NONE
    }
}

impl Custom {
    fn invoke(
        &self,
        hook: Hook,
        other: Option<&dyn ShapeBorder>,
        t: f32,
    ) -> Option<Rc<dyn ShapeBorder>> {
        self.calls.borrow_mut().push((self.name, hook, t));
        (other.is_some() && self.supported == Some(hook))
            .then(|| Rc::new(Fraction(t)) as Rc<dyn ShapeBorder>)
    }
}

impl ShapeBorder for Custom {
    fn outer_path(&self, rect: Rect) -> Path {
        Fraction(1.).outer_path(rect)
    }

    fn inner_path(&self, rect: Rect) -> Path {
        self.outer_path(rect)
    }

    fn lerp_from(&self, other: Option<&dyn ShapeBorder>, t: f32) -> Option<Rc<dyn ShapeBorder>> {
        self.invoke(Hook::From, other, t)
    }

    fn lerp_to(&self, other: Option<&dyn ShapeBorder>, t: f32) -> Option<Rc<dyn ShapeBorder>> {
        self.invoke(Hook::To, other, t)
    }

    fn paint(&self, _: &mut Canvas, _: Rect) {}
}

#[test]
fn absent_and_identical_shared_shapes_do_not_create_an_intermediate_border() {
    assert!(lerp_shape_border(None, None, 0.).is_none());
    let circle: Rc<dyn ShapeBorder> = Rc::new(CircleBorder::default());
    let directional: Rc<dyn ShapeBorder> = Rc::new(BorderDirectional::default());
    assert_eq!(BorderDirectional::lerp_optional(None, None, 0.), None);
    for shape in [circle, directional] {
        let lerped = lerp_shape_border(Some(&shape), Some(&shape), 0.5).unwrap();
        assert!(Rc::ptr_eq(&shape, &lerped));
        for direction in [TextDirection::Ltr, TextDirection::Rtl] {
            assert_eq!(
                shape.outer_path_with_direction(frame(), Some(direction)),
                lerped.outer_path_with_direction(frame(), Some(direction)),
            );
        }
    }

    let calls = Calls::default();
    let custom: Rc<dyn ShapeBorder> = Rc::new(Custom {
        name: 'a',
        supported: Some(Hook::From),
        calls: calls.clone(),
    });
    let lerped = lerp_shape_border(Some(&custom), Some(&custom), 0.5).unwrap();
    assert!(Rc::ptr_eq(&custom, &lerped));
    assert!(calls.borrow().is_empty());
}

#[test]
fn forward_dispatch_falls_back_to_reverse_to_then_reverse_from_with_inverted_time() {
    use Hook::{From, To};
    for (source, target, expected) in [
        (
            None,
            Some(To),
            vec![('b', From, 0.25), ('a', To, 0.25), ('b', To, 0.75)],
        ),
        (
            Some(From),
            None,
            vec![
                ('b', From, 0.25),
                ('a', To, 0.25),
                ('b', To, 0.75),
                ('a', From, 0.75),
            ],
        ),
    ] {
        let calls = Calls::default();
        let a: Rc<dyn ShapeBorder> = Rc::new(Custom {
            name: 'a',
            supported: source,
            calls: calls.clone(),
        });
        let b: Rc<dyn ShapeBorder> = Rc::new(Custom {
            name: 'b',
            supported: target,
            calls: calls.clone(),
        });
        let value = lerp_shape_border(Some(&a), Some(&b), 0.25).unwrap();
        assert_eq!(*calls.borrow(), expected);
        assert_eq!(
            value.outer_path(frame()).bounds().unwrap().size,
            Size::new(75., 60.)
        );
    }
}

#[test]
fn a_custom_reverse_interpolation_reaches_both_hit_testing_and_paint() {
    let trace = Calls::default();
    let a = ShapeDecoration::new(Custom {
        name: 'a',
        supported: None,
        calls: trace.clone(),
    })
    .color(Color::WHITE);
    let b = ShapeDecoration::new(Custom {
        name: 'b',
        supported: Some(Hook::To),
        calls: trace.clone(),
    })
    .color(Color::WHITE);
    let value = ShapeDecoration::lerp_optional(Some(&a), Some(&b), 0.25).unwrap();
    let rect = frame();
    let inside = Offset::new(74., 30.);
    let outside = Offset::new(76., 30.);
    assert!(value.hit_test(rect.size, inside, None));
    assert!(!value.hit_test(rect.size, outside, None));
    let clip = value.get_clip_path(rect, None);
    let list = value.paint_fill(rect.size);
    let [
        PaintCommand::FillPath {
            path, fill_rule, ..
        },
    ] = list.commands()
    else {
        panic!("interpolated outline must fill only its own path");
    };
    assert_eq!(*fill_rule, FillRule::NonZero);
    assert_eq!(path.as_ref(), &clip);
    assert!(!path.contains(outside, *fill_rule));
}

#[test]
fn a_successful_forward_hook_prevents_any_other_interpolation_call() {
    let calls = Calls::default();
    let a: Rc<dyn ShapeBorder> = Rc::new(Custom {
        name: 'a',
        supported: Some(Hook::To),
        calls: calls.clone(),
    });
    let b: Rc<dyn ShapeBorder> = Rc::new(Custom {
        name: 'b',
        supported: Some(Hook::From),
        calls: calls.clone(),
    });
    let value = lerp_shape_border(Some(&a), Some(&b), 0.25).unwrap();
    assert_eq!(*calls.borrow(), [('b', Hook::From, 0.25)]);
    assert_eq!(
        value.outer_path(frame()).bounds().unwrap().size,
        Size::new(25., 60.)
    );
}

#[test]
fn standard_outlines_keep_the_same_geometry_when_endpoints_and_time_are_reversed() {
    use incular_widgets::{OvalBorder, StadiumBorder, StarBorder};
    let outlines: [(&str, Rc<dyn OutlinedBorder>); 5] = [
        ("rounded", Rc::new(RoundedRectangleBorder::default())),
        ("stadium", Rc::new(StadiumBorder::default())),
        ("circle", Rc::new(CircleBorder::default())),
        ("oval", Rc::new(OvalBorder::default())),
        ("star", Rc::new(StarBorder::default())),
    ];

    for (from_name, from) in &outlines {
        for (to_name, to) in &outlines {
            let forward = lerp_outlined_border(Some(from), Some(to), 0.25)
                .unwrap()
                .unwrap();
            let reverse = lerp_outlined_border(Some(to), Some(from), 0.75)
                .unwrap()
                .unwrap();
            assert_eq!(forward.outline_side(), reverse.outline_side());
            let broad_from = from.clone() as Rc<dyn ShapeBorder>;
            let broad_to = to.clone() as Rc<dyn ShapeBorder>;
            let broad = lerp_shape_border(Some(&broad_from), Some(&broad_to), 0.25).unwrap();
            assert_eq!(forward.outer_path(frame()), broad.outer_path(frame()));
            assert_eq!(
                forward.star_geometry().is_some(),
                reverse.star_geometry().is_some(),
                "intermediate family differs for {from_name} → {to_name}",
            );
            assert_eq!(
                forward.rounded_circle_outline().is_some(),
                reverse.rounded_circle_outline().is_some(),
                "intermediate family differs for {from_name} → {to_name}",
            );
            for bounds in [
                frame(),
                Rect::from_origin_size(Offset::new(11., 15.), Size::new(60., 100.)),
            ] {
                let a = forward.outer_path(bounds);
                let b = reverse.outer_path(bounds);
                for step_x in 0..22 {
                    for step_y in 0..19 {
                        let sample = bounds.origin
                            + Offset::new(
                                bounds.size.width * (step_x as f32 + 0.37) / 22.,
                                bounds.size.height * (step_y as f32 + 0.61) / 19.,
                            );
                        assert_eq!(
                            a.contains(sample, FillRule::NonZero),
                            b.contains(sample, FillRule::NonZero),
                            "{from_name} → {to_name} at {sample:?} in {bounds:?}",
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn outlined_dispatch_checks_both_reverse_hooks_and_paints_the_resulting_side() {
    use Hook::{From, To};
    for (source, target, expected) in [
        (
            None,
            Some(To),
            vec![('b', From, 0.25), ('a', To, 0.25), ('b', To, 0.75)],
        ),
        (
            Some(From),
            None,
            vec![
                ('b', From, 0.25),
                ('a', To, 0.25),
                ('b', To, 0.75),
                ('a', From, 0.75),
            ],
        ),
    ] {
        let calls = Calls::default();
        let a: Rc<dyn OutlinedBorder> = Rc::new(Custom {
            name: 'a',
            supported: source,
            calls: calls.clone(),
        });
        let b: Rc<dyn OutlinedBorder> = Rc::new(Custom {
            name: 'b',
            supported: target,
            calls: calls.clone(),
        });
        let result = lerp_outlined_border(Some(&a), Some(&b), 0.25)
            .unwrap()
            .unwrap();
        assert_eq!(*calls.borrow(), expected);
        assert_eq!(result.outline_side().width, 3.);
        assert_eq!(
            result.outer_path(frame()).bounds().unwrap().size,
            Size::new(75., 60.)
        );
        let mut canvas = Canvas::default();
        result.paint(&mut canvas, frame());
        let list = canvas.finish();
        let [PaintCommand::StrokePath { path, stroke, .. }] = list.commands() else {
            panic!("the chosen outline should paint a single stroke");
        };
        assert_eq!(stroke.width, 3.);
        assert_eq!(path.as_ref(), &result.outer_path(frame()));
    }
}

#[test]
fn outlined_interpolation_preserves_identity_and_rejects_unoutlined_hook_results() {
    struct Invalid;
    impl OutlinedBorder for Invalid {
        fn outline_side(&self) -> BorderSide {
            BorderSide::NONE
        }
    }
    impl ShapeBorder for Invalid {
        fn outer_path(&self, rect: Rect) -> Path {
            Fraction(1.).outer_path(rect)
        }
        fn inner_path(&self, rect: Rect) -> Path {
            self.outer_path(rect)
        }
        fn lerp_from(&self, _: Option<&dyn ShapeBorder>, _: f32) -> Option<Rc<dyn ShapeBorder>> {
            Some(Rc::new(BorderDirectional::default()))
        }
        fn paint(&self, _: &mut Canvas, _: Rect) {}
    }
    assert!(lerp_outlined_border(None, None, 0.5).unwrap().is_none());
    let circle: Rc<dyn OutlinedBorder> = Rc::new(CircleBorder::new(BorderSide::new(
        Color::WHITE,
        4.,
        BorderStyle::Solid,
    )));
    assert!(Rc::ptr_eq(
        &circle,
        &lerp_outlined_border(Some(&circle), Some(&circle), 0.5)
            .unwrap()
            .unwrap()
    ));
    let half = lerp_outlined_border(None, Some(&circle), 0.5)
        .unwrap()
        .unwrap();
    assert_eq!(half.outline_side().width, 2.);
    let invalid: Rc<dyn OutlinedBorder> = Rc::new(Invalid);
    assert!(matches!(
        lerp_outlined_border(Some(&circle), Some(&invalid), 0.25),
        Err(OutlinedBorderLerpError)
    ));
}

#[test]
fn typed_outline_interpolation_keeps_directional_corners_until_paint() {
    use incular_widgets::{BorderRadiusDirectional, Radius};

    let border = |width, radius| -> Rc<dyn OutlinedBorder> {
        Rc::new(RoundedRectangleBorder::new(
            BorderSide::new(Color::WHITE, width, BorderStyle::Solid),
            BorderRadiusDirectional {
                top_start: Radius::circular(radius),
                ..BorderRadiusDirectional::ZERO
            },
        ))
    };
    let from = border(2., 24.);
    let to = border(6., 40.);
    let middle = lerp_outlined_border(Some(&from), Some(&to), 0.25)
        .unwrap()
        .unwrap();
    assert_eq!(middle.outline_side().width, 3.);
    assert!(middle.needs_text_direction());
    let near_corner = Offset::new(2., 2.);
    assert!(!middle.hit_test(frame(), near_corner, Some(TextDirection::Ltr)));
    assert!(middle.hit_test(frame(), near_corner, Some(TextDirection::Rtl)));
    let far_corner = Offset::new(98., 2.);
    assert!(middle.hit_test(frame(), far_corner, Some(TextDirection::Ltr)));
    assert!(!middle.hit_test(frame(), far_corner, Some(TextDirection::Rtl)));
}
