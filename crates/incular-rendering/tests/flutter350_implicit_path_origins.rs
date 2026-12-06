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

#[test]
fn a_later_move_replaces_the_undrawn_contour_without_widening_bounds() {
    let start = Offset::new(20., 30.);
    let end = Offset::new(35., 52.);
    let mut expected = Path::builder();
    expected.move_to(start).line_to(end);
    let expected = expected.build();

    for relative in [false, true] {
        let mut path = Path::builder();
        path.move_to(Offset::new(90., 100.));
        if relative {
            path.relative_move_to(Offset::new(-70., -70.));
        } else {
            path.move_to(start);
        }
        let point_only = path.build();
        let bounds = point_only.bounds().unwrap();
        assert_eq!(bounds.origin, start);
        assert_eq!(bounds.size, incular_core::Size::ZERO);
        let mut drawn = Path::builder();
        drawn.append(&point_only).line_to(end);
        assert_eq!(drawn.build(), expected);
    }
}

#[test]
fn repeated_close_keeps_a_single_closed_contour() {
    let build = |twice| {
        let mut path = Path::builder();
        path.move_to(Offset::new(12., 14.))
            .line_to(Offset::new(28., 43.))
            .close();
        if twice {
            path.close();
        }
        path.build()
    };
    let once = build(false);
    let twice = build(true);
    assert_eq!(once, twice);
}

#[test]
fn affine_add_and_extend_only_connect_the_first_contour_when_requested() {
    use incular_core::Transform;

    let mut source = Path::builder();
    source
        .move_to(Offset::new(7., 12.))
        .line_to(Offset::new(13., 20.))
        .move_to(Offset::new(22., 43.))
        .line_to(Offset::new(34., 50.));
    let source = source.build();
    for state in 0..4 {
        let base = || {
            let mut b = Path::builder();
            if state >= 1 {
                b.move_to(Offset::new(40., 9.));
            }
            if state >= 2 {
                b.line_to(Offset::new(55., 3.));
            }
            if state == 3 {
                b.close();
            }
            b
        };
        for extend in [false, true] {
            let mut actual = base();
            let matrix = Some(Transform::scale_non_uniform(2., 3.));
            if extend {
                actual.extend_with_path(&source, Offset::new(3., 5.), matrix);
            } else {
                actual.add_path(&source, Offset::new(3., 5.), matrix);
            }
            let mut expected = base();
            if extend && state != 0 {
                expected.line_to(Offset::new(17., 41.));
            } else {
                expected.move_to(Offset::new(17., 41.));
            }
            expected
                .line_to(Offset::new(29., 65.))
                .move_to(Offset::new(47., 134.))
                .line_to(Offset::new(71., 155.));
            assert_eq!(
                actual.build(),
                expected.build(),
                "state {state}, extend {extend}"
            );
        }
    }
}

#[test]
fn extending_from_a_matching_point_skips_the_connector_without_losing_a_conic_control() {
    let mut source = Path::builder();
    source.move_to(Offset::new(22., 24.));
    let pending = source.build();
    let base = || {
        let mut path = Path::builder();
        path.move_to(Offset::new(1., 2.))
            .line_to(Offset::new(4., 6.));
        path
    };
    let mut added = base();
    added.add_path(&pending, Offset::ZERO, None);
    assert_eq!(
        added.build().bounds().unwrap().size,
        incular_core::Size::new(3., 4.)
    );
    let mut extended = base();
    extended.extend_with_path(&pending, Offset::ZERO, None);
    assert_eq!(
        extended.build().bounds().unwrap().size,
        incular_core::Size::new(21., 22.)
    );

    let mut conic = Path::builder();
    conic
        .move_to(Offset::new(4., 6.))
        .conic_to(Offset::new(10., -38.), Offset::new(22., 24.), 0.4);
    let mut joined = base();
    joined.extend_with_path(&conic.build(), Offset::ZERO, None);
    let mut expected = base();
    expected.conic_to(Offset::new(10., -38.), Offset::new(22., 24.), 0.4);
    assert_eq!(joined.build(), expected.build());
}

#[test]
fn reset_discards_conic_metadata_and_restarts_relative_path_at_zero() {
    let mut path = Path::builder();
    path.move_to(Offset::new(12., 14.))
        .conic_to(Offset::new(30., -100.), Offset::new(40., 25.), 0.4)
        .close()
        .move_to(Offset::new(300., 400.));
    path.reset().relative_line_to(Offset::new(8., 6.));
    let path = path.build();

    let mut fresh = Path::builder();
    fresh.line_to(Offset::new(8., 6.));
    let fresh = fresh.build();
    assert_eq!(path, fresh);
    assert_eq!(path.bounds(), fresh.bounds());
    assert_eq!(path.tight_bounds(), fresh.tight_bounds());
}
