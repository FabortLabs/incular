//! Paired with the pinned Flutter 3.50 Path.getBounds probe; no GPU required.

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{FillRule, Path};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[test]
fn flutter_350_path_bounds_include_bezier_control_points() {
    let mut rectangle = Path::builder();
    rectangle
        .move_to(Offset::new(10., 10.))
        .line_to(Offset::new(50., 10.))
        .line_to(Offset::new(50., 40.))
        .line_to(Offset::new(10., 40.))
        .close();
    let rectangle = rectangle.build();
    assert_eq!(rectangle.bounds(), Some(rect(10., 10., 40., 30.)));
    assert_eq!(
        rectangle
            .transformed(Transform::translation(Offset::new(2., 5.)))
            .bounds(),
        Some(rect(12., 15., 40., 30.)),
    );

    let mut quadratic = Path::builder();
    quadratic
        .move_to(Offset::new(10., 10.))
        .quadratic_to(Offset::new(30., 50.), Offset::new(50., 10.))
        .close();
    let mut cubic = Path::builder();
    cubic
        .move_to(Offset::new(10., 10.))
        .cubic_to(
            Offset::new(20., 70.),
            Offset::new(40., 70.),
            Offset::new(50., 10.),
        )
        .close();
    let quadratic = quadratic.build();
    let cubic = cubic.build();
    for path in [&quadratic, &cubic] {
        assert!(path.contains(Offset::new(30., 20.), FillRule::NonZero));
        assert!(!path.contains(Offset::new(30., 60.), FillRule::NonZero));
    }
    assert_eq!(
        [quadratic.bounds(), cubic.bounds()],
        [
            Some(rect(10., 10., 40., 40.)),
            Some(rect(10., 10., 40., 60.))
        ],
        "Flutter reports control-point-enclosing bounds, not tight curve bounds"
    );
    assert_eq!(
        [quadratic.tight_bounds(), cubic.tight_bounds()],
        [
            Some(rect(10., 10., 40., 20.)),
            Some(rect(10., 10., 40., 45.))
        ],
        "tight culling bounds retain the actual curve extrema"
    );
    let same_curve = quadratic.transformed(Transform::IDENTITY);
    assert_eq!(same_curve.id(), quadratic.id());
    assert_eq!(same_curve.bounds(), quadratic.bounds());
}

#[test]
fn rational_conic_bounds_retain_the_source_control_through_append_and_transform() {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(4., 6.))
        .conic_to(Offset::new(50., -70.), Offset::new(80., 25.), 0.4)
        .line_to(Offset::new(88., 40.));
    let path = builder.build();
    assert_eq!(path.bounds(), Some(rect(4., -70., 84., 110.)));
    let extent = path.tight_bounds().unwrap();
    assert!(
        extent.origin.y > -70.,
        "culling uses the actual curve: {extent:?}"
    );

    let mut copy = Path::builder();
    copy.move_to(Offset::new(10., 4.))
        .line_to(Offset::new(20., 7.));
    copy.append(&path.transformed(Transform::translation(Offset::new(5., -3.))));
    let copy = copy.build();
    assert_eq!(copy.bounds(), Some(rect(9., -73., 84., 110.)));
    let quarter_turn = Transform::from_kurbo(kurbo::Affine::new([0., 1., -1., 0., 0., 0.]));
    assert_eq!(
        path.transformed(quarter_turn).bounds(),
        Some(rect(-40., 4., 110., 84.))
    );
    assert_eq!(path.transformed(Transform::IDENTITY).id(), path.id());
    for weight in [2., 1_000.] {
        let mut path = Path::builder();
        path.move_to(Offset::new(4., 6.))
            .conic_to(Offset::new(50., -70.), Offset::new(80., 25.), weight)
            .line_to(Offset::new(88., 40.));
        assert_eq!(path.build().bounds(), Some(rect(4., -70., 84., 110.)));
    }
}

#[test]
fn pending_move_is_not_a_reported_control_until_drawn_or_closed() {
    let mut path = Path::builder();
    path.move_to(Offset::new(1., 2.))
        .line_to(Offset::new(4., 6.))
        .move_to(Offset::new(22., 24.));
    assert_eq!(path.build().bounds(), Some(rect(1., 2., 3., 4.)));

    let mut path = Path::builder();
    path.move_to(Offset::new(1., 2.))
        .line_to(Offset::new(4., 6.))
        .move_to(Offset::new(22., 24.))
        .close();
    assert_eq!(path.build().bounds(), Some(rect(1., 2., 21., 22.)));

    let mut path = Path::builder();
    path.move_to(Offset::new(1., 2.))
        .close()
        .move_to(Offset::new(22., 24.));
    assert_eq!(path.build().bounds(), Some(rect(1., 2., 0., 0.)));

    let mut path = Path::builder();
    path.move_to(Offset::new(4., 6.))
        .conic_to(Offset::new(50., -70.), Offset::new(80., 25.), 0.4)
        .move_to(Offset::new(800., 750.));
    assert_eq!(path.build().bounds(), Some(rect(4., -70., 76., 95.)));
}
