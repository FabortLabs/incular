use super::{
    Callbacks, GridColumn, SelectionMode, SortDirection, SortKey,
    column::Sorting,
    controller::{CellIndex, CellRange, ColumnId, DataGridController, Grid, Record},
};
use std::{
    any::Any,
    cell::RefCell,
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
    ops::Range,
    rc::Rc,
};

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
    /// Whether both are the same allocation.
    fn is_same(&self, other: &Self) -> bool {
        matches!((self, other), (Self::Slice(a), Self::Slice(b)) if Rc::ptr_eq(a, b))
    }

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

/// The rows and what the grid may do with them.
pub(super) struct Source<T> {
    pub(super) rows: Rows<T>,
    pub(super) key: Option<RowKey<T>>,
    pub(super) copy_limit: usize,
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
    key: Option<RowKey<T>>,
    copy_limit: usize,
}

type KeyOf<T> = Rc<dyn Fn(&T) -> Rc<dyn Any>>;
type HasKey<T> = Rc<dyn Fn(&T, &dyn Any) -> bool>;

/// How to tell rows apart, without the type of their key.
pub(super) struct RowKey<T> {
    of: KeyOf<T>,
    is: HasKey<T>,
}

impl<T> Clone for RowKey<T> {
    fn clone(&self) -> Self {
        Self {
            of: self.of.clone(),
            is: self.is.clone(),
        }
    }
}

impl<T: 'static> RowKey<T> {
    pub(super) fn new<K: PartialEq + 'static>(key: impl Fn(&T) -> K + 'static) -> Self {
        let key = Rc::new(key);
        let of = key.clone();
        Self {
            of: Rc::new(move |row| Rc::new(of(row))),
            is: Rc::new(move |row, other| {
                other
                    .downcast_ref::<K>()
                    .is_some_and(|other| key(row) == *other)
            }),
        }
    }
}

impl<T: 'static> Model<T> {
    pub(super) fn new(
        source: Source<T>,
        columns: Rc<[GridColumn<T>]>,
        callbacks: Callbacks<T>,
        mode: SelectionMode,
        controller: DataGridController,
        previous: Option<&Self>,
    ) -> Self {
        // The same rows in the same columns are still in order.
        let order = previous
            .filter(|previous| {
                previous.rows.is_same(&source.rows)
                    && column_ids(&previous.columns) == column_ids(&columns)
            })
            .map(|previous| previous.order.borrow().clone())
            .unwrap_or_default();
        Self {
            rows: source.rows,
            key: source.key,
            copy_limit: source.copy_limit,
            columns,
            callbacks,
            mode,
            controller,
            order: RefCell::new(order),
        }
    }

    /// Brings the order up to date while the controller's column numbers
    /// still stand for these columns.
    pub(super) fn settle(&self) {
        self.order();
    }

    pub(super) fn has_rows_of(&self, previous: &Self) -> bool {
        self.rows.is_same(&previous.rows)
    }

    /// Finds the rows of a selection made in `previous`. A selection whose
    /// rows are no longer next to each other shrinks to its active cell.
    pub(super) fn carry(&self, previous: &Self, range: CellRange) -> CellRange {
        // Rows that are computed cannot be searched, and without a key only
        // the number of rows can say whether they are still in place.
        let (Rows::Slice(old), Rows::Slice(new)) = (&previous.rows, &self.rows) else {
            return range;
        };
        if self.key.is_none() && old.len() != new.len() {
            return range;
        }
        let same = self.has_rows_of(previous);
        // The order in which the user saw the rows.
        let order = previous.order.borrow().rows.clone();
        let source = |row: usize| match &order {
            Some(order) => order.get(row).map(|source| *source as usize),
            None => (row < old.len()).then_some(row),
        };
        let key = self.key.as_ref().filter(|_| !same);
        let find = |row: usize| {
            let source = source(row)?;
            let found = match key {
                None => source,
                Some(key) => {
                    let wanted = (key.of)(&old[source]);
                    position(new, source, |row| (key.is)(row, &*wanted))?
                }
            };
            self.shown_row(found)
        };
        let Some(active) = find(range.active.row) else {
            // The row is gone. Its neighbor takes the place, alone.
            return CellRange::new(range.active, range.active);
        };
        let active = CellIndex::new(active, range.active.column);
        let rows = range.rows();
        let offset = range.active.row - rows.start;
        let whole = active.row.checked_sub(offset).is_some_and(|start| {
            rows.clone().enumerate().all(|(index, row)| {
                let (Some(was), Some(is)) = (source(row), self.source_row(start + index)) else {
                    return false;
                };
                match key {
                    None => was == is,
                    Some(key) => (key.is)(&new[is], &*(key.of)(&old[was])),
                }
            })
        });
        if whole {
            let anchor = active.row - offset + (range.anchor.row - rows.start);
            CellRange::new(CellIndex::new(anchor, range.anchor.column), active)
        } else {
            CellRange::new(active, active)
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
        merge_sort(&mut order, |left, right| {
            let (left, right) = (&rows[left as usize], &rows[right as usize]);
            keys.iter()
                .map(|(compare, direction)| match direction {
                    SortDirection::Ascending => compare(left, right),
                    SortDirection::Descending => compare(right, left),
                })
                .find(|ordering| ordering.is_ne())
                .unwrap_or(Ordering::Equal)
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
        // Shares are rounded one by one. A sum that is a hair too large would
        // make the grid scroll sideways.
        let total = |widths: &[f32]| widths.iter().map(|width| f64::from(*width)).sum::<f64>();
        let shared = (0..widths.len())
            .rev()
            .find(|index| self.columns[*index].flex > 0.0 && !chosen.contains_key(index));
        if let Some(last) = shared {
            let excess = total(&widths) - f64::from(viewport);
            if excess > 0.0 && excess < 0.5 {
                widths[last] -= excess as f32;
                while total(&widths) > f64::from(viewport) {
                    widths[last] = widths[last].next_down();
                }
            }
        }
        widths.into()
    }
}

/// Tells columns apart, also where several have the same id.
pub(super) fn column_ids<T: 'static>(columns: &[GridColumn<T>]) -> Rc<[ColumnId]> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    columns
        .iter()
        .map(|column| {
            let id = column.id();
            let count = seen.entry(id).or_default();
            *count += 1;
            (id.clone(), *count - 1)
        })
        .collect()
}

/// The first row that `is` finds, looking at `near` before all others.
fn position<T>(rows: &[T], near: usize, is: impl Fn(&T) -> bool) -> Option<usize> {
    if rows.get(near).is_some_and(&is) {
        return Some(near);
    }
    rows.iter().position(is)
}

/// A stable sort. Unlike the one in the standard library it never panics when
/// the application's comparison contradicts itself, as one of numbers that
/// may be NaN easily does.
fn merge_sort(items: &mut Vec<u32>, compare: impl Fn(u32, u32) -> Ordering) {
    let mut merged = Vec::with_capacity(items.len());
    let mut length = 1;
    while length < items.len() {
        merged.clear();
        for pair in items.chunks(2 * length) {
            let (mut left, mut right) = pair.split_at(length.min(pair.len()));
            while let (Some(&first), Some(&second)) = (left.first(), right.first()) {
                // Runs that are in order already need one comparison.
                if merged.len() % (2 * length) == 0
                    && left
                        .last()
                        .is_some_and(|&last| compare(last, second).is_le())
                {
                    break;
                }
                if compare(first, second).is_le() {
                    merged.push(first);
                    left = &left[1..];
                } else {
                    merged.push(second);
                    right = &right[1..];
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        std::mem::swap(items, &mut merged);
        length *= 2;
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

    fn record(&self, row: usize) -> Option<Record> {
        let source = self.source_row(row)?;
        Some(self.rows.with(source, |row| Record {
            source,
            key: self.key.as_ref().map(|key| (key.of)(row)),
            rows: self.rows.len(),
            texts: if self.key.is_some() {
                Rc::from([])
            } else {
                self.columns
                    .iter()
                    .map(|column| (column.text)(row))
                    .collect()
            },
            saved: Vec::new(),
        }))
    }

    fn find(&self, record: &Record) -> Option<usize> {
        let near = |is: &dyn Fn(&T) -> bool| {
            (record.source < self.rows.len() && self.rows.with(record.source, is))
                .then_some(record.source)
        };
        let source = match (&self.key, &record.key) {
            (Some(key), Some(wanted)) => match &self.rows {
                Rows::Slice(rows) => position(rows, record.source, |row| (key.is)(row, &**wanted)),
                Rows::Lazy { .. } => near(&|row| (key.is)(row, &**wanted)),
            },
            // Only a row that has not changed in a list of the same length
            // passes for the same one, but for what the grid itself has saved
            // in it since.
            _ if record.rows == self.rows.len() && record.texts.len() == self.columns.len() => {
                near(&|row| {
                    let texts: Vec<String> = self
                        .columns
                        .iter()
                        .map(|column| (column.text)(row))
                        .collect();
                    record.is_same(&texts)
                })
            }
            _ => None,
        };
        self.shown_row(source?)
    }

    fn texts(&self, row: usize, columns: Range<usize>, text: &mut dyn FnMut(&str)) {
        self.with_row(row, |row| {
            for column in &self.columns[columns] {
                text(&(column.text)(row));
            }
        });
    }

    fn may_copy(&self, cells: usize, range: CellRange) -> bool {
        let allowed = cells <= self.copy_limit;
        if !allowed && let Some(callback) = &self.callbacks.copy_limit {
            callback(range);
        }
        allowed
    }

    fn is_sortable(&self, column: usize) -> bool {
        self.columns
            .get(column)
            .is_some_and(|column| match &column.sorting {
                Sorting::Off => false,
                // Rows that are computed are never read as a whole.
                Sorting::Grid(_) => matches!(self.rows, Rows::Slice(_)),
                Sorting::Source => true,
            })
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
            Some((commit, source)) => self.rows.with(source, |row| commit(source, row, text)),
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
