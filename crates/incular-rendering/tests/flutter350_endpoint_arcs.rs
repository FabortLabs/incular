use incular_core::Offset;
use incular_rendering::{ArcToPointOptions, Path};
use kurbo::{PathEl, Point};

const START: Offset = Offset::new(100., 50.);
const END: Offset = Offset::new(60., 70.);
const RADIUS: Offset = Offset::new(40., 20.);

fn outline(options: ArcToPointOptions) -> Path {
    let mut path = Path::builder();
    path.move_to(START).arc_to_point(END, options);
    path.build()
}

fn assert_bounds(path: &Path, expected: [f32; 4]) {
    let r = path.bounds().expect("recorded bounds");
    for (actual, expected) in [
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    ]
    .into_iter()
    .zip(expected)
    {
        assert!(
            (actual - expected).abs() < 0.000_15,
            "{actual} vs {expected}"
        );
    }
}

#[test]
fn endpoint_arc_flags_and_rotation_preserve_conic_control_bounds() {
    for (rotation_degrees, large_arc, clockwise, expected) in [
        (0., false, true, [60., 50., 100., 70.]),
        (0., true, false, [20., 30., 100., 70.]),
        (0., true, true, [60., 50., 140., 90.]),
        (30., false, false, [38.914_246, 31.690_758, 100., 70.]),
        (30., false, true, [60., 50., 121.085_73, 88.309_235]),
        (30., true, false, [20.131_47, 18.748_901, 100., 70.]),
        (30., true, true, [60., 50., 139.868_5, 101.251_08]),
        (90., false, true, [60., 50., 104.987_79, 109.975_586]),
    ] {
        let path = outline(ArcToPointOptions {
            radius: RADIUS,
            rotation_degrees,
            large_arc,
            clockwise,
        });
        let elements = path.bez_path().elements();
        assert_eq!(
            elements.first(),
            Some(&PathEl::MoveTo(Point::new(100., 50.)))
        );
        assert_eq!(
            elements.last().and_then(PathEl::end_point),
            Some(Point::new(60., 70.))
        );
        assert!(matches!(elements.get(1), Some(PathEl::CurveTo(..))));
        assert!(!elements.contains(&PathEl::ClosePath));
        assert_bounds(&path, expected);
    }
}

#[test]
fn endpoint_arcs_expand_small_radii_and_ignore_negative_signs() {
    let positive = outline(ArcToPointOptions {
        radius: RADIUS,
        ..Default::default()
    });
    let negative = outline(ArcToPointOptions {
        radius: Offset::new(-40., -20.),
        ..Default::default()
    });
    assert_eq!(negative, positive);
    let expanded = outline(ArcToPointOptions {
        radius: Offset::new(10., 5.),
        ..Default::default()
    });
    assert_bounds(&expanded, [60., 50., 120.000_01, 80.000_01]);
}

#[test]
fn missing_radii_tiny_sweeps_and_equal_endpoints_emit_lines() {
    for radius in [
        Offset::ZERO,
        Offset::new(0., 30.),
        Offset::new(40_000_000., 40_000_000.),
    ] {
        let path = outline(ArcToPointOptions {
            radius,
            ..Default::default()
        });
        assert_eq!(
            path.bez_path().elements(),
            [
                PathEl::MoveTo(Point::new(100., 50.)),
                PathEl::LineTo(Point::new(60., 70.))
            ]
        );
    }
    let mut same = Path::builder();
    same.move_to(START).arc_to_point(
        START,
        ArcToPointOptions {
            radius: RADIUS,
            ..Default::default()
        },
    );
    assert_eq!(
        same.build().bez_path().elements(),
        [
            PathEl::MoveTo(Point::new(100., 50.)),
            PathEl::LineTo(Point::new(100., 50.))
        ]
    );
}

#[test]
fn relative_endpoint_is_based_on_the_last_stored_point_after_close() {
    let options = ArcToPointOptions {
        radius: Offset::new(30., 30.),
        ..Default::default()
    };
    let mut empty = Path::builder();
    empty.relative_arc_to_point(Offset::new(30., 20.), options);
    let empty = empty.build();
    assert!(matches!(
        empty.bez_path().elements()[0],
        PathEl::MoveTo(Point::ORIGIN)
    ));
    assert_bounds(&empty, [0., -1.277_137_4, 30., 20.]);

    for relative in [true, false] {
        let mut path = Path::builder();
        path.move_to(Offset::new(10., 12.))
            .line_to(Offset::new(14., 9.))
            .close();
        let (end, expected) = if relative {
            path.relative_arc_to_point(Offset::new(30., 20.), options);
            (Point::new(44., 29.), [10., 6.579_364, 44., 29.])
        } else {
            path.arc_to_point(Offset::new(40., 32.), options);
            (Point::new(40., 32.), [10., 9., 40., 32.])
        };
        let path = path.build();
        let elements = path.bez_path().elements();
        assert_eq!(elements[2], PathEl::ClosePath);
        assert_eq!(elements[3], PathEl::MoveTo(Point::new(10., 12.)));
        assert_eq!(elements.last().and_then(PathEl::end_point), Some(end));
        assert_bounds(&path, expected);
    }
}
