//! `Path::from_svg`, `Path::dashed` and `Path::stroked`.

use incular_core::{Offset, Rect, Size};
use incular_rendering::{FillRule, LineCap, Path, Stroke};

fn path(data: &str) -> Path {
    Path::from_svg(data).unwrap_or_else(|error| panic!("{data:?}: {error}"))
}

fn assert_bounds(path: &Path, [left, top, right, bottom]: [f32; 4]) {
    let bounds = path.tight_bounds().expect("a path with bounds");
    let sides = [
        bounds.origin.x,
        bounds.origin.y,
        bounds.origin.x + bounds.size.width,
        bounds.origin.y + bounds.size.height,
    ];
    let near = std::iter::zip(sides, [left, top, right, bottom])
        .all(|(side, wanted)| (side - wanted).abs() < 0.02);
    assert!(near, "{sides:?} != {:?}", [left, top, right, bottom]);
}

#[test]
fn every_command_has_an_absolute_and_a_relative_form() {
    for (absolute, relative) in [
        ("M10 20L30 40", "m10 20l20 20"),
        ("M10 20H30V40Z", "m10 20h20v20z"),
        (
            "M10 20C20 0 30 0 40 20S60 40 70 20",
            "m10 20c10-20 20-20 30 0s20 20 30 0",
        ),
        ("M10 20Q20 0 30 20T50 20", "m10 20q10-20 20 0t20 0"),
        ("M10 20A5 5 0 0 1 20 20", "m10 20a5 5 0 0 1 10 0"),
        ("M10 20L20 20ZL30 30", "m10 20l10 0zl20 10"),
    ] {
        let (absolute, relative) = (path(absolute), path(relative));
        assert_eq!(
            absolute.bez_path().elements(),
            relative.bez_path().elements()
        );
    }
}

#[test]
fn numbers_need_no_separator_where_they_are_clear() {
    let spaced = path("M 0.5 -0.5 L 10 -20 L 0.25 0.75");
    for data in [
        "M.5-.5L10-20L.25.75",
        "M.5-.5 10-20 .25.75",
        "M5e-1,-5E-1L1e1-2e+1.25.75",
    ] {
        assert_eq!(
            path(data).bez_path().elements(),
            spaced.bez_path().elements(),
            "{data}"
        );
    }
    // Flags of an arc are one digit each.
    assert_eq!(
        path("M0 0a5 5 0 1010 0").bez_path().elements(),
        path("M0 0 a 5 5 0 1 0 10 0").bez_path().elements()
    );
}

#[test]
fn arcs_follow_their_flags() {
    assert_bounds(&path("M0 0A10 10 0 0 1 20 0"), [0., -10., 20., 0.]);
    assert_bounds(&path("M0 0A10 10 0 0 0 20 0"), [0., 0., 20., 10.]);
    // Radii that can't reach are enlarged; none make a line.
    assert_bounds(&path("M0 0A1 1 0 0 1 20 0"), [0., -10., 20., 0.]);
    assert_bounds(&path("M0 0A0 5 0 0 1 20 0"), [0., 0., 20., 0.]);
}

#[test]
fn a_mistake_ends_the_path_and_says_where() {
    for (data, position) in [
        ("L10 10", 0),
        ("M0 0L10", 7),
        ("M0 0L10 10 X5 5", 11),
        ("M0 0A5 5 0 2 0 10 0", 11),
    ] {
        let error = Path::from_svg(data).expect_err(data);
        assert_eq!(error.position(), position, "{data}: {error}");
    }
    let drawn = Path::from_svg("M0 0L10 10 oops").unwrap_err().into_drawn();
    assert_eq!(
        drawn.bez_path().elements(),
        path("M0 0L10 10").bez_path().elements()
    );
    assert!(path("").bez_path().elements().is_empty());
    assert!(path(" \n").bez_path().elements().is_empty());
}

#[test]
fn bounds_beyond_single_precision_are_no_bounds() {
    let wide = path("M-3e38 0H3e38V9z");
    assert_eq!(wide.tight_bounds(), None);
}

fn line() -> Path {
    path("M0 5H100")
}

fn lit(path: &Path, x: f32) -> bool {
    let stroke = Stroke {
        width: 2.,
        ..Stroke::default()
    };
    path.stroked(stroke)
        .contains(Offset::new(x, 5.), FillRule::NonZero)
}

#[test]
fn dashes_repeat_along_the_path() {
    let dashed = line().dashed(&[10., 5.], 0.);
    let seen = [5., 12., 20., 27.].map(|x| lit(&dashed, x));
    assert_eq!(seen, [true, false, true, false]);
    // A phase starts inside the pattern, and an odd count repeats.
    let seen = [2., 7., 12.].map(|x| lit(&line().dashed(&[10., 5.], 10.), x));
    assert_eq!(seen, [false, true, true]);
    let seen = [5., 15., 25.].map(|x| lit(&line().dashed(&[10.], 0.), x));
    assert_eq!(seen, [true, false, true]);
}

#[test]
fn large_curves_are_dashed_and_outlined_in_reasonable_time() {
    let started = std::time::Instant::now();
    let large = path("M0 0c1e11 1e11 1e11-1e11 0 0 1 1e9 1e9-1e9 0 1");
    let dashed = large.dashed(&[1e9, 1e9], 0.);
    assert!(dashed.bez_path().elements().len() > 50);
    let hairline = path(&"M0 0c1e6 1e6 1e6-1e6 0 0".repeat(100));
    let outline = hairline.stroked(Stroke {
        width: 1e-3,
        ..Stroke::default()
    });
    assert!(outline.bez_path().elements().len() < 20_000);
    assert!(started.elapsed().as_secs() < 10);
}

#[test]
fn a_pattern_that_makes_no_sense_leaves_the_line_whole() {
    let whole = line();
    for pattern in [&[][..], &[0., 0.], &[-1., 2.], &[f32::NAN], &[1e-9, 1e-9]] {
        assert_eq!(whole.dashed(pattern, 0.), whole, "{pattern:?}");
    }
    assert_eq!(whole.dashed(&[1.], f32::INFINITY), whole);
}

#[test]
fn an_outline_of_a_stroke_has_its_caps() {
    let outline = |cap| {
        line().stroked(Stroke {
            width: 4.,
            cap,
            ..Stroke::default()
        })
    };
    let bounds = |x: f32, width: f32| {
        Some(Rect::from_origin_size(
            Offset::new(x, 3.),
            Size::new(width, 4.),
        ))
    };
    assert_eq!(outline(LineCap::Butt).tight_bounds(), bounds(0., 100.));
    assert_eq!(outline(LineCap::Square).tight_bounds(), bounds(-2., 104.));
    assert_bounds(&outline(LineCap::Round), [-2., 3., 102., 7.]);
    let nothing = line().stroked(Stroke {
        width: 0.,
        ..Stroke::default()
    });
    assert!(nothing.bez_path().elements().is_empty());
}
