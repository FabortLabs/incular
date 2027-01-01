//! The picture that shows a number over a taskbar button.

use incular_windows::badge_picture::{SIZE, badge_picture};

const WHITE: [u8; 3] = [0xFF; 3];

/// The rows that the characters are in, `#` for white.
fn drawn(number: u32) -> Vec<String> {
    let pixels = badge_picture(number);
    assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
    let (pixels, _) = pixels.as_chunks::<4>();
    let rows = pixels.chunks(SIZE as usize).map(|row| {
        let row = row.iter();
        row.map(|pixel| if pixel[..3] == WHITE { '#' } else { ' ' })
            .collect::<String>()
    });
    rows.map(|row| row.trim_end().to_owned())
        .filter(|row| !row.is_empty())
        .collect()
}

#[test]
fn one_digit_fills_the_circle() {
    let rows = drawn(1);
    assert_eq!(rows.len(), 5 * 4);
    assert_eq!(rows[0].trim_start(), "####", "the tip of the 1");
    assert_eq!(rows[19].trim_start(), "############", "its foot");
}

#[test]
fn more_than_nine_are_nine_and_a_plus() {
    assert_eq!(drawn(10), drawn(u32::MAX));
    assert_ne!(drawn(9), drawn(10));
    let rows = drawn(10);
    assert_eq!(rows.len(), 5 * 3);
    // The crossbars of both, with a gap between them.
    assert_eq!(rows[7].trim_start(), "#########   #########");
}

#[test]
fn the_corners_are_clear_and_the_middle_is_not() {
    let pixels = badge_picture(8);
    let alpha = |x: u32, y: u32| pixels[((y * SIZE + x) * 4 + 3) as usize];
    for (x, y) in [(0, 0), (SIZE - 1, 0), (0, SIZE - 1), (SIZE - 1, SIZE - 1)] {
        assert_eq!(alpha(x, y), 0);
    }
    assert_eq!(alpha(SIZE / 2, SIZE / 2), 0xFF);
}
