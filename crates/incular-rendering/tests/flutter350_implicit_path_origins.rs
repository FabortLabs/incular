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

#[test]
fn relative_verbs_match_absolute_path_and_explicit_control_geometry() {
    type Draw = fn(&mut PathBuilder, Offset);
    let pairs: [(Draw, Draw); 4] = [
        (
            |path, start| {
                path.line_to(start + Offset::new(18., 7.));
            },
            |path, _| {
                path.relative_line_to(Offset::new(18., 7.));
            },
        ),
        (
            |path, start| {
                path.quadratic_to(start + Offset::new(10., 18.), start + Offset::new(18., 7.));
            },
            |path, _| {
                path.relative_quadratic_to(Offset::new(10., 18.), Offset::new(18., 7.));
            },
        ),
        (
            |path, start| {
                path.cubic_to(
                    start + Offset::new(2., 14.),
                    start + Offset::new(11., 16.),
                    start + Offset::new(18., 7.),
                );
            },
            |path, _| {
                path.relative_cubic_to(
                    Offset::new(2., 14.),
                    Offset::new(11., 16.),
                    Offset::new(18., 7.),
                );
            },
        ),
        (
            |path, start| {
                path.conic_to(
                    start + Offset::new(10., 18.),
                    start + Offset::new(18., 7.),
                    0.4,
                );
            },
            |path, _| {
                path.relative_conic_to(Offset::new(10., 18.), Offset::new(18., 7.), 0.4);
            },
        ),
    ];
    let begin = Offset::new(22., 31.);
    let last = Offset::new(28., 43.);
    for (absolute, relative) in pairs {
        for (phase, origin) in [(0, Offset::ZERO), (1, last), (2, begin)] {
            let base = || {
                let mut path = Path::builder();
                if phase >= 1 {
                    path.move_to(begin).line_to(last);
                }
                if phase == 2 {
                    path.line_to(Offset::new(41., 38.)).close();
                }
                path
            };
            let mut expected = base();
            absolute(&mut expected, origin);
            let mut actual = base();
            relative(&mut actual, Offset::ZERO);
            assert_eq!(actual.build(), expected.build());
        }
    }

    let mut path = Path::builder();
    path.move_to(begin)
        .line_to(last)
        .close()
        .relative_move_to(Offset::new(4., 6.))
        .relative_line_to(Offset::new(18., 7.));
    assert_eq!(
        &path.build().bez_path().elements()[3..],
        &[
            PathEl::MoveTo(Point::new(26., 37.)),
            PathEl::LineTo(Point::new(44., 44.))
        ]
    );
}
