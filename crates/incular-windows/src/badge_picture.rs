//! Draws the badge that Windows lays over a taskbar button. It has room for one
//! or two characters, and no font to rely on at this size.

/// The width and height of the picture. Windows scales it to what it needs.
pub const SIZE: u32 = 32;

const RED: [u8; 3] = [0xC4, 0x2B, 0x1C];

/// The digits and a plus sign, each row of 3 pixels in 3 bits.
const GLYPHS: [[u8; 5]; 11] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
    [0b000, 0b010, 0b111, 0b010, 0b000],
];
const PLUS: usize = 10;

/// A red circle with `number` in white, or `9+` above 9, as RGBA pixels.
#[must_use]
pub fn badge_picture(number: u32) -> Vec<u8> {
    let digit = usize::try_from(number.min(9)).unwrap_or(9);
    // Alone, a digit can be larger.
    let (glyphs, scale): (&[usize], u32) = if number > 9 {
        (&[digit, PLUS], 3)
    } else {
        (&[digit], 4)
    };
    // One empty column between two glyphs.
    let columns = glyphs.len() as u32 * 4 - 1;
    let (left, top) = ((SIZE - columns * scale) / 2, (SIZE - 5 * scale) / 2);
    let is_white = |x: u32, y: u32| {
        let (Some(x), Some(y)) = (x.checked_sub(left), y.checked_sub(top)) else {
            return false;
        };
        let (column, row) = (x / scale, y / scale);
        let glyph = glyphs.get((column / 4) as usize);
        glyph.is_some_and(|glyph| {
            let row = GLYPHS[*glyph].get(row as usize).copied().unwrap_or(0);
            column % 4 < 3 && row >> (2 - column % 4) & 1 == 1
        })
    };
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let radius = SIZE as f32 / 2.0;
            let from_center = |at: u32| at as f32 + 0.5 - radius;
            let distance = from_center(x).hypot(from_center(y));
            // Half a pixel inside and outside the edge, for a smooth one.
            let coverage = (radius - distance).clamp(0.0, 1.0);
            pixels.extend(if is_white(x, y) { [0xFF; 3] } else { RED });
            pixels.push((coverage * 255.0) as u8);
        }
    }
    pixels
}
