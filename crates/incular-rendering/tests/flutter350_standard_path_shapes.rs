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
