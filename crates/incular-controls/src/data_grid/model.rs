use super::{
    Callbacks, GridColumn, SelectionMode, SortDirection, SortKey,
    column::Sorting,
    controller::{CellIndex, CellRange, DataGridController, Grid},
};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// Where the rows come from.
pub(super) enum Rows<T> {
    Slice(Rc<[T]>),
    Lazy {
        count: usize,
        row: Rc<dyn Fn(usize) -> T>,
    },
}

impl<T> Clone for Rows<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Slice(rows) => Self::Slice(rows.clone()),
            Self::Lazy { count, row } => Self::Lazy {
                count: *count,
                row: row.clone(),
            },
        }
    }
}

impl<T> Rows<T> {
    fn len(&self) -> usize {
        match self {
            Self::Slice(rows) => rows.len(),
            Self::Lazy { count, .. } => *count,
        }
    }

    fn with<R>(&self, index: usize, read: impl FnOnce(&T) -> R) -> R {
        match self {
            Self::Slice(rows) => read(&rows[index]),
            Self::Lazy { row, .. } => read(&row(index)),
        }
    }
}

/// The rows in the order of a sort. Without one there is no list, so an
/// unsorted grid costs nothing per row.
#[derive(Clone, Default)]
struct Order {
    sort: Vec<SortKey>,
    rows: Option<Rc<[u32]>>,
}

/// One build's rows, columns and callbacks.
pub(super) struct Model<T: 'static> {
    pub(super) rows: Rows<T>,
    pub(super) columns: Rc<[GridColumn<T>]>,
    callbacks: Callbacks<T>,
    mode: SelectionMode,
    controller: DataGridController,
    order: RefCell<Order>,
}

impl<T: 'static> Model<T> {
    pub(super) fn new(
        rows: Rows<T>,
        columns: Rc<[GridColumn<T>]>,
        callbacks: Callbacks<T>,
        mode: SelectionMode,
        controller: DataGridController,
        previous: Option<&Self>,
    ) -> Self {
        // The same rows in the same columns are still in order.
        let order = previous
            .filter(|previous| {
                previous.columns.len() == columns.len()
                    && matches!((&previous.rows, &rows), (Rows::Slice(old), Rows::Slice(new))
                        if Rc::ptr_eq(old, new))
            })
            .map(|previous| previous.order.borrow().clone())
            .unwrap_or_default();
        Self {
            rows,
            columns,
            callbacks,
            mode,
            controller,
            order: RefCell::new(order),
        }
    }

    /// The shown order, brought up to date with the controller.
    fn order(&self) -> Option<Rc<[u32]>> {
        // Every cell asks, so an order that is up to date costs no allocation.
        if !self.controller.is_sorted_by(&self.order.borrow().sort) {
            let sort = self.controller.current_sort();
            let rows = self.sorted(&sort);
            self.order.replace(Order { sort, rows });
        }
        self.order.borrow().rows.clone()
    }

    fn sorted(&self, sort: &[SortKey]) -> Option<Rc<[u32]>> {
        let Rows::Slice(rows) = &self.rows else {
            return None;
        };
        let keys: Vec<_> = sort
            .iter()
            .filter_map(|key| match &self.columns.get(key.column)?.sorting {
                Sorting::Grid(compare) => Some((compare.clone(), key.direction)),
                Sorting::Off | Sorting::Source => None,
            })
            .collect();
        if keys.is_empty() {
            return None;
        }
        let count = u32::try_from(rows.len()).expect("rows in memory number fewer than 2^32");
        let mut order: Vec<u32> = (0..count).collect();
        order.sort_by(|left, right| {
            let (left, right) = (&rows[*left as usize], &rows[*right as usize]);
            keys.iter()
                .map(|(compare, direction)| match direction {
                    SortDirection::Ascending => compare(left, right),
                    SortDirection::Descending => compare(right, left),
                })
                .find(|ordering| ordering.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Some(order.into())
    }

    /// Reads a shown row. `None` once the row is gone.
    pub(super) fn with_row<R>(&self, row: usize, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.source_row(row)
            .map(|source| self.rows.with(source, read))
    }

    /// The columns' widths in a viewport: what the user chose, then what each
    /// column asks for, then shares of the room that is left.
    pub(super) fn widths(&self, viewport: f32, chosen: &BTreeMap<usize, f32>) -> Rc<[f32]> {
        let mut widths: Vec<f32> = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                column.clamp_width(chosen.get(&index).copied().unwrap_or(column.width))
            })
            .collect();
        let mut flexible: Vec<usize> = (0..widths.len())
            .filter(|index| self.columns[*index].flex > 0.0 && !chosen.contains_key(index))
            .collect();
        // A column that reaches its greatest width leaves the rest of its
        // share to the others.
        loop {
            let free = viewport - widths.iter().sum::<f32>();
            let shares: f32 = flexible.iter().map(|index| self.columns[*index].flex).sum();
            if free <= 0.5 || shares <= 0.0 || !shares.is_finite() {
                break;
            }
            let before = flexible.len();
            flexible.retain(|index| {
                let column = &self.columns[*index];
                let wanted = widths[*index] + free * column.flex / shares;
                widths[*index] = column.clamp_width(wanted);
                widths[*index] >= wanted
            });
            if flexible.len() == before {
                break;
            }
        }
        widths.into()
    }
}

impl<T: 'static> Grid for Model<T> {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn column_count(&self) -> usize {
        self.columns.len()
    }

    fn mode(&self) -> SelectionMode {
        self.mode
    }

    fn text(&self, cell: CellIndex) -> String {
        self.columns
            .get(cell.column)
            .and_then(|column| self.with_row(cell.row, |row| (column.text)(row)))
            .unwrap_or_default()
    }

    fn source_row(&self, row: usize) -> Option<usize> {
        match self.order() {
            Some(order) => order.get(row).map(|source| *source as usize),
            None => (row < self.rows.len()).then_some(row),
        }
    }

    fn shown_row(&self, source: usize) -> Option<usize> {
        match self.order() {
            Some(order) => order.iter().position(|row| *row as usize == source),
            None => (source < self.rows.len()).then_some(source),
        }
    }

    fn is_sortable(&self, column: usize) -> bool {
        self.columns
            .get(column)
            .is_some_and(GridColumn::is_sortable)
    }

    fn is_resizable(&self, column: usize) -> bool {
        self.columns
            .get(column)
            .is_some_and(|column| column.resizable)
    }

    fn is_editable(&self, column: usize) -> bool {
        self.columns
            .get(column)
            .is_some_and(|column| column.commit.is_some())
    }

    fn clamp_width(&self, column: usize, width: f32) -> f32 {
        self.columns
            .get(column)
            .map_or(width, |column| column.clamp_width(width))
    }

    fn commit(&self, cell: CellIndex, text: &str) -> Result<(), String> {
        let commit = self
            .columns
            .get(cell.column)
            .and_then(|column| column.commit.clone());
        match commit.zip(self.source_row(cell.row)) {
            Some((commit, source)) => commit(source, text),
            None => Ok(()),
        }
    }

    fn activate(&self, row: usize) -> bool {
        let Some(callback) = &self.callbacks.activate else {
            return false;
        };
        if let Some(source) = self.source_row(row) {
            self.rows.with(source, |row| callback(source, row));
        }
        true
    }

    fn selection_changed(&self, selection: Option<CellRange>) {
        if let Some(callback) = &self.callbacks.selection {
            callback(selection);
        }
    }

    fn sort_changed(&self, sort: &[SortKey]) {
        if let Some(callback) = &self.callbacks.sort {
            callback(sort);
        }
    }
}
