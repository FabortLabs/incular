use incular_core::{Offset, Rect, Size};
use incular_rendering::Path;
use kurbo::{PathEl, Point};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const OVAL: Rect = Rect {
    origin: Offset::new(20., 30.),
    size: Size {
        width: 80.,
        height: 40.,
    },
};
const RIGHT: Point = Point::new(100., 50.);
const BOTTOM: Point = Point::new(60., 70.);
const TOP: Point = Point::new(60., 30.);

fn bounds(path: &Path) -> [f32; 4] {
    let r = path.bounds().expect("recorded bounds");
    [
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    ]
}

fn point(x: f32, y: f32) -> Offset {
    Offset::new(x, y)
}

fn moves(path: &Path) -> Vec<Point> {
    path.bez_path()
        .elements()
        .iter()
        .filter_map(|op| match op {
            PathEl::MoveTo(p) => Some(*p),
            _ => None,
        })
        .collect()
}

#[test]
fn oval_arc_starts_at_right_and_sweeps_in_screen_coordinates() {
    for (sweep, end, expected_bounds) in [
        (FRAC_PI_2, BOTTOM, [60., 50., 100., 70.]),
        (-FRAC_PI_2, TOP, [60., 30., 100., 50.]),
        (PI, Point::new(20., 50.), [20., 50., 100., 70.]),
        (TAU + FRAC_PI_2, BOTTOM, [60., 50., 100., 70.]),
    ] {
        let mut b = Path::builder();
        b.arc_to(OVAL, 0., sweep, false);
        let path = b.build();
        let ops = path.bez_path().elements();
        assert_eq!(moves(&path), [RIGHT]);
        assert!(
            !ops.iter()
                .any(|op| matches!(op, PathEl::LineTo(_) | PathEl::ClosePath))
        );
        assert_eq!(ops.last().and_then(PathEl::end_point), Some(end));
        assert_eq!(bounds(&path), expected_bounds);
    }
}

#[test]
fn oval_arc_connector_depends_on_force_and_prior_contour_state() {
    for (close, force) in [(false, false), (true, false), (false, true)] {
        let mut b = Path::builder();
        b.move_to(point(10., 12.)).line_to(point(14., 9.));
        if close {
            b.close();
        }
        b.arc_to(OVAL, 0., FRAC_PI_2, force);
        let path = b.build();
        let ops = path.bez_path().elements();
        if force {
            assert_eq!(ops[2], PathEl::MoveTo(RIGHT));
        } else if close {
            assert_eq!(ops[3], PathEl::MoveTo(Point::new(10., 12.)));
            assert_eq!(ops[4], PathEl::LineTo(RIGHT));
        } else {
            assert_eq!(ops[2], PathEl::LineTo(RIGHT));
        }
    }
    let mut b = Path::builder();
    b.arc_to(OVAL, 0., FRAC_PI_2, false)
        .arc_to(OVAL, FRAC_PI_2, FRAC_PI_2, false);
    let path = b.build();
    assert_eq!(moves(&path), [RIGHT]);
    assert!(
        !path
            .bez_path()
            .elements()
            .iter()
            .any(|op| matches!(op, PathEl::LineTo(_)))
    );
}

#[test]
fn zero_sweep_arc_to_can_connect_but_add_arc_is_a_no_op() {
    let mut b = Path::builder();
    b.move_to(point(10., 12.))
        .line_to(point(14., 9.))
        .add_arc(OVAL, FRAC_PI_2, 0.);
    assert_eq!(bounds(&b.build()), [10., 9., 14., 12.]);
    let mut b = Path::builder();
    b.move_to(point(10., 12.))
        .line_to(point(14., 9.))
        .arc_to(OVAL, FRAC_PI_2, 0., false);
    let path = b.build();
    assert_eq!(
        path.bez_path().elements().last(),
        Some(&PathEl::LineTo(BOTTOM))
    );
    assert_eq!(bounds(&path), [10., 9., 60., 70.]);
}

#[test]
fn only_add_arc_closes_a_cardinal_full_turn() {
    for (start, sweep, begin) in [
        (0., TAU + FRAC_PI_2, RIGHT),
        (FRAC_PI_2, -TAU, BOTTOM),
        (FRAC_PI_2 + 0.000_001, TAU, BOTTOM),
    ] {
        let mut b = Path::builder();
        b.add_arc(OVAL, start, sweep);
        let path = b.build();
        assert_eq!(bounds(&path), [20., 30., 100., 70.]);
        assert_eq!(moves(&path), [begin]);
        assert_eq!(path.bez_path().elements().last(), Some(&PathEl::ClosePath));
        assert!(path.contains_filled(point(60., 50.)));
        assert!(!path.contains_filled(point(21., 31.)));
    }
    for (sweep, y) in [(TAU, 50_f32.next_up()), (-TAU, 50_f32.next_down())] {
        let mut b = Path::builder();
        b.arc_to(OVAL, 0., sweep, false);
        assert_eq!(
            b.build().bez_path().elements(),
            [PathEl::MoveTo(Point::new(100., f64::from(y)))]
        );
    }
}

#[test]
fn noncardinal_long_sweeps_use_directional_endpoint_rounding() {
    let mut positive = Path::builder();
    positive.arc_to(OVAL, 0.3, TAU, false);
    let positive = positive.build();
    assert_ne!(
        positive.bez_path().elements().last(),
        Some(&PathEl::ClosePath)
    );
    assert!(positive.contains_filled(point(60., 50.)));
    let expected = [9.965_733, 24.982_866, 110.034_27, 75.017_136];
    for (actual, expected) in bounds(&positive).into_iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 0.000_05,
            "{actual} vs {expected}"
        );
    }
    let mut negative = Path::builder();
    negative.arc_to(OVAL, 0.3, -TAU, false);
    let negative = negative.build();
    assert_eq!(negative.bez_path().elements().len(), 1);
    assert_eq!(moves(&negative).len(), 1);

    let mut almost = Path::builder();
    almost.arc_to(OVAL, 0., TAU - 0.000_001, false);
    let almost = almost.build();
    assert!(almost.contains_filled(point(60., 50.)));
    assert_ne!(
        almost.bez_path().elements().last(),
        Some(&PathEl::ClosePath)
    );
}

#[test]
fn a_point_oval_can_connect_but_an_empty_added_arc_cannot() {
    let mut b = Path::builder();
    let collapsed = Rect::from_origin_size(point(100., 65.), Size::ZERO);
    b.move_to(point(10., 12.))
        .line_to(point(14., 9.))
        .add_arc(collapsed, 0.2, FRAC_PI_2);
    assert_eq!(bounds(&b.build()), [10., 9., 14., 12.]);
    let mut b = Path::builder();
    b.move_to(point(10., 12.))
        .line_to(point(14., 9.))
        .arc_to(collapsed, 0.2, FRAC_PI_2, false);
    let path = b.build();
    assert_eq!(
        path.bez_path().elements().last(),
        Some(&PathEl::LineTo(Point::new(100., 65.)))
    );
    assert_eq!(bounds(&path), [10., 9., 100., 65.]);
}
