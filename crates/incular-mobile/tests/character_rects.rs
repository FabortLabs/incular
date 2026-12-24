//! Where iOS finds text, as Flutter's `FlutterTextInputPluginTest` expects it.

use incular_core::{Offset, Rect, Size, TextDirection};
use incular_mobile::character_rects::CharacterRects;
use incular_platform::FlutterSelectionRect;

/// Characters of ten by twenty, `(position, column, line)`.
fn text(direction: TextDirection, places: &[(usize, u8, u8)]) -> CharacterRects {
    let characters: Vec<_> = places
        .iter()
        .map(|&(position, column, line)| FlutterSelectionRect {
            position,
            bounds: cell(column, line),
            direction,
        })
        .collect();
    let mut rects = CharacterRects::default();
    rects.set(&characters);
    rects
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn cell(column: u8, line: u8) -> Rect {
    rect(f32::from(column) * 10., f32::from(line) * 20., 10., 20.)
}

/// "abc" and, on the next line, "de".
fn two_lines() -> CharacterRects {
    text(
        TextDirection::Ltr,
        &[(0, 0, 0), (1, 1, 0), (2, 2, 0), (3, 0, 1), (4, 1, 1)],
    )
}

#[test]
fn the_caret_stands_between_two_characters() {
    let ltr = two_lines();
    let x = |rect: Option<Rect>| rect.map(|rect| (rect.origin.x, rect.origin.y, rect.size.width));
    assert_eq!(x(ltr.caret(None, Some(0), false)), Some((0., 0., 0.)));
    assert_eq!(x(ltr.caret(Some(0), Some(1), false)), Some((10., 0., 0.)));
    // Where a line wraps, the position belongs to both lines.
    assert_eq!(x(ltr.caret(Some(2), Some(3), true)), Some((30., 0., 0.)));
    assert_eq!(x(ltr.caret(Some(2), Some(3), false)), Some((0., 20., 0.)));
    assert_eq!(x(ltr.caret(Some(4), None, false)), Some((20., 20., 0.)));
    assert_eq!(x(CharacterRects::default().caret(None, None, false)), None);

    let rtl = text(TextDirection::Rtl, &[(0, 1, 0), (1, 0, 0)]);
    assert_eq!(x(rtl.caret(None, Some(0), false)), Some((20., 0., 0.)));
    assert_eq!(x(rtl.caret(Some(1), None, false)), Some((0., 0., 0.)));
}

#[test]
fn a_point_finds_the_closest_side_of_a_character() {
    let ltr = two_lines();
    let closest = |x, y| ltr.closest(Offset::new(x, y), 0..5, 1.).unwrap();
    assert_eq!(closest(2., 10.), (0, false));
    assert_eq!(closest(7., 10.), (1, true));
    assert_eq!(closest(12., 10.), (1, false));
    assert_eq!(closest(80., 10.), (3, true), "the end of the first line");
    assert_eq!(closest(80., 30.), (5, true), "the end of the text");
    assert_eq!(closest(1., 90.), (5, true), "below the text");
    assert_eq!(
        ltr.closest(Offset::new(80., 30.), 1..2, 1.),
        Some((2, false)),
        "never outside of the range"
    );

    let rtl = text(TextDirection::Rtl, &[(0, 1, 0), (1, 0, 0)]);
    let closest = |x| rtl.closest(Offset::new(x, 10.), 0..2, 1.).unwrap();
    assert_eq!(closest(19.), (0, false));
    assert_eq!(closest(1.), (2, true));
    assert_eq!(
        CharacterRects::default().closest(Offset::ZERO, 0..0, 1.),
        None
    );
}

#[test]
fn a_range_is_measured_on_its_first_line() {
    let rects = two_lines();
    assert_eq!(
        rects.first_line(1..3, 5, true),
        Some(rect(10., 0., 20., 20.))
    );
    assert_eq!(
        rects.first_line(1..5, 5, true),
        Some(rect(10., 0., 20., 20.))
    );
    assert_eq!(rects.first_line(1..5, 5, false), Some(cell(1, 0)));
    assert_eq!(rects.first_line(4..5, 5, true), Some(cell(1, 1)));
    assert_eq!(rects.first_line(5..5, 5, true), None, "after the text");

    assert_eq!(
        rects.in_range(1..3).collect::<Vec<_>>(),
        [cell(1, 0), cell(2, 0)]
    );
    let empty: Vec<_> = rects.in_range(3..3).collect();
    assert_eq!(empty, [rect(0., 20., 0., 20.)]);
}

#[test]
fn inserted_text_waits_where_the_next_character_was() {
    let mut rects = text(TextDirection::Ltr, &[(0, 0, 0), (1, 1, 0), (2, 2, 0)]);
    rects.insert(1, 2);
    let at = |position| rects.in_range(position..position + 1).next().unwrap();
    assert_eq!([at(0), at(4)], [cell(0, 0), cell(2, 0)]);
    assert_eq!([at(1), at(2), at(3)], [cell(1, 0); 3]);
}
