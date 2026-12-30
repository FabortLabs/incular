//! Row-major table layout descriptor.

use incular_core::compact_sort::CompactSort as _;
use smart_default::SmartDefault;
use typed_builder::TypedBuilder;

pub use incular_layout::{TableCellVerticalAlignment, TableColumnWidth};

use std::{fmt, ops::Range, rc::Rc};

use incular_core::{KeyHandle, LocalKey};

use crate::{TableBorder, TextDirection, Widget, WidgetKind, macros::widget_from_kind};

/// Explicit cell grouping for a rectangular [Table].
///
/// With [Table::from_rows], every row must contain the same number of
/// cells, and each explicit row must contain at least one cell. The flat
/// [Table::new] constructor also supports a ragged tail.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
pub struct TableRow {
    #[builder(default, setter(strip_option, into))]
    key: Option<KeyHandle>,
    #[builder(default, setter(strip_option))]
    decoration: Option<crate::BoxDecoration>,
    #[builder(default, setter(into))]
    children: Vec<Widget>,
}

impl TableRow {
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            key: None,
            decoration: None,
            children: crate::util::widgets(children),
        }
    }

    /// Gives this row an identity local to its table. Cells of a moved row
    /// retain their own state even if they have no keys of their own.
    #[must_use]
    pub fn with_key(mut self, key: impl LocalKey) -> Self {
        self.key = Some(KeyHandle::new(key));
        self
    }

    /// Paints a box decoration beneath all cells of this row.
    #[must_use]
    pub fn decoration(mut self, decoration: crate::BoxDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }

    #[must_use]
    pub fn children(&self) -> &[Widget] {
        &self.children
    }
}

/// An explicitly rectangular table contained irregular or empty rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRowLengthError {
    /// Zero-based index of the first irregular row, or zero for all-empty rows.
    pub row: usize,
    /// Number of cells in the first row, or the minimum of one for all-empty rows.
    pub expected: usize,
    /// Number of cells supplied in this row.
    pub actual: usize,
}

impl std::fmt::Display for TableRowLengthError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.row == 0 && self.expected == 1 && self.actual == 0 {
            return out.write_str(concat!(
                "One or more TableRow have no children.\n",
                "Every TableRow in a Table must have at least one child, so there is no empty row.",
            ));
        }
        write!(
            out,
            "Table contains irregular row lengths. Row {} has {} cells; expected {}.",
            self.row, self.actual, self.expected,
        )
    }
}

impl std::error::Error for TableRowLengthError {}

/// An invalid dimension or cell coordinate passed to [Table::sparse].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparseTableError {
    /// At least one column must be configured.
    NoColumns,
    /// The given zero-based cell coordinate is outside the grid.
    OutOfBounds { row: usize, column: usize },
    /// More than one cell was supplied at the given zero-based coordinate.
    DuplicateCell { row: usize, column: usize },
}

impl fmt::Display for SparseTableError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoColumns => out.write_str("A sparse Table must have at least one column."),
            Self::OutOfBounds { row, column } => {
                write!(out, "Table cell ({row}, {column}) is outside the grid.")
            }
            Self::DuplicateCell { row, column } => {
                write!(
                    out,
                    "More than one Table cell was supplied at ({row}, {column})."
                )
            }
        }
    }
}

impl std::error::Error for SparseTableError {}

#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SparseTableGrid {
    rows: usize,
    slots: Vec<(usize, usize)>,
}

impl SparseTableGrid {
    pub(crate) fn coordinates(&self) -> &[(usize, usize)] {
        &self.slots
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TableSlots<'a> {
    columns: usize,
    child_count: usize,
    sparse: Option<&'a SparseTableGrid>,
}

impl<'a> TableSlots<'a> {
    pub(crate) fn new(
        columns: usize,
        child_count: usize,
        sparse: Option<&'a SparseTableGrid>,
    ) -> Self {
        debug_assert!(sparse.is_none_or(|grid| grid.slots.len() == child_count));
        Self {
            columns: columns.max(1),
            child_count,
            sparse,
        }
    }

    pub(crate) fn row_count(self) -> usize {
        self.sparse
            .map_or_else(|| self.child_count.div_ceil(self.columns), |grid| grid.rows)
    }

    pub(crate) fn column(self, child: usize) -> usize {
        self.sparse
            .map_or_else(|| child % self.columns, |grid| grid.slots[child].1)
    }

    /// Maps physical grid rows to compact ranges of mounted cells.
    pub(crate) fn rows(self) -> impl ExactSizeIterator<Item = Range<usize>> + 'a {
        let mut end = 0;
        (0..self.row_count()).map(move |row| {
            let start = end;
            if let Some(grid) = self.sparse {
                while grid
                    .slots
                    .get(end)
                    .is_some_and(|&(cell_row, _)| cell_row == row)
                {
                    end += 1;
                }
            } else {
                end = end.saturating_add(self.columns).min(self.child_count);
            }
            start..end
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SparseCellKey(usize, usize);

/// A row-major table with Flutter's column-width and cell-alignment rules.
///
/// Columns default to [`TableColumnWidth::Flex`] with factor 1.0, so a table
/// with a bounded width fills it, as Flutter's default `Table` does. Use
/// [`Table::column_width`] for per-column widths and
/// [`Table::default_column_width`] to change the default.
#[derive(Clone, Debug, PartialEq, TypedBuilder, SmartDefault)]
pub struct Table {
    #[default(1)]
    #[builder(default = 1, setter(transform = |columns: usize| columns.max(1)))]
    columns: usize,
    #[builder(default, setter(transform = |spacing: f32| spacing.max(0.0)))]
    column_spacing: f32,
    #[builder(default, setter(transform = |spacing: f32| spacing.max(0.0)))]
    row_spacing: f32,
    #[builder(default)]
    column_widths: Vec<(usize, TableColumnWidth)>,
    #[builder(default)]
    default_column_width: TableColumnWidth,
    #[builder(default)]
    default_vertical_alignment: TableCellVerticalAlignment,
    #[builder(default, setter(strip_option))]
    text_direction: Option<TextDirection>,
    #[builder(default, setter(strip_option))]
    text_baseline: Option<incular_text::TextBaseline>,
    #[builder(default, setter(transform = |border: TableBorder| Some(Rc::new(border))))]
    border: Option<Rc<TableBorder>>,
    #[builder(default, setter(skip))]
    explicit_row_keys: Option<Rc<Vec<Option<KeyHandle>>>>,
    #[builder(default, setter(skip))]
    row_decoration_slots: Option<Rc<Vec<usize>>>,
    #[builder(default, setter(skip))]
    sparse_grid: Option<Rc<SparseTableGrid>>,
    #[builder(default, setter(into))]
    children: Vec<Widget>,
}

impl Table {
    /// Creates a table with a fixed number of columns and children in row-major order.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(columns: usize, children: impl IntoIterator<Item = impl Into<Widget>>) -> Self {
        Self {
            columns: columns.max(1),
            children: crate::util::widgets(children),
            ..Self::default()
        }
    }

    /// Creates a fixed grid with only the supplied cells mounted.
    ///
    /// Each entry is `(row, column, child)` with zero-based coordinates.
    /// Unoccupied slots have no child, layout, or semantics of their own.
    /// Unkeyed children retain their state by coordinate; explicit keys
    /// continue to follow their children when they move.
    ///
    /// # Errors
    ///
    /// Returns [SparseTableError] for zero columns, an out-of-bounds cell,
    /// or duplicate coordinates.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn sparse(
        rows: usize,
        columns: usize,
        cells: impl IntoIterator<Item = (usize, usize, impl Into<Widget>)>,
    ) -> Result<Self, SparseTableError> {
        if columns == 0 {
            return Err(SparseTableError::NoColumns);
        }
        let mut cells = cells.into_iter().collect::<Vec<_>>();
        cells.compact_sort_by_key(|(row, column, _)| (*row, *column));
        let mut slots = Vec::with_capacity(cells.len());
        let mut children = Vec::with_capacity(cells.len());
        for (row, column, child) in cells {
            if row >= rows || column >= columns {
                return Err(SparseTableError::OutOfBounds { row, column });
            }
            if slots.last() == Some(&(row, column)) {
                return Err(SparseTableError::DuplicateCell { row, column });
            }
            let child = child.into();
            children.push(if child.key().is_none() {
                child.with_key(crate::ValueKey::new(SparseCellKey(row, column)))
            } else {
                child
            });
            slots.push((row, column));
        }
        Ok(Self {
            columns,
            sparse_grid: Some(Rc::new(SparseTableGrid { rows, slots })),
            children,
            ..Self::default()
        })
    }

    /// Selects the text baseline used by baseline-aligned cells.
    #[must_use]
    pub fn text_baseline(mut self, baseline: incular_text::TextBaseline) -> Self {
        self.text_baseline = Some(baseline);
        self
    }

    /// Creates a rectangular table from explicit rows.
    ///
    /// # Errors
    ///
    /// Returns [TableRowLengthError] for the first row that does not
    /// have the same number of cells as the first row, or if all explicit
    /// rows contain no cells. An empty list lays out as an empty table;
    /// do not supply an empty row to represent one.
    pub fn from_rows(
        rows: impl IntoIterator<Item = TableRow>,
    ) -> Result<Self, TableRowLengthError> {
        let mut rows = rows.into_iter();
        let Some(TableRow {
            key,
            decoration,
            mut children,
        }) = rows.next()
        else {
            return Ok(Self::default());
        };
        let columns = children.len();
        let mut row_keys = vec![key];
        let mut row_decorations = Vec::new();
        row_decorations.extend(decoration.map(|decoration| (0, decoration)));
        for (
            index,
            TableRow {
                key,
                decoration,
                children: row,
            },
        ) in rows.enumerate()
        {
            if row.len() != columns {
                return Err(TableRowLengthError {
                    row: index + 1,
                    expected: columns,
                    actual: row.len(),
                });
            }
            row_keys.push(key);
            row_decorations.extend(decoration.map(|decoration| (index + 1, decoration)));
            children.extend(row);
        }
        if columns == 0 {
            return Err(TableRowLengthError {
                row: 0,
                expected: 1,
                actual: 0,
            });
        }
        let row_decoration_slots = if row_decorations.is_empty() {
            None
        } else {
            // A visual-only sibling uses the existing retained box painter,
            // including image loading, shadows and directional decoration.
            // Layout positions it from measured rows; putting it first makes
            // all decorations paint behind the cells rather than interleaving.
            let mut slots = Vec::with_capacity(row_decorations.len());
            let mut painted = Vec::with_capacity(row_decorations.len() + children.len());
            for (row, decoration) in row_decorations {
                slots.push(row);
                let background =
                    crate::DecoratedBox::new(crate::SizedBox::shrink()).decoration(decoration);
                let visual = crate::ExcludeSemantics::new(crate::IgnorePointer::new(background));
                painted.push(
                    Widget::from(visual).with_key(crate::internal::Key::TableDecoration(row)),
                );
            }
            painted.append(&mut children);
            children = painted;
            Some(Rc::new(slots))
        };
        Ok(Self {
            columns,
            explicit_row_keys: Some(Rc::new(row_keys)),
            row_decoration_slots,
            children,
            ..Self::default()
        })
    }

    /// Sets the horizontal spacing between columns.
    #[must_use]
    pub fn column_spacing(mut self, spacing: f32) -> Self {
        self.column_spacing = spacing.max(0.0);
        self
    }

    /// Sets the vertical spacing between rows.
    #[must_use]
    pub fn row_spacing(mut self, spacing: f32) -> Self {
        self.row_spacing = spacing.max(0.0);
        self
    }

    /// Sets the width of one column. The last call for a column wins.
    #[must_use]
    pub fn column_width(mut self, column: usize, width: TableColumnWidth) -> Self {
        self.column_widths.push((column, width));
        self
    }

    /// Sets the width of every column without an explicit [`Self::column_width`].
    #[must_use]
    pub fn default_column_width(mut self, width: TableColumnWidth) -> Self {
        self.default_column_width = width;
        self
    }

    /// Overrides the nearest Directionality for column ordering.
    /// With no override or ambient direction, Incular uses left-to-right.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// Paints explicit grid strokes after the cells. The default is no border.
    #[must_use]
    pub fn border(mut self, border: TableBorder) -> Self {
        self.border = Some(Rc::new(border));
        self
    }

    /// Sets how cells are placed vertically within their row. Defaults to top.
    #[must_use]
    pub fn default_vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.default_vertical_alignment = alignment;
        self
    }
}

widget_from_kind!(Table => Table {
    columns,
    column_spacing,
    row_spacing,
    column_widths,
    default_column_width,
    default_vertical_alignment,
    text_direction,
    text_baseline,
    border,
    explicit_row_keys,
    row_decoration_slots,
    sparse_grid,
    children
});
