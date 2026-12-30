use incular_core::{Offset, Rect, Size};
use incular_runtime::Screenshot;
use incular_testing::Tolerance;

const WIDTH: u32 = 60;
const HEIGHT: u32 = 40;

fn paint(color: impl Fn(u32, u32) -> [u8; 3]) -> Screenshot {
    let pixels = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let [red, green, blue] = color(x, y);
            [red, green, blue, 255]
        })
        .collect();
    Screenshot::from_rgba8(WIDTH, HEIGHT, pixels).unwrap()
}

/// A dark box on white whose left edge covers `coverage` of column `left`.
fn boxed(left: u32, coverage: f32) -> Screenshot {
    paint(|x, y| {
        let covered = if !(10..30).contains(&y) || !(left..50).contains(&x) {
            0.
        } else if x == left {
            coverage
        } else {
            1.
        };
        [(255. - 225. * covered) as u8; 3]
    })
}

#[test]
fn a_blend_that_rounds_the_other_way_matches() {
    let near = paint(|_, _| [120, 80, 201]);
    let off_by_two = paint(|x, _| [120 + (x % 3) as u8, 80, 199 + (x % 3) as u8]);
    let found = Tolerance::default().compare(&near, &off_by_two);
    assert!(found.matches);
    assert!(found.largest_difference > 0.);
    assert!(!Tolerance::EXACT.compare(&near, &off_by_two).matches);
    assert!(Tolerance::EXACT.compare(&near, &near).matches);
}

#[test]
fn a_shade_people_can_see_does_not_match() {
    let gray = paint(|_, _| [200, 200, 200]);
    let darker = paint(|_, _| [188, 188, 188]);
    assert!(!Tolerance::default().compare(&gray, &darker).matches);
}

#[test]
fn an_edge_may_cover_a_little_more_of_its_pixels_but_not_move() {
    let tolerance = Tolerance::default();
    assert!(tolerance.compare(&boxed(20, 0.5), &boxed(20, 0.57)).matches);
    let moved = tolerance.compare(&boxed(20, 1.), &boxed(21, 1.));
    assert_eq!(moved.changed_pixels, 20);
    assert_eq!(
        moved.areas,
        [Rect::from_origin_size(
            Offset::new(20., 10.),
            Size::new(1., 20.)
        )]
    );
}

/// What the corner of a blurred panel differs by between WARP and lavapipe.
#[test]
fn a_soft_corner_may_differ_by_a_little_more_than_a_shade() {
    let panel = |corner: u8| {
        paint(move |x, y| match (x, y) {
            (30, 20) => [corner; 3],
            (30.., 20..) => [215; 3],
            _ => [255; 3],
        })
    };
    let tolerance = Tolerance::default();
    assert!(tolerance.compare(&panel(215), &panel(232)).matches);
    assert!(!tolerance.compare(&panel(215), &panel(255)).matches);
}

#[test]
fn a_thin_line_that_vanished_does_not_match() {
    let line = paint(|_, y| if y == 20 { [160; 3] } else { [255; 3] });
    let blank = paint(|_, _| [255; 3]);
    assert!(!Tolerance::default().compare(&line, &blank).matches);
}

#[test]
fn a_thin_line_of_another_color_does_not_match() {
    let border = |color: [u8; 3]| paint(move |_, y| if y == 20 { color } else { [255; 3] });
    let tolerance = Tolerance::default();
    for (before, after) in [
        ([24, 26, 31], [90, 90, 90]),
        ([43, 98, 227], [110, 60, 200]),
        // Neighbors: gray and lighter gray, gray and a pale blue, blue and
        // indigo, green and teal.
        ([212, 212, 212], [229, 229, 229]),
        ([209, 213, 219], [191, 219, 254]),
        ([37, 99, 235], [79, 70, 229]),
        ([22, 163, 74], [13, 148, 136]),
    ] {
        assert!(!tolerance.compare(&border(before), &border(after)).matches);
    }
}

#[test]
fn separate_changes_are_separate_areas_and_the_largest_comes_first() {
    let blank = paint(|_, _| [255; 3]);
    let dots = paint(|x, y| match (x, y) {
        (2..4, 2..4) | (40..50, 25..30) | (52..54, 25..30) => [0; 3],
        _ => [255; 3],
    });
    let found = Tolerance::default().compare(&blank, &dots);
    assert_eq!(
        found.areas,
        [
            Rect::from_origin_size(Offset::new(40., 25.), Size::new(14., 5.)),
            Rect::from_origin_size(Offset::new(2., 2.), Size::new(2., 2.)),
        ]
    );
}

#[test]
fn pictures_of_different_sizes_do_not_match() {
    let small = Screenshot::from_rgba8(1, 1, vec![255; 4]).unwrap();
    let wide = Screenshot::from_rgba8(2, 1, vec![255; 8]).unwrap();
    assert!(!Tolerance::default().compare(&small, &wide).matches);
}
