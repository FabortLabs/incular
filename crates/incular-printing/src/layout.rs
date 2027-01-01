//! Where a page goes on the paper, for the one system whose print window
//! leaves that to the app: Windows.

// Built on every system for the tests.
#![allow(dead_code)]

/// Width and height, both in the same unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Size {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Size {
    const fn turned(self) -> Self {
        Self {
            width: self.height,
            height: self.width,
        }
    }
}

/// The page in the middle of the paper, turned if that is how it lies, and
/// made smaller if it is too large. It is never made larger, so that a label
/// or a ruler keeps its size.
///
/// The result is the matrix `[m11, m12, m21, m22, dx, dy]` of Direct2D, for
/// points written as rows.
pub(crate) fn place(page: Size, paper: Size) -> [f32; 6] {
    let is_turned = (page.width > page.height && paper.width < paper.height)
        || (page.width < page.height && paper.width > paper.height);
    let shape = if is_turned { page.turned() } else { page };
    let scale = (paper.width / shape.width)
        .min(paper.height / shape.height)
        .min(1.0);
    let left = (paper.width - shape.width * scale) / 2.0;
    let top = (paper.height - shape.height * scale) / 2.0;
    if is_turned {
        // Clockwise by a quarter: the page's left edge becomes the top.
        [0.0, scale, -scale, 0.0, left + shape.width * scale, top]
    } else {
        [scale, 0.0, 0.0, scale, left, top]
    }
}

/// The pages to print, from 0, in the order the user wrote the `ranges`, whose
/// first and last pages count from 1. No range means all pages.
pub(crate) fn chosen_pages(ranges: &[(u32, u32)], count: u32) -> Vec<u32> {
    if ranges.is_empty() {
        return (0..count).collect();
    }
    ranges
        .iter()
        .flat_map(|&(first, last)| first.max(1)..=last.min(count))
        .map(|page| page - 1)
        .collect()
}
