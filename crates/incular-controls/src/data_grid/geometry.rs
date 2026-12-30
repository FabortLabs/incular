use super::controller::CellIndex;
use incular_core::{Offset, Rect, Size};
use incular_widgets::RawScrollbarStyle;
use std::rc::Rc;

/// The least width beside the frozen columns.
const LEAST_ROOM: f32 = 96.0;

/// What a point of the grid lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Header { column: usize },
    Cell { row: usize, column: usize },
}

/// Where the rows and columns lie at the last layout. Rows all have one
/// height, so finding one takes no search however many there are.
#[derive(Clone, Debug)]
pub(super) struct Geometry {
    pub(super) viewport: Size,
    pub(super) widths: Rc<[f32]>,
    /// The leading edge of each column, and the total width last.
    edges: Rc<[f32]>,
    pub(super) header_height: f32,
    pub(super) row_height: f32,
    pub(super) rows: usize,
    pub(super) frozen: usize,
    pub(super) rtl: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        Self::new(Size::ZERO, Rc::from([]), [0.0, 1.0], 0, 0, false)
    }
}

impl Geometry {
    pub(super) fn new(
        viewport: Size,
        widths: Rc<[f32]>,
        [header_height, row_height]: [f32; 2],
        rows: usize,
        frozen: usize,
        rtl: bool,
    ) -> Self {
        let mut edge = 0.0;
        let edges = std::iter::once(0.0)
            .chain(widths.iter().map(|width| {
                edge += width;
                edge
            }))
            .collect::<Rc<[f32]>>();
        // Frozen columns never scroll, so they must leave room for the others.
        let frozen = (0..=frozen.min(widths.len()))
            .rev()
            .find(|count| {
                let room = viewport.width - edges[*count];
                room >= LEAST_ROOM || *count == widths.len() && room >= 0.0
            })
            .unwrap_or(0);
        Self {
            viewport,
            frozen,
            widths,
            edges,
            header_height,
            row_height,
            rows,
            rtl,
        }
    }

    pub(super) fn frozen_width(&self) -> f32 {
        self.edges[self.frozen]
    }

    /// The column at `x`, or the nearest one when the point is beside them.
    fn column_at(&self, x: f32, scroll: f32) -> Option<(usize, bool)> {
        let last = self.widths.len().checked_sub(1)?;
        let x = if self.rtl { self.viewport.width - x } else { x };
        let content = if x < self.frozen_width() {
            x
        } else {
            x + scroll
        };
        let index = self.edges.partition_point(|edge| *edge <= content);
        let column = index.saturating_sub(1).min(last);
        Some((column, content >= 0.0 && index <= last + 1 && index > 0))
    }

    /// What `point` lies on, or `None` beside the cells.
    pub(super) fn hit(&self, point: Offset, scroll: Offset) -> Option<Hit> {
        let (column, inside) = self.column_at(point.x, scroll.x)?;
        if !inside {
            return None;
        }
        if point.y < self.header_height {
            return Some(Hit::Header { column });
        }
        let row = self.row_at(point.y, scroll.y);
        (row < self.rows).then_some(Hit::Cell { row, column })
    }

    /// Whether a scrollbar lies at `point`, given how far each axis can
    /// scroll. Presses there reach the cells below as well.
    pub(super) fn on_scrollbar(&self, point: Offset, reach: Offset) -> bool {
        let thickness = RawScrollbarStyle::default().thickness;
        let from_end = if self.rtl {
            point.x
        } else {
            self.viewport.width - point.x
        };
        (reach.y > 0.0 && from_end <= thickness)
            || (reach.x > 0.0 && self.viewport.height - point.y <= thickness)
    }

    /// The cell nearest to `point`, for a drag that has left the cells.
    pub(super) fn nearest_cell(&self, point: Offset, scroll: Offset) -> Option<(usize, usize)> {
        let (column, _) = self.column_at(point.x, scroll.x)?;
        let last = self.rows.checked_sub(1)?;
        Some((self.row_at(point.y, scroll.y).min(last), column))
    }

    fn row_at(&self, y: f32, scroll: f32) -> usize {
        // Millions of rows reach past the exact range of `f32`. The cast
        // saturates, so a point above the first row gives the first row.
        ((f64::from(y) - f64::from(self.header_height) + f64::from(scroll))
            / f64::from(self.row_height)) as usize
    }

    /// Whole rows that fit below the header, at least one.
    pub(super) fn page(&self) -> usize {
        (((self.viewport.height - self.header_height) / self.row_height) as usize).max(1)
    }

    /// The part of the view that a cell of this column scrolls in: below the
    /// header, and beside the frozen columns unless it is in one of them.
    pub(super) fn room(&self, column: usize) -> Rect {
        let frozen = self.frozen_width();
        let (left, width) = match (column < self.frozen, self.rtl) {
            (true, false) => (0.0, frozen),
            (true, true) => (self.viewport.width - frozen, frozen),
            (false, false) => (frozen, self.viewport.width - frozen),
            (false, true) => (0.0, self.viewport.width - frozen),
        };
        Rect::from_origin_size(
            Offset::new(left, self.header_height),
            Size::new(
                width.max(0.0),
                (self.viewport.height - self.header_height).max(0.0),
            ),
        )
    }

    /// Where a cell is in the view, which may be outside of its room.
    pub(super) fn cell(&self, cell: CellIndex, scroll: Offset) -> Rect {
        let row = cell.row as f64 * f64::from(self.row_height) - f64::from(scroll.y);
        let width = self.widths.get(cell.column).copied().unwrap_or(0.0);
        let edge = self.edges.get(cell.column).copied().unwrap_or(0.0);
        let start = if cell.column < self.frozen {
            edge
        } else {
            edge - scroll.x
        };
        let left = if self.rtl {
            self.viewport.width - start - width
        } else {
            start
        };
        Rect::from_origin_size(
            Offset::new(left, self.header_height + row as f32),
            Size::new(width, self.row_height),
        )
    }

    pub(super) fn is_in_view(&self, cell: CellIndex, scroll: Offset) -> bool {
        let (cell, room) = (self.cell(cell, scroll), self.room(cell.column));
        cell.origin.y + cell.size.height > room.origin.y
            && cell.origin.y < room.origin.y + room.size.height
            && cell.origin.x + cell.size.width > room.origin.x
            && cell.origin.x < room.origin.x + room.size.width
    }

    /// The offsets that bring a cell into the room beside the header and the
    /// frozen columns, moving as little as possible.
    pub(super) fn reveal(&self, row: Option<usize>, column: usize, scroll: Offset) -> Offset {
        let nearest = |current: f64, start: f64, extent: f64, room: f64| {
            // A cell with more than the room is in place while it fills it.
            let end = start + extent - room;
            current.clamp(start.min(end), start.max(end))
        };
        let y = row.map_or(scroll.y, |row| {
            let height = f64::from(self.row_height);
            nearest(
                f64::from(scroll.y),
                row as f64 * height,
                height,
                f64::from(self.viewport.height - self.header_height),
            ) as f32
        });
        let x = match self.edges.get(column..column + 2) {
            Some(&[start, end]) if column >= self.frozen => {
                let frozen = self.frozen_width();
                nearest(
                    f64::from(scroll.x),
                    f64::from(start - frozen),
                    f64::from(end - start),
                    f64::from(self.viewport.width - frozen),
                ) as f32
            }
            _ => scroll.x,
        };
        Offset::new(x, y)
    }
}
