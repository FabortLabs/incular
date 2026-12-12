use incular_core::Offset;
use incular_rendering::{ArcToPointOptions, FillRule, Path, PathBuilder};
use kurbo::PathEl;

fn triangle(builder: &mut PathBuilder, reverse: bool) {
    let (a, b) = (Offset::new(30., 10.), Offset::new(30., 30.));
    let (a, b) = if reverse { (b, a) } else { (a, b) };
    builder.move_to(Offset::new(10., 10.)).line_to(a).line_to(b);
}

#[test]
fn containment_fills_an_open_arc_as_though_joined_by_a_chord() {
    let mut path = Path::builder();
    path.move_to(Offset::new(100., 50.)).arc_to_point(
        Offset::new(60., 70.),
        ArcToPointOptions {
            radius: Offset::new(10., 5.),
            ..Default::default()
        },
    );
    let path = path.build();
    assert_ne!(path.bez_path().elements().last(), Some(&PathEl::ClosePath));
    assert!(path.contains_filled(Offset::new(90., 65.)));
    assert!(!path.contains_filled(Offset::new(70., 55.)));
}

#[test]
fn open_polygon_fills_like_a_closed_polygon_without_a_stroke_edge() {
    let mut open = Path::builder();
    triangle(&mut open, false);
    let open = open.build();
    let mut closed = Path::builder();
    triangle(&mut closed, false);
    closed.close();
    let closed = closed.build();
    for (point, included) in [
        (Offset::new(24., 16.), true),
        (Offset::new(16., 24.), false),
        (Offset::new(36., 16.), false),
        (Offset::new(20., 20.), true),
    ] {
        assert_eq!(closed.contains_filled(point), included);
        assert_eq!(open.contains_filled(point), included);
    }
    assert_eq!(open.bez_path().segments().count(), 2);
    assert_eq!(closed.bez_path().segments().count(), 3);
}

#[test]
fn implicit_edges_participate_in_both_fill_rules_without_a_phantom_contour() {
    let inside = Offset::new(24., 16.);
    let outside = Offset::new(16., 24.);
    let mut doubled = Path::builder();
    triangle(&mut doubled, false);
    triangle(&mut doubled, false);
    doubled.move_to(Offset::new(80., 80.));
    let doubled = doubled.build();
    assert!(doubled.contains(inside, FillRule::NonZero));
    assert!(!doubled.contains(outside, FillRule::NonZero));
    assert!(!doubled.contains(inside, FillRule::EvenOdd));
    let mut cancelled = Path::builder();
    triangle(&mut cancelled, false);
    triangle(&mut cancelled, true);
    let cancelled = cancelled.build();
    assert!(!cancelled.contains(inside, FillRule::NonZero));
    assert!(!cancelled.contains(outside, FillRule::NonZero));
}
