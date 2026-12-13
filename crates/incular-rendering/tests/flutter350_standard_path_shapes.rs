use incular_core::{Offset, Rect, Size};
use incular_rendering::Path;
use kurbo::{PathEl, Point};

fn point(x: f32, y: f32) -> Offset {
    Offset::new(x, y)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        origin: point(x, y),
        size: Size { width, height },
    }
}

fn first(path: &Path) -> Option<PathEl> {
    path.bez_path().elements().first().copied()
}

#[test]
fn rectangle_and_oval_keep_their_distinct_starting_points_and_close() {
    let bounds = rect(20., 30., 80., 40.);
    let mut rectangle = Path::builder();
    rectangle.add_rect(bounds);
    let rectangle = rectangle.build();
    assert_eq!(
        rectangle.bez_path().elements(),
        [
            PathEl::MoveTo(Point::new(20., 30.)),
            PathEl::LineTo(Point::new(100., 30.)),
            PathEl::LineTo(Point::new(100., 70.)),
            PathEl::LineTo(Point::new(20., 70.)),
            PathEl::ClosePath,
        ]
    );
    let mut oval = Path::builder();
    oval.add_oval(bounds);
    let oval = oval.build();
    assert_eq!(first(&oval), Some(PathEl::MoveTo(Point::new(100., 50.))));
    assert_eq!(oval.bez_path().elements().last(), Some(&PathEl::ClosePath));
    assert_eq!(oval.bounds(), Some(bounds));
    assert!(oval.contains_filled(point(60., 50.)));
    assert!(!oval.contains_filled(point(21., 31.)));
}

#[test]
fn raw_reflected_rectangles_and_ovals_preserve_winding_not_just_bounds() {
    let bounds = rect(20., 30., 80., 40.);
    let reflected = rect(100., 30., -80., 40.);
    for oval in [false, true] {
        let mut path = Path::builder();
        if oval {
            path.add_oval(reflected);
        } else {
            path.add_rect(reflected);
        }
        let path = path.build();
        let start = if oval {
            Point::new(20., 50.)
        } else {
            Point::new(100., 30.)
        };
        assert_eq!(first(&path), Some(PathEl::MoveTo(start)));
        assert_eq!(path.bounds(), Some(bounds));
        let mut outline = Path::builder();
        if oval {
            outline.add_oval(bounds).add_oval(reflected);
        } else {
            outline.add_rect(bounds).add_rect(reflected);
        }
        assert!(!outline.build().contains_filled(point(60., 50.)));
    }
}

#[test]
fn degenerate_ovals_keep_their_own_moves_and_bounds() {
    for (bounds, start) in [
        (rect(20., 30., 0., 40.), Point::new(20., 50.)),
        (rect(20., 30., 80., 0.), Point::new(100., 30.)),
        (rect(20., 30., 0., 0.), Point::new(20., 30.)),
    ] {
        let mut b = Path::builder();
        b.add_oval(bounds);
        let outline = b.build();
        assert_eq!(first(&outline), Some(PathEl::MoveTo(start)));
        assert_eq!(
            outline.bez_path().elements().last(),
            Some(&PathEl::ClosePath)
        );
        assert_eq!(outline.bounds(), Some(bounds));
    }
}

#[test]
fn polygons_start_separately_and_close_only_when_requested() {
    let points = [point(100., 50.), point(120., 70.), point(80., 80.)];
    for close in [false, true] {
        for count in 0..=3 {
            let mut b = Path::builder();
            b.add_polygon(&points[..count], close);
            let path = b.build();
            let ops = path.bez_path().elements();
            assert_eq!(ops.len(), count + usize::from(count != 0 && close));
            if count > 0 {
                assert_eq!(ops[0], PathEl::MoveTo(Point::new(100., 50.)));
                assert_eq!(ops.last() == Some(&PathEl::ClosePath), close);
            }
        }
    }
    let mut b = Path::builder();
    b.move_to(point(10., 12.))
        .line_to(point(14., 9.))
        .add_polygon(&[], true)
        .add_polygon(&points, false);
    let path = b.build();
    assert_eq!(
        path.bez_path().elements()[2],
        PathEl::MoveTo(Point::new(100., 50.))
    );
}

#[test]
fn an_exact_single_oval_is_recognized_without_guessing_from_path_bounds() {
    let bounds = Rect::from_origin_size(Offset::new(20.25, 0.5), Size::new(60., 36.));
    let mut oval = Path::builder();
    oval.add_oval(bounds);
    let oval = oval.build();
    assert_eq!(oval.axis_aligned_oval_bounds(), Some(bounds));

    let mut rectangle = Path::builder();
    rectangle.add_rect(bounds);
    assert_eq!(rectangle.build().axis_aligned_oval_bounds(), None);

    let mut compound = Path::builder();
    compound.add_oval(bounds).add_oval(bounds);
    assert_eq!(compound.build().axis_aligned_oval_bounds(), None);

    let mut partial = Path::builder();
    partial.add_arc(bounds, 0., std::f32::consts::PI);
    assert_eq!(partial.build().axis_aligned_oval_bounds(), None);
}

#[test]
fn rounded_rects_append_closed_clockwise_rational_corners() {
    use incular_rendering::{CornerRadii, RRect};

    let bounds = rect(10., 20., 100., 50.);
    let mut builder = Path::builder();
    builder.move_to(point(-10., -10.)).line_to(point(-5., -10.));
    builder.add_rrect(RRect::new(
        bounds,
        CornerRadii {
            top_left: 8.,
            top_right: 12.,
            bottom_right: 4.,
            bottom_left: 16.,
        },
    ));
    let path = builder.build();
    let contours = path.compute_metrics(false).collect::<Vec<_>>();
    assert_eq!(contours.len(), 2);
    assert!(!contours[0].is_closed());
    assert!(contours[1].is_closed());
    let start = contours[1].tangent_for_offset(0.).unwrap();
    assert_eq!(start.position, point(10., 54.));
    assert_eq!(start.vector, point(0., -1.));
    assert!(!path.contains_filled(point(10.5, 20.5)));
    assert!(path.contains_filled(point(16., 26.)));
    assert!(path.contains_filled(point(60., 45.)));
}

#[test]
fn square_oval_and_collapsed_rounded_rects_keep_their_own_start_and_lengths() {
    let bounds = rect(10., 20., 100., 50.);
    for (bounds, radii, start, length) in [
        (bounds, Size::ZERO, point(10., 70.), Some(300.)),
        (bounds, Size::new(50., 25.), point(10., 45.), None),
        (
            rect(10., 20., 0., 50.),
            Size::new(8., 8.),
            point(10., 70.),
            Some(100.),
        ),
    ] {
        let mut builder = Path::builder();
        builder.add_elliptical_rrect(bounds, [radii; 4]);
        let path = builder.build();
        let mut metrics = path.compute_metrics(false);
        let contour = metrics.next().unwrap();
        assert!(contour.is_closed());
        assert!(metrics.next().is_none());
        let tangent = contour.tangent_for_offset(0.).unwrap();
        assert_eq!(tangent.position, start);
        assert_eq!(tangent.vector, point(0., -1.));
        assert_eq!(path.bounds(), Some(bounds));
        if let Some(length) = length {
            assert_eq!(contour.length(), length);
        }
    }
}

#[test]
fn rounded_rectangle_sorts_reflected_bounds_before_scaling_radii_together() {
    let mut builder = Path::builder();
    builder.add_elliptical_rrect(rect(110., 70., -100., -50.), [Size::new(200., 100.); 4]);
    let path = builder.build();
    assert_eq!(path.bounds(), Some(rect(10., 20., 100., 50.)));
    let metric = path.compute_metrics(false).next().unwrap();
    let start = metric.tangent_for_offset(0.).unwrap();
    assert_eq!(start.position, point(10., 45.));
    assert_eq!(start.vector, point(0., -1.));
    assert!(!path.contains_filled(point(10.5, 20.5)));
    assert!(path.contains_filled(point(60., 45.)));
}
