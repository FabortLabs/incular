use incular_core::Offset;
use incular_rendering::{FillRule, Path, PathBuilder};
use kurbo::{PathEl, Point};

const END: Offset = Offset::new(20., 10.);
const CONTROL: Offset = Offset::new(10., 30.);

type DrawVerb = fn(&mut PathBuilder, Offset);
const VERBS: [(&str, DrawVerb); 4] = [
    ("line", |builder, end| {
        builder.line_to(end);
    }),
    ("quadratic", |builder, end| {
        builder.quadratic_to(CONTROL, end);
    }),
    ("cubic", |builder, end| {
        builder.cubic_to(Offset::new(5., 30.), Offset::new(14., 30.), end);
    }),
    ("conic", |builder, end| {
        builder.conic_to(CONTROL, end, 0.5);
    }),
];

#[test]
fn drawing_implicitly_starts_at_the_origin_for_every_verb() {
    for (name, draw) in VERBS {
        let mut builder = Path::builder();
        builder.close(); // No contour to close.
        draw(&mut builder, END);
        let path = builder.build();
        let ops = path.bez_path().elements();
        assert_eq!(ops.first(), Some(&PathEl::MoveTo(Point::ORIGIN)), "{name}");
        assert_eq!(
            ops.last().and_then(PathEl::end_point),
            Some(Point::new(20., 10.)),
            "{name}"
        );
        assert!(ops.len() > 1, "{name}");
    }
}

#[test]
fn drawing_after_close_starts_at_the_closed_contours_start() {
    for (name, draw) in VERBS {
        let mut builder = Path::builder();
        builder
            .move_to(Offset::new(12., 16.))
            .line_to(Offset::new(25., 23.))
            .line_to(Offset::new(31., 11.))
            .close();
        draw(&mut builder, Offset::new(38., 21.));
        let path = builder.build();
        let ops = path.bez_path().elements();
        assert_eq!(
            &ops[..5],
            &[
                PathEl::MoveTo(Point::new(12., 16.)),
                PathEl::LineTo(Point::new(25., 23.)),
                PathEl::LineTo(Point::new(31., 11.)),
                PathEl::ClosePath,
                PathEl::MoveTo(Point::new(12., 16.)),
            ],
            "{name}"
        );
        assert_eq!(
            ops.last().and_then(PathEl::end_point),
            Some(Point::new(38., 21.)),
            "{name}"
        );
    }
}

#[test]
fn exceptional_conic_weights_emit_the_expected_lines_or_quadratic() {
    for (weight, tail, covers_sample) in [
        (-1., vec![PathEl::LineTo(Point::new(20., 10.))], false),
        (0., vec![PathEl::LineTo(Point::new(20., 10.))], false),
        (
            f32::NEG_INFINITY,
            vec![PathEl::LineTo(Point::new(20., 10.))],
            false,
        ),
        (
            f32::INFINITY,
            vec![
                PathEl::LineTo(Point::new(10., 30.)),
                PathEl::LineTo(Point::new(20., 10.)),
            ],
            true,
        ),
        (
            f32::NAN,
            vec![
                PathEl::LineTo(Point::new(10., 30.)),
                PathEl::LineTo(Point::new(20., 10.)),
            ],
            true,
        ),
        (
            1.,
            vec![PathEl::QuadTo(Point::new(10., 30.), Point::new(20., 10.))],
            true,
        ),
    ] {
        let mut builder = Path::builder();
        builder.move_to(Offset::ZERO).conic_to(CONTROL, END, weight);
        let path = builder.build();
        assert_eq!(&path.bez_path().elements()[1..], tail, "{weight}");
        assert_eq!(
            path.contains(Offset::new(10., 17.), FillRule::NonZero),
            covers_sample,
            "{weight}"
        );
    }
}
