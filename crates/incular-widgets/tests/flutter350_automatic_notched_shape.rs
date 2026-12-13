//! Actual filled regions of renderer-neutral automatic notched outlines.

use incular_core::{Offset, Rect, Size};
use incular_rendering::{FillRule, Path};
use incular_widgets::{
    AutomaticNotchedShape, BorderRadius, BorderSide, CircleBorder, NotchedShape,
    RoundedRectangleBorder, ShapeBorder,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn samples(actual: &Path, expected: &Path, region: Rect, spacing: f32) {
    let nx = (region.size.width / spacing) as usize;
    let ny = (region.size.height / spacing) as usize;
    for i in 0..nx {
        for j in 0..ny {
            let point =
                region.origin + Offset::new((i as f32 + 0.5) * spacing, (j as f32 + 0.5) * spacing);
            assert_eq!(
                actual.contains(point, FillRule::NonZero),
                expected.contains(point, FillRule::NonZero),
                "{point:?}",
            );
        }
    }
}

#[test]
fn automatic_notch_subtracts_the_rectangular_guest_in_negative_coordinates() {
    let host = rect(-200., -100., 50., 100.);
    let guest = rect(-175., -110., 100., 100.);
    let shape = AutomaticNotchedShape::new(RoundedRectangleBorder::default())
        .with_guest(RoundedRectangleBorder::default());
    let actual = shape.outer_path(host, Some(guest));
    let mut expected = Path::builder();
    expected
        .move_to(Offset::new(-200., -100.))
        .line_to(Offset::new(-175., -100.))
        .line_to(Offset::new(-175., -10.))
        .line_to(Offset::new(-150., -10.))
        .line_to(Offset::new(-150., 0.))
        .line_to(Offset::new(-200., 0.))
        .close();
    let expected = expected.build();
    samples(&actual, &expected, rect(-300., -300., 600., 600.), 6.);

    // Reproduce the blind spot of Flutter's original area matcher: with
    // the negative origin dropped, the original (wrong) lower-right cut
    // appears equal to the real upper-right notch. This is a control only.
    let mut literal_original = Path::builder();
    literal_original
        .move_to(Offset::new(-200., -100.))
        .line_to(Offset::new(-150., -100.))
        .line_to(Offset::new(-150., -10.))
        .line_to(Offset::new(-175., -10.))
        .line_to(Offset::new(-175., 0.))
        .line_to(Offset::new(-200., 0.))
        .close();
    let literal_original = literal_original.build();
    samples(&actual, &literal_original, rect(0., 0., 600., 600.), 6.);
    let upper_right = Offset::new(-171., -99.);
    let lower_right = Offset::new(-171., -5.);
    assert!(!actual.contains(upper_right, FillRule::NonZero));
    assert!(actual.contains(lower_right, FillRule::NonZero));
    assert!(literal_original.contains(upper_right, FillRule::NonZero));
    assert!(!literal_original.contains(lower_right, FillRule::NonZero));
}

#[test]
fn an_absent_guest_border_or_rectangle_preserves_the_host_path() {
    let host = rect(-200., -100., 50., 100.);
    let border = RoundedRectangleBorder::default();
    let expected = border.outer_path(host);
    let shape = AutomaticNotchedShape::new(border);
    let guest = rect(-175., -110., 100., 100.);
    assert_eq!(shape.outer_path(host, Some(guest)).id(), expected.id());
    let with_guest = shape.with_guest(border);
    let actual = with_guest.outer_path(host, None);
    assert_eq!(actual.id(), expected.id());
    samples(&actual, &expected, rect(-300., -300., 600., 600.), 6.);
}

#[test]
fn curved_notches_never_fill_the_guests_exterior_or_the_hole() {
    let host = rect(0., 0., 200., 100.);
    let host_border = RoundedRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(12.));
    let guest_border = CircleBorder::default();
    let shape = AutomaticNotchedShape::new(host_border).with_guest(guest_border);
    let whole_host = host_border.outer_path(host);

    for guest in [rect(95., -15., 60., 60.), rect(95., 20., 50., 50.)] {
        let actual = shape.outer_path(host, Some(guest));
        let cutout = guest_border.outer_path(guest);
        for x in -15..215 {
            for y in -20..120 {
                let point = Offset::new(x as f32 + 0.37, y as f32 + 0.41);
                assert_eq!(
                    actual.contains(point, FillRule::NonZero),
                    whole_host.contains(point, FillRule::NonZero)
                        && !cutout.contains(point, FillRule::NonZero),
                    "guest {guest:?}, point {point:?}",
                );
            }
        }
    }
}
