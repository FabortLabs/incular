use super::geometry::Geometry;
use incular_core::{
    Offset,
    reactivity::{DependencySource, ReactiveCell},
};
use incular_scroll::ScrollController;
use incular_widgets::{FocusNode, internal::TextEditingController};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    ops::Range,
    rc::{Rc, Weak},
};

/// A cell, counted in the order the grid shows its rows. Sorting changes
/// which data a row number stands for;
/// [`DataGridController::source_row`] gives the index in the application's rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellIndex {
    pub row: usize,
    pub column: usize,
}

impl CellIndex {
    #[must_use]
    pub const fn new(row: usize, column: usize) -> Self {
        Self { row, column }
    }
}

/// The rectangle of selected cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRange {
    /// The cell the selection started from.
    pub anchor: CellIndex,
    /// The cell that has the focus ring and that the keyboard moves.
    pub active: CellIndex,
}

impl CellRange {
    #[must_use]
    pub const fn new(anchor: CellIndex, active: CellIndex) -> Self {
        Self { anchor, active }
    }

    /// The selected rows, as shown.
    #[must_use]
    pub fn rows(&self) -> Range<usize> {
        self.anchor.row.min(self.active.row)..self.anchor.row.max(self.active.row) + 1
    }

    /// The selected columns.
    #[must_use]
    pub fn columns(&self) -> Range<usize> {
        self.anchor.column.min(self.active.column)..self.anchor.column.max(self.active.column) + 1
    }

    #[must_use]
    pub fn contains(&self, cell: CellIndex) -> bool {
        self.rows().contains(&cell.row) && self.columns().contains(&cell.column)
    }
}

/// What a click or the keyboard selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionMode {
    /// Rectangles of cells, as in a spreadsheet.
    #[default]
    Cells,
    /// Whole rows, as in a list of files.
    Rows,
    /// One cell at a time, for moving about and editing.
    Single,
}

/// The direction of a sort.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// One column the rows are ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub column: usize,
    pub direction: SortDirection,
}

impl SortKey {
    #[must_use]
    pub const fn ascending(column: usize) -> Self {
        Self {
            column,
            direction: SortDirection::Ascending,
        }
    }

    #[must_use]
    pub const fn descending(column: usize) -> Self {
        Self {
            column,
            direction: SortDirection::Descending,
        }
    }
}

/// What the controller needs from the mounted grid, without its row type.
pub(super) trait Grid {
    fn row_count(&self) -> usize;
    fn column_count(&self) -> usize;
    fn mode(&self) -> SelectionMode;
    fn text(&self, cell: CellIndex) -> String;
    fn source_row(&self, row: usize) -> Option<usize>;
    /// Where a row of the application's data is shown.
    fn shown_row(&self, source: usize) -> Option<usize>;
    fn is_sortable(&self, column: usize) -> bool;
    fn is_resizable(&self, column: usize) -> bool;
    fn is_editable(&self, column: usize) -> bool;
    fn clamp_width(&self, column: usize, width: f32) -> f32;
    fn commit(&self, cell: CellIndex, text: &str) -> Result<(), String>;
    /// Whether the application opens rows itself.
    fn activate(&self, row: usize) -> bool;
    fn selection_changed(&self, selection: Option<CellRange>);
    fn sort_changed(&self, sort: &[SortKey]);
}

/// An open editor.
#[derive(Clone)]
pub(super) struct Edit {
    pub(super) cell: CellIndex,
    pub(super) editor: TextEditingController,
    pub(super) focus: FocusNode,
    pub(super) error: Option<Rc<str>>,
}

/// How one cell looks. A cell builds again only when its own status changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CellStatus {
    pub(super) selected: bool,
    pub(super) active: bool,
    pub(super) focused: bool,
    pub(super) editing: bool,
    pub(super) invalid: bool,
}

/// The row number that stands for the header.
pub(super) const HEADER: usize = usize::MAX;

struct State {
    sort: ReactiveCell<Vec<SortKey>>,
    selection: ReactiveCell<Option<CellRange>>,
    /// The widths the user chose. The others follow the columns.
    widths: ReactiveCell<BTreeMap<usize, f32>>,
    edit: ReactiveCell<Option<Edit>>,
    /// The header the keyboard is on.
    header: Cell<Option<usize>>,
    focused: Cell<bool>,
    /// Whether Shift is down, for clicks: pointer events do not say.
    shift: Cell<bool>,
    horizontal: ScrollController,
    vertical: ScrollController,
    focus: FocusNode,
    geometry: RefCell<Geometry>,
    grid: RefCell<Option<Weak<dyn Grid>>>,
    /// The cells that are built, and the status each was built with.
    cells: RefCell<HashMap<CellIndex, (DependencySource, CellStatus)>>,
}

/// The state of a [`DataGrid`](super::DataGrid): selection, sort order, column
/// widths, scroll position and open editor.
///
/// A grid makes its own. Pass one with
/// [`DataGrid::controller`](super::DataGrid::controller) to read or change this
/// state from outside, or to keep it while the grid is not mounted. Clones
/// share the state. Give each mounted grid a controller of its own.
///
/// Reading [`selection`](Self::selection), [`sort`](Self::sort) or
/// [`editing`](Self::editing) in a builder rebuilds it when the value changes.
#[derive(Clone)]
pub struct DataGridController(Rc<State>);

impl Default for DataGridController {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for DataGridController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataGridController")
            .field("selection", &*self.0.selection.borrow())
            .field("sort", &*self.0.sort.borrow())
            .finish_non_exhaustive()
    }
}

impl PartialEq for DataGridController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl DataGridController {
    #[must_use]
    pub fn new() -> Self {
        Self(Rc::new(State {
            sort: ReactiveCell::new(Vec::new()),
            selection: ReactiveCell::new(None),
            widths: ReactiveCell::new(BTreeMap::new()),
            edit: ReactiveCell::new(None),
            header: Cell::new(None),
            focused: Cell::new(false),
            shift: Cell::new(false),
            horizontal: ScrollController::new(),
            vertical: ScrollController::new(),
            focus: FocusNode::new(),
            geometry: RefCell::default(),
            grid: RefCell::new(None),
            cells: RefCell::default(),
        }))
    }

    /// The selected cells.
    #[must_use]
    pub fn selection(&self) -> Option<CellRange> {
        self.0.selection.source().track();
        *self.0.selection.borrow()
    }

    /// The selected rows as indexes into the application's rows, in the order
    /// the grid shows them.
    #[must_use]
    pub fn selected_source_rows(&self) -> Vec<usize> {
        self.selection()
            .into_iter()
            .flat_map(|range| range.rows())
            .filter_map(|row| self.source_row(row))
            .collect()
    }

    /// Selects one cell and scrolls to it.
    pub fn select(&self, cell: CellIndex) {
        self.select_range(CellRange::new(cell, cell));
    }

    /// Selects a rectangle and scrolls to its active cell. Cells past the end
    /// of a mounted grid count as its last ones.
    pub fn select_range(&self, range: CellRange) {
        if let Some(range) = self.clamp(range) {
            self.0.header.set(None);
            self.set_selection(Some(range));
            self.reveal(range.active);
        }
    }

    /// Selects every cell. The first one becomes active, but the grid does not
    /// scroll to it.
    pub fn select_all(&self) {
        let Some(grid) = self.grid() else { return };
        let (rows, columns) = (grid.row_count(), grid.column_count());
        if rows == 0 || columns == 0 || grid.mode() == SelectionMode::Single {
            return;
        }
        self.0.header.set(None);
        self.set_selection(Some(CellRange::new(
            CellIndex::new(rows - 1, columns - 1),
            CellIndex::default(),
        )));
    }

    pub fn clear_selection(&self) {
        self.set_selection(None);
    }

    /// The columns the rows are ordered by, the most significant first.
    #[must_use]
    pub fn sort(&self) -> Vec<SortKey> {
        self.0.sort.source().track();
        self.0.sort.borrow().clone()
    }

    /// Orders the rows. The selection stays on the active cell's data.
    pub fn set_sort(&self, sort: impl IntoIterator<Item = SortKey>) {
        let sort: Vec<_> = sort.into_iter().collect();
        if *self.0.sort.borrow() == sort {
            return;
        }
        self.cancel_edit();
        let grid = self.grid();
        let active = (*self.0.selection.borrow()).map(|range| range.active);
        let source = grid
            .as_ref()
            .zip(active)
            .and_then(|(grid, active)| grid.source_row(active.row));
        self.0.sort.borrow_mut().clone_from(&sort);
        if let Some((grid, active)) = grid.as_ref().zip(active) {
            let row = source.and_then(|source| grid.shown_row(source));
            let active = CellIndex::new(row.unwrap_or(active.row), active.column);
            self.set_selection(Some(CellRange::new(active, active)));
        }
        self.0.sort.source().notify();
        if let Some(grid) = grid {
            grid.sort_changed(&sort);
        }
    }

    /// Moves a column to its next order: ascending, descending, then none.
    /// With `add`, the other columns keep theirs.
    pub(super) fn cycle_sort(&self, column: usize, add: bool) {
        if !self.grid().is_some_and(|grid| grid.is_sortable(column)) {
            return;
        }
        let mut sort = self.0.sort.borrow().clone();
        let current = sort.iter().position(|key| key.column == column);
        let next = match current.map(|index| sort[index].direction) {
            None => Some(SortKey::ascending(column)),
            Some(SortDirection::Ascending) => Some(SortKey::descending(column)),
            Some(SortDirection::Descending) => None,
        };
        if !add {
            sort.clear();
            sort.extend(next);
        } else {
            match (current, next) {
                (Some(index), Some(next)) => sort[index] = next,
                (Some(index), None) => {
                    sort.remove(index);
                }
                (None, next) => sort.extend(next),
            }
        }
        self.set_sort(sort);
    }

    /// The index in the application's rows of a row the grid shows. `None`
    /// past the last row and while no grid is mounted.
    #[must_use]
    pub fn source_row(&self, row: usize) -> Option<usize> {
        self.grid()?.source_row(row)
    }

    /// The width of a column at the last layout.
    #[must_use]
    pub fn column_width(&self, column: usize) -> Option<f32> {
        self.0.geometry.borrow().widths.get(column).copied()
    }

    /// Sets a column's width as if the user had dragged its edge.
    pub fn set_column_width(&self, column: usize, width: f32) {
        let width = self
            .grid()
            .map_or(width, |grid| grid.clamp_width(column, width));
        if !width.is_finite() {
            return;
        }
        if self.0.widths.borrow_mut().insert(column, width) != Some(width) {
            self.0.widths.source().notify();
        }
    }

    /// Gives a column back the width its [`GridColumn`](super::GridColumn) asks for.
    pub fn reset_column_width(&self, column: usize) {
        let removed = self.0.widths.borrow_mut().remove(&column);
        if removed.is_some() {
            self.0.widths.source().notify();
        }
    }

    /// Scrolls as little as needed to show a cell.
    pub fn reveal(&self, cell: CellIndex) {
        self.reveal_at(Some(cell.row), cell.column);
    }

    fn reveal_at(&self, row: Option<usize>, column: usize) {
        let scroll = self.scroll();
        let target = self.0.geometry.borrow().reveal(row, column, scroll);
        if target.x != scroll.x {
            self.0.horizontal.jump_to(target.x);
        }
        if target.y != scroll.y {
            self.0.vertical.jump_to(target.y);
        }
    }

    /// The horizontal and the vertical scroll position.
    #[must_use]
    pub fn scroll_controllers(&self) -> (&ScrollController, &ScrollController) {
        (&self.0.horizontal, &self.0.vertical)
    }

    /// The node that has focus while the user works in the grid.
    #[must_use]
    pub fn focus_node(&self) -> &FocusNode {
        &self.0.focus
    }

    /// The selected cells as text: a tab between columns and a line for each
    /// row, which spreadsheets read as cells. Text that holds a tab, a quote
    /// or a line break is quoted. `None` without a selection or a mounted grid.
    ///
    /// The platform's copy shortcut puts the same text on the clipboard.
    #[must_use]
    pub fn copy_text(&self) -> Option<String> {
        let grid = self.grid()?;
        let range = self.clamp((*self.0.selection.borrow())?)?;
        let columns = match grid.mode() {
            SelectionMode::Rows => 0..grid.column_count(),
            SelectionMode::Cells | SelectionMode::Single => range.columns(),
        };
        let mut copied = String::new();
        for row in range.rows() {
            if row > range.rows().start {
                copied.push('\n');
            }
            for column in columns.clone() {
                if column > columns.start {
                    copied.push('\t');
                }
                push_field(&mut copied, &grid.text(CellIndex::new(row, column)));
            }
        }
        Some(copied)
    }

    /// The cell whose editor is open.
    #[must_use]
    pub fn editing(&self) -> Option<CellIndex> {
        self.0.edit.source().track();
        self.0.edit.borrow().as_ref().map(|edit| edit.cell)
    }

    /// Opens the editor of a cell, with its text. Returns `false` when the
    /// column has no [`GridColumn::on_edit`](super::GridColumn::on_edit) or no grid
    /// is mounted.
    pub fn start_edit(&self, cell: CellIndex) -> bool {
        self.open_editor(cell, None)
    }

    /// `replacement` takes the place of the cell's text, for a user who
    /// starts to type over it.
    pub(super) fn open_editor(&self, cell: CellIndex, replacement: Option<&str>) -> bool {
        let Some(grid) = self.grid() else {
            return false;
        };
        if cell.row >= grid.row_count()
            || cell.column >= grid.column_count()
            || !grid.is_editable(cell.column)
        {
            return false;
        }
        if self
            .0
            .edit
            .borrow()
            .as_ref()
            .is_some_and(|edit| edit.cell == cell)
        {
            return true;
        }
        self.finish_edit();
        self.select(cell);
        let editor = TextEditingController::new();
        editor.set_text(replacement.map_or_else(|| grid.text(cell), str::to_owned));
        let edit = Edit {
            cell,
            editor,
            focus: FocusNode::new(),
            error: None,
        };
        edit.focus.request_focus();
        self.set_edit(Some(edit));
        true
    }

    /// Gives the open editor's text to the column. Returns `false` when the
    /// column refuses it; the editor then stays open and shows why.
    pub fn commit_edit(&self) -> bool {
        // The callback may change this controller, so nothing stays borrowed.
        let Some(mut edit) = self.0.edit.borrow().clone() else {
            return true;
        };
        let Some(grid) = self.grid() else {
            self.cancel_edit();
            return true;
        };
        let text = edit.editor.text();
        let result = if text == grid.text(edit.cell) {
            Ok(())
        } else {
            grid.commit(edit.cell, &text)
        };
        match result {
            Ok(()) => {
                self.close_editor();
                true
            }
            Err(message) => {
                edit.error = Some(message.into());
                self.set_edit(Some(edit));
                false
            }
        }
    }

    /// Closes the editor without changing the cell.
    pub fn cancel_edit(&self) {
        if self.0.edit.borrow().is_some() {
            self.close_editor();
        }
    }

    /// Closes the editor when the user leaves it: keeps the text if the
    /// column takes it.
    pub(super) fn finish_edit(&self) {
        if !self.commit_edit() {
            self.cancel_edit();
        }
    }

    fn close_editor(&self) {
        let had_focus = self.0.focused.get();
        self.set_edit(None);
        if had_focus {
            self.0.focus.request_focus();
        }
    }

    pub(super) fn edit(&self) -> Option<Edit> {
        self.0.edit.source().track();
        self.0.edit.borrow().clone()
    }

    fn set_edit(&self, edit: Option<Edit>) {
        *self.0.edit.borrow_mut() = edit;
        self.refresh_cells();
        self.0.edit.source().notify();
    }

    // The mounted grid's side.

    pub(super) fn mount(&self, grid: &Rc<dyn Grid>) {
        self.0.grid.replace(Some(Rc::downgrade(grid)));
        // The new rows may be fewer. Every cell is about to build again, so
        // none has to be told.
        let clamped = (*self.0.selection.borrow()).and_then(|range| self.clamp(range));
        *self.0.selection.borrow_mut() = clamped;
        let edit_left = self.0.edit.borrow().as_ref().is_some_and(|edit| {
            edit.cell.row >= grid.row_count() || edit.cell.column >= grid.column_count()
        });
        if edit_left {
            *self.0.edit.borrow_mut() = None;
        }
    }

    pub(super) fn grid(&self) -> Option<Rc<dyn Grid>> {
        self.0.grid.borrow().as_ref()?.upgrade()
    }

    pub(super) fn geometry(&self) -> std::cell::Ref<'_, Geometry> {
        self.0.geometry.borrow()
    }

    pub(super) fn set_geometry(&self, geometry: Geometry) {
        self.0.geometry.replace(geometry);
    }

    pub(super) fn chosen_widths(&self) -> BTreeMap<usize, f32> {
        self.0.widths.source().track();
        self.0.widths.borrow().clone()
    }

    pub(super) fn scroll(&self) -> Offset {
        Offset::new(self.0.horizontal.offset(), self.0.vertical.offset())
    }

    /// The selection, read by input rather than by a builder.
    pub(super) fn current(&self) -> Option<CellRange> {
        *self.0.selection.borrow()
    }

    pub(super) fn current_sort(&self) -> Vec<SortKey> {
        self.0.sort.borrow().clone()
    }

    pub(super) fn is_sorted_by(&self, sort: &[SortKey]) -> bool {
        *self.0.sort.borrow() == sort
    }

    pub(super) fn current_edit(&self) -> Option<CellIndex> {
        self.0.edit.borrow().as_ref().map(|edit| edit.cell)
    }

    /// Adds text to an open editor that does not have focus yet.
    pub(super) fn type_ahead(&self, text: &str) -> bool {
        let edit = self.0.edit.borrow().clone();
        let Some(edit) = edit.filter(|edit| !edit.focus.has_focus()) else {
            return false;
        };
        edit.editor.set_text(edit.editor.text() + text);
        true
    }

    pub(super) fn shift(&self) -> bool {
        self.0.shift.get()
    }

    pub(super) fn set_shift(&self, down: bool) {
        self.0.shift.set(down);
    }

    pub(super) fn header(&self) -> Option<usize> {
        self.0.header.get()
    }

    /// Moves the keyboard to a header, or back to the cells.
    pub(super) fn set_header(&self, column: Option<usize>) {
        if self.0.header.replace(column) != column {
            self.refresh_cells();
        }
        if let Some(column) = column {
            self.reveal_at(None, column);
        }
    }

    pub(super) fn set_focused(&self, focused: bool) {
        if self.0.focused.replace(focused) != focused {
            self.refresh_cells();
        }
    }

    pub(super) fn clamp(&self, range: CellRange) -> Option<CellRange> {
        let Some(grid) = self.grid() else {
            return Some(range);
        };
        let last_row = grid.row_count().checked_sub(1)?;
        let last_column = grid.column_count().checked_sub(1)?;
        let clamp =
            |cell: CellIndex| CellIndex::new(cell.row.min(last_row), cell.column.min(last_column));
        let active = clamp(range.active);
        let anchor = match grid.mode() {
            SelectionMode::Single => active,
            SelectionMode::Cells | SelectionMode::Rows => clamp(range.anchor),
        };
        Some(CellRange::new(anchor, active))
    }

    fn set_selection(&self, selection: Option<CellRange>) {
        let changed =
            std::mem::replace(&mut *self.0.selection.borrow_mut(), selection) != selection;
        self.refresh_cells();
        if changed {
            self.0.selection.source().notify();
            if let Some(grid) = self.grid() {
                grid.selection_changed(selection);
            }
        }
    }

    /// The status a cell builds with. The builder that calls this runs again
    /// when the status changes.
    pub(super) fn track_cell(&self, cell: CellIndex) -> CellStatus {
        let status = self.status(cell, self.grid().map(|grid| grid.mode()));
        let mut cells = self.0.cells.borrow_mut();
        let entry = cells.entry(cell).or_default();
        entry.1 = status;
        entry.0.track();
        status
    }

    fn status(&self, cell: CellIndex, mode: Option<SelectionMode>) -> CellStatus {
        if cell.row == HEADER {
            let active = self.0.header.get() == Some(cell.column);
            return CellStatus {
                active,
                focused: active && self.0.focused.get(),
                ..CellStatus::default()
            };
        }
        let selection = *self.0.selection.borrow();
        let edit = self.0.edit.borrow();
        let edit = edit.as_ref().filter(|edit| edit.cell == cell);
        let active =
            self.0.header.get().is_none() && selection.is_some_and(|range| range.active == cell);
        CellStatus {
            selected: selection.is_some_and(|range| match mode {
                Some(SelectionMode::Rows) => range.rows().contains(&cell.row),
                _ => range.contains(cell),
            }),
            active,
            focused: active && self.0.focused.get(),
            editing: edit.is_some(),
            invalid: edit.is_some_and(|edit| edit.error.is_some()),
        }
    }

    /// Rebuilds the built cells whose status has changed, and only those.
    fn refresh_cells(&self) {
        let mode = self.grid().map(|grid| grid.mode());
        let mut changed = Vec::new();
        self.0.cells.borrow_mut().retain(|cell, (source, built)| {
            if source.subscriber_count() == 0 {
                return false;
            }
            if self.status(*cell, mode) != *built {
                changed.push(source.clone());
            }
            true
        });
        for source in changed {
            source.notify();
        }
    }
}

/// Appends one tab-separated field, quoted where a spreadsheet needs it.
fn push_field(line: &mut String, text: &str) {
    if text.contains(['\t', '\n', '\r', '"']) {
        line.push('"');
        for part in text.split_inclusive('"') {
            line.push_str(part);
            if part.ends_with('"') {
                line.push('"');
            }
        }
        line.push('"');
    } else {
        line.push_str(text);
    }
}
