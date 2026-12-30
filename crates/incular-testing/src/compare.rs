//! Whether two pictures look the same, and where they don't.

use incular_core::{Offset, Rect, Size};
use incular_runtime::Screenshot;

/// How much two pictures may differ and still match.
///
/// Renderers disagree by a shade on a blend and by a fraction of a pixel on
/// how much of an edge pixel a shape covers. Neither may hide a real change,
/// so the two have their own limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// How far a pixel's color may be off, from 0 to 1, where 1 is black
    /// against white. Differences count as much as people see them.
    pub color: f32,
    /// How far a pixel on an edge may be off besides, as a share of the
    /// contrast around it. Small text is all edge, so this is also how far it
    /// may change its color unnoticed. A few pixels where a faint shadow or
    /// blur turns a corner may be off by more.
    pub edge: f32,
    /// How many pixels may be off by more than that, as a share of the
    /// picture.
    pub pixels: f32,
}

impl Tolerance {
    /// Every pixel must be the same.
    pub const EXACT: Self = Self {
        color: 0.,
        edge: 0.,
        pixels: 0.,
    };
}

impl Default for Tolerance {
    /// Allows what the software renderers of Windows and Linux and Apple's
    /// GPUs differ by.
    fn default() -> Self {
        Self {
            color: 0.02,
            edge: 0.1,
            pixels: 0.,
        }
    }
}

/// What [`Tolerance::compare`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// Whether the pictures match within the tolerance.
    pub matches: bool,
    /// Pixels that are off by more than the tolerance allows.
    pub changed_pixels: usize,
    /// The largest difference of a pixel, from 0 to 1.
    pub largest_difference: f32,
    /// Where the pictures differ, in physical pixels, largest area first.
    pub areas: Vec<Rect>,
    /// One entry for each pixel of the actual picture.
    changed: Vec<bool>,
}

impl Tolerance {
    /// Compares two pictures. Pictures of different sizes never match.
    #[must_use]
    pub fn compare(&self, expected: &Screenshot, actual: &Screenshot) -> Comparison {
        let (width, height) = (actual.width() as usize, actual.height() as usize);
        let mut found = Comparison {
            matches: true,
            changed_pixels: 0,
            largest_difference: 0.,
            areas: Vec::new(),
            changed: vec![false; width * height],
        };
        if (expected.width(), expected.height()) != (actual.width(), actual.height()) {
            found.matches = false;
            return found;
        }
        if expected.pixels() == actual.pixels() {
            return found;
        }
        let columns = width.div_ceil(CELL);
        // Pixels in each cell that match only as part of a soft corner.
        let mut soft: Vec<Vec<usize>> = vec![Vec::new(); columns * height.div_ceil(CELL)];
        for y in 0..height {
            for x in 0..width {
                let off = difference(color(expected, x, y), color(actual, x, y));
                found.largest_difference = found.largest_difference.max(off);
                if off <= self.color {
                    continue;
                }
                let contrast = contrast(expected, x, y).max(contrast(actual, x, y));
                let edge = self.edge * contrast;
                if off <= self.color + edge {
                    continue;
                }
                let index = y * width + x;
                if contrast <= SOFT_CONTRAST && off <= self.color + edge * SOFT_CORNER {
                    soft[y / CELL * columns + x / CELL].push(index);
                } else {
                    found.changed[index] = true;
                }
            }
        }
        // More than a corner has is a line or text of another color.
        for index in soft
            .into_iter()
            .filter(|pixels| pixels.len() > SOFT_PIXELS)
            .flatten()
        {
            found.changed[index] = true;
        }
        found.changed_pixels = found.changed.iter().filter(|changed| **changed).count();
        found.matches =
            found.changed_pixels as f64 <= f64::from(self.pixels) * (width * height) as f64;
        if !found.matches {
            found.areas = areas(&found.changed, width, height);
        }
        found
    }
}

/// Changes are looked at in squares of this many pixels.
const CELL: usize = 8;
/// Where a blurred corner turns, Windows' renderer differs from Mesa's by up to
/// 30% of the contrast, in six pixels of a cell. The contrast there is 0.17.
const SOFT_CORNER: f32 = 3.5;
const SOFT_CONTRAST: f32 = 0.2;
const SOFT_PIXELS: usize = 6;

/// Red, green and blue times alpha, then alpha, from 0 to 1.
type Pixel = [f32; 4];

fn color(picture: &Screenshot, x: usize, y: usize) -> Pixel {
    let at = (y * picture.width() as usize + x) * 4;
    let [red, green, blue, alpha] =
        std::array::from_fn(|channel| f32::from(picture.pixels()[at + channel]) / 255.);
    [red * alpha, green * alpha, blue * alpha, alpha]
}

/// How different two colors look, from 0 to 1: their distance in the YIQ
/// color space with its axes weighted by how well people tell them apart
/// (Kotsarenko and Ramos, 2010).
fn difference(left: Pixel, right: Pixel) -> f32 {
    let [red, green, blue, alpha] = std::array::from_fn(|channel| left[channel] - right[channel]);
    let luma = 0.298_895_3 * red + 0.586_622_5 * green + 0.114_482_2 * blue;
    let in_phase = 0.595_977_9 * red - 0.274_176_1 * green - 0.321_801_9 * blue;
    let quadrature = 0.211_470_2 * red - 0.522_617_1 * green + 0.311_146_9 * blue;
    let squared =
        0.5053 * luma * luma + 0.299 * in_phase * in_phase + 0.1957 * quadrature * quadrature;
    // Black against white is 1; a saturated pair reaches a little further.
    (squared / 0.5053).sqrt().max(alpha.abs()).min(1.)
}

/// The largest difference between a pixel and one that touches it.
fn contrast(picture: &Screenshot, x: usize, y: usize) -> f32 {
    let center = color(picture, x, y);
    let rows = y.saturating_sub(1)..(y + 2).min(picture.height() as usize);
    let columns = x.saturating_sub(1)..(x + 2).min(picture.width() as usize);
    rows.flat_map(|y| columns.clone().map(move |x| (x, y)))
        .map(|(x, y)| difference(center, color(picture, x, y)))
        .fold(0., f32::max)
}

/// Boxes around the changed pixels. Changes less than a few pixels apart,
/// such as the letters of a word, share one.
fn areas(changed: &[bool], width: usize, height: usize) -> Vec<Rect> {
    let (columns, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
    // Left, top, right and bottom of the changed pixels in each cell.
    let mut cells: Vec<Option<[usize; 4]>> = vec![None; columns * rows];
    let grow = |area: &mut Option<[usize; 4]>, [left, top, right, bottom]: [usize; 4]| {
        let area = area.get_or_insert([left, top, right, bottom]);
        *area = [
            area[0].min(left),
            area[1].min(top),
            area[2].max(right),
            area[3].max(bottom),
        ];
    };
    for (index, _) in changed.iter().enumerate().filter(|(_, changed)| **changed) {
        let (x, y) = (index % width, index / width);
        grow(
            &mut cells[y / CELL * columns + x / CELL],
            [x, y, x + 1, y + 1],
        );
    }
    let mut areas = Vec::new();
    for start in 0..cells.len() {
        let mut area = None;
        let mut reached = vec![start];
        while let Some(cell) = reached.pop() {
            let Some(bounds) = cells[cell].take() else {
                continue;
            };
            grow(&mut area, bounds);
            let (column, row) = (cell % columns, cell / columns);
            for row in row.saturating_sub(1)..(row + 2).min(rows) {
                for column in column.saturating_sub(1)..(column + 2).min(columns) {
                    reached.push(row * columns + column);
                }
            }
        }
        if let Some([left, top, right, bottom]) = area {
            areas.push(Rect::from_origin_size(
                Offset::new(left as f32, top as f32),
                Size::new((right - left) as f32, (bottom - top) as f32),
            ));
        }
    }
    let size = |area: &Rect| area.size.width * area.size.height;
    areas.sort_by(|left, right| size(right).total_cmp(&size(left)));
    areas
}

/// Shows the expected picture, the actual one, and the actual one faded with
/// every changed pixel in red, side by side.
pub(crate) fn side_by_side(
    expected: &Screenshot,
    actual: &Screenshot,
    found: &Comparison,
) -> Screenshot {
    const GAP: usize = 8;
    const BACKGROUND: [u8; 4] = [128, 128, 128, 255];
    let changes = faded(actual, found);
    let panels = [expected, actual, &changes];
    let width = panels
        .iter()
        .map(|panel| panel.width() as usize)
        .sum::<usize>()
        + GAP * (panels.len() - 1);
    let height = panels
        .iter()
        .map(|panel| panel.height() as usize)
        .max()
        .unwrap_or(0);
    let mut pixels = BACKGROUND.repeat(width * height);
    let mut left = 0;
    for panel in panels {
        let row_bytes = panel.width() as usize * 4;
        for (y, row) in panel.pixels().chunks_exact(row_bytes).enumerate() {
            let at = (y * width + left) * 4;
            pixels[at..at + row_bytes].copy_from_slice(row);
        }
        left += panel.width() as usize + GAP;
    }
    Screenshot::from_rgba8(width as u32, height as u32, pixels).expect("the panels fill the sheet")
}

fn faded(actual: &Screenshot, found: &Comparison) -> Screenshot {
    let pixels = actual
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(&found.changed)
        .flat_map(|(pixel, changed)| {
            if *changed {
                return [230, 0, 40, 255];
            }
            let alpha = f32::from(pixel[3]) / 255.;
            let gray = (0.299 * f32::from(pixel[0])
                + 0.587 * f32::from(pixel[1])
                + 0.114 * f32::from(pixel[2]))
                * alpha
                + 255. * (1. - alpha);
            let gray = (255. - (255. - gray) * 0.2) as u8;
            [gray, gray, gray, 255]
        })
        .collect();
    Screenshot::from_rgba8(actual.width(), actual.height(), pixels)
        .expect("the picture keeps its size")
}
