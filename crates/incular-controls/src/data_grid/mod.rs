//! A table that stays fast with any number of rows and columns.
//!
//! [`DataGrid`] builds only the cells on screen and a small margin around
//! them. Its header and any frozen columns stay in place while the rest
//! scrolls. The user can sort, resize columns, select ranges with the mouse or
//! the keyboard, copy them as text and edit cells in place.
//!
//! Describe each [`GridColumn`] by its title and the text it shows for a row:
//!
//! ```
//! use incular_controls::data_grid::{GridColumn, DataGrid};
//! use std::rc::Rc;
//!
//! struct Person {
//!     name: String,
//!     age: u32,
//! }
//!
//! fn people(rows: Rc<[Person]>) -> DataGrid<Person> {
//!     DataGrid::new(
//!         rows,
//!         [
//!             GridColumn::new("Name", |person: &Person| person.name.clone())
//!                 .flex(1.0)
//!                 .sort_by_key(|person| person.name.to_lowercase()),
//!             GridColumn::new("Age", |person: &Person| person.age)
//!                 .number()
//!                 .sort_by_key(|person| person.age),
//!         ],
//!     )
//! }
//! ```
//!
//! # Input
//!
//! | Input | Effect |
//! | --- | --- |
//! | Arrow keys, Page Up, Page Down | Move the active cell |
//! | Home, End | First, last column |
//! | Ctrl or Cmd with an arrow, Home or End | To the edge of the grid |
//! | Shift with any of these, Shift+click, mouse drag | Extend the selection |
//! | Ctrl+A or Cmd+A, Ctrl+C or Cmd+C | Select all, copy |
//! | Enter, F2, double click, typing | Edit the active cell |
//! | Enter, Tab, Escape while editing | Keep and go down, keep and go on, discard |
//! | Up from the first row | Go to the header |
//! | Enter or Space on a header, click | Sort; with Shift, sort by this column as well |
//! | Alt with Left or Right on a header, drag of its edge | Resize; double click resets |
//!
//! Tab leaves the grid, so keyboard users never get stuck in it.
//!
//! Positions are `f32`: past about 16 million logical pixels, which is half a
//! million rows of 32, they are rounded to 2 pixels or more.

mod cells;
mod column;
mod controller;
mod editor;
mod geometry;
mod input;
mod model;
mod style;

pub use column::{ColumnAlign, GridColumn};
pub use controller::{
    CellIndex, CellRange, DataGridController, SelectionMode, SortDirection, SortKey,
};
pub use style::DataGridStyle;

use cells::CellFactory;
use controller::Grid;
use geometry::Geometry;
use incular_config::{Axis, AxisDirection, Constraints, EdgeInsets, TextDirection};
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_semantics::{SemanticRole, SemanticTableInfo};
use incular_widgets::{
    Builder, CacheExtentStyle, CopyScope, Directionality, Focus, KeyEventResult, LayoutBuilder,
    Listener, Positioned, RawScrollbar, Semantics, Stack, Text, TwoDimensionalChildDelegate,
    TwoDimensionalScrollView, Widget,
};
use model::{Model, RowKey, Rows, Source, column_ids};
use std::rc::Rc;

/// How many cells can be copied, unless the application says otherwise.
const COPY_LIMIT: usize = 1_000_000;

/// A table with virtual rows and columns. See the [module](self) for an
/// example and the keyboard shortcuts.
///
/// Every row has the same height. The grid fills the space it is given, so
/// put it where both dimensions are bounded, for example in `Expanded`.
#[derive(Clone)]
pub struct DataGrid<T: 'static> {
    rows: Rows<T>,
    key: Option<RowKey<T>>,
    copy_limit: usize,
    columns: Rc<[GridColumn<T>]>,
    controller: Option<DataGridController>,
    options: Options,
    callbacks: Callbacks<T>,
    label: Option<Rc<str>>,
    sort_labels: [Rc<str>; 2],
    empty: Option<Widget>,
    style: Option<Rc<DataGridStyle>>,
}

#[derive(Clone, Copy, Default)]
struct Options {
    row_height: Option<f32>,
    header_height: Option<f32>,
    frozen_columns: usize,
    mode: SelectionMode,
    striped: bool,
    autofocus: bool,
}

type SortCallback = Rc<dyn Fn(&[SortKey])>;
type SelectionCallback = Rc<dyn Fn(Option<CellRange>)>;
type CopyLimitCallback = Rc<dyn Fn(CellRange)>;
type RowCallback<T> = Rc<dyn Fn(usize, &T)>;

struct Callbacks<T> {
    sort: Option<SortCallback>,
    selection: Option<SelectionCallback>,
    copy_limit: Option<CopyLimitCallback>,
    activate: Option<RowCallback<T>>,
}

impl<T> Clone for Callbacks<T> {
    fn clone(&self) -> Self {
        Self {
            sort: self.sort.clone(),
            selection: self.selection.clone(),
            copy_limit: self.copy_limit.clone(),
            activate: self.activate.clone(),
        }
    }
}

impl<T: 'static> DataGrid<T> {
    /// A grid over rows in memory. Keep them in an `Rc<[T]>` and pass clones
    /// of it: while the rows are the same allocation, a rebuild does not sort
    /// them again.
    #[must_use]
    pub fn new(rows: impl Into<Rc<[T]>>, columns: impl IntoIterator<Item = GridColumn<T>>) -> Self {
        Self::with_rows(Rows::Slice(rows.into()), columns)
    }

    /// A grid that asks for each row when it comes into view, for rows that
    /// are computed or loaded.
    ///
    /// `row` runs again for each cell it builds, so it should be cheap; an
    /// `Rc` of a cached row is a good `T`. The grid reads other rows only to
    /// copy them, up to [`copy_limit`](Self::copy_limit), so it does not sort
    /// them. Mark columns with
    /// [`GridColumn::sort_in_source`] and order the rows yourself.
    #[must_use]
    pub fn from_fn(
        row_count: usize,
        row: impl Fn(usize) -> T + 'static,
        columns: impl IntoIterator<Item = GridColumn<T>>,
    ) -> Self {
        Self::with_rows(
            Rows::Lazy {
                count: row_count,
                row: Rc::new(row),
            },
            columns,
        )
    }

    fn with_rows(rows: Rows<T>, columns: impl IntoIterator<Item = GridColumn<T>>) -> Self {
        Self {
            rows,
            key: None,
            copy_limit: COPY_LIMIT,
            columns: columns.into_iter().collect(),
            controller: None,
            options: Options::default(),
            callbacks: Callbacks {
                sort: None,
                selection: None,
                copy_limit: None,
                activate: None,
            },
            label: None,
            sort_labels: [Rc::from("sorted ascending"), Rc::from("sorted descending")],
            empty: None,
            style: None,
        }
    }

    /// Shares the grid's state with the application.
    #[must_use]
    pub fn controller(mut self, controller: DataGridController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Tells rows apart by something that stays with them, such as an id:
    /// `row_key(|order| order.id)`. No two rows may have the same key.
    ///
    /// A grid with a column that can be edited needs it: it says which record
    /// the text belongs to. Take an id and not a value that the user can edit.
    ///
    /// Set it also when rows can come, go or move while the user works. The
    /// selection then follows its rows, and so does an open editor. Without a
    /// key the selection stays at its row numbers.
    ///
    /// Rows from [`from_fn`](Self::from_fn) are not searched. There an editor
    /// closes, with its text lost, when another row takes the place of its own.
    #[must_use]
    pub fn row_key<K: PartialEq + 'static>(mut self, key: impl Fn(&T) -> K + 'static) -> Self {
        self.key = Some(RowKey::new(key));
        self
    }

    /// The most cells that the user can copy at once, one million unless set.
    /// Copying makes one text of them all, which has to fit in memory.
    #[must_use]
    pub fn copy_limit(mut self, cells: usize) -> Self {
        self.copy_limit = cells;
        self
    }

    /// Runs instead of copying when the selection has more cells than
    /// [`copy_limit`](Self::copy_limit), for example to offer an export.
    #[must_use]
    pub fn on_copy_limit(mut self, callback: impl Fn(CellRange) + 'static) -> Self {
        self.callbacks.copy_limit = Some(Rc::new(callback));
        self
    }

    /// The height of every row. Defaults to the theme's control height.
    #[must_use]
    pub fn row_height(mut self, height: f32) -> Self {
        self.options.row_height = Some(height);
        self
    }

    /// The height of the header. Defaults to the theme's control height.
    #[must_use]
    pub fn header_height(mut self, height: f32) -> Self {
        self.options.header_height = Some(height);
        self
    }

    /// Keeps the first columns in place while the others scroll. In a grid
    /// too narrow for them and some of the others, fewer stay in place.
    #[must_use]
    pub fn frozen_columns(mut self, count: usize) -> Self {
        self.options.frozen_columns = count;
        self
    }

    #[must_use]
    pub fn selection_mode(mut self, mode: SelectionMode) -> Self {
        self.options.mode = mode;
        self
    }

    /// Gives every other row a second background.
    #[must_use]
    pub fn striped(mut self, striped: bool) -> Self {
        self.options.striped = striped;
        self
    }

    /// Takes keyboard focus when the grid first appears.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.options.autofocus = autofocus;
        self
    }

    /// Names the grid for screen readers.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What screen readers say of a sorted column, in the language of the
    /// application. Defaults to "sorted ascending" and "sorted descending".
    #[must_use]
    pub fn sort_labels(
        mut self,
        ascending: impl Into<Rc<str>>,
        descending: impl Into<Rc<str>>,
    ) -> Self {
        self.sort_labels = [ascending.into(), descending.into()];
        self
    }

    /// What to show below the header while there are no rows.
    #[must_use]
    pub fn empty(mut self, widget: impl Into<Widget>) -> Self {
        self.empty = Some(widget.into());
        self
    }

    /// Replaces the colors and text styles of the theme.
    #[must_use]
    pub fn style(mut self, style: DataGridStyle) -> Self {
        self.style = Some(Rc::new(style));
        self
    }

    /// Runs after the sort order changes, with the most significant column
    /// first. Columns with [`GridColumn::sort_in_source`] need it.
    #[must_use]
    pub fn on_sort_change(mut self, callback: impl Fn(&[SortKey]) + 'static) -> Self {
        self.callbacks.sort = Some(Rc::new(callback));
        self
    }

    /// Runs after the selection changes.
    #[must_use]
    pub fn on_selection_change(mut self, callback: impl Fn(Option<CellRange>) + 'static) -> Self {
        self.callbacks.selection = Some(Rc::new(callback));
        self
    }

    /// Runs when the user opens a row, with its index in the rows given to
    /// the grid: Enter or a double click on a cell that cannot be edited.
    #[must_use]
    pub fn on_activate(mut self, callback: impl Fn(usize, &T) + 'static) -> Self {
        self.callbacks.activate = Some(Rc::new(callback));
        self
    }
}

/// What a mounted grid keeps between builds.
struct Mounted<T: 'static> {
    /// The state of a grid that was given no controller.
    own: DataGridController,
    model: std::cell::RefCell<Option<Rc<Model<T>>>>,
    input: Rc<input::Pointer>,
}

impl<T: 'static> From<DataGrid<T>> for Widget {
    /// # Panics
    ///
    /// Panics if a column can be edited and the grid has no
    /// [`row_key`](DataGrid::row_key).
    fn from(grid: DataGrid<T>) -> Self {
        let editable = grid.columns.iter().find(|column| column.commit.is_some());
        if let Some(column) = editable.filter(|_| grid.key.is_none()) {
            panic!(
                "DataGrid: the column \"{}\" has on_edit, so the grid needs a row_key, for example \
                 .row_key(|row| row.id). It keeps the text with its record when rows move.",
                column.title
            );
        }
        Self::with_mounted_value(
            || Mounted::<T> {
                own: DataGridController::new(),
                model: std::cell::RefCell::new(None),
                input: Rc::default(),
            },
            move |mounted, context| {
                let theme = crate::current_control_theme(context);
                let controller = grid.controller.as_ref().unwrap_or(&mounted.own).clone();
                let style = grid
                    .style
                    .clone()
                    .unwrap_or_else(|| Rc::new(DataGridStyle::from_theme(&theme)));
                let height = |chosen: Option<f32>| {
                    chosen
                        .filter(|height| height.is_finite() && *height >= 1.0)
                        .unwrap_or(theme.metrics.control_height)
                };
                let view = View {
                    heights: [
                        height(grid.options.header_height),
                        height(grid.options.row_height),
                    ],
                    rtl: Directionality::maybe_of(context) == Some(TextDirection::Rtl),
                    controller,
                    style,
                    options: grid.options,
                    label: grid.label.clone(),
                    empty: grid.empty.clone(),
                };
                let previous = mounted.model.borrow().clone();
                let model = Rc::new(Model::new(
                    Source {
                        rows: grid.rows.clone(),
                        key: grid.key.clone(),
                        copy_limit: grid.copy_limit,
                    },
                    grid.columns.clone(),
                    grid.callbacks.clone(),
                    grid.options.mode,
                    view.controller.clone(),
                    previous.as_deref(),
                ));
                mounted.model.replace(Some(model.clone()));
                let erased: Rc<dyn Grid> = model.clone();
                if let Some(previous) = &previous {
                    previous.settle();
                }
                view.controller.set_columns(column_ids(&model.columns));
                let same = previous
                    .as_ref()
                    .is_some_and(|previous| model.has_rows_of(previous));
                view.controller
                    .mount(&erased, same, |range| match &previous {
                        Some(previous) => model.carry(previous, range),
                        None => range,
                    });
                // Reading the order here builds the cells again after a sort.
                let sort = view.controller.sort();
                let factory = Rc::new(CellFactory {
                    model: model.clone(),
                    controller: view.controller.clone(),
                    style: view.style.clone(),
                    striped: grid.options.striped,
                    rtl: view.rtl,
                    sort,
                    sort_labels: grid.sort_labels.clone(),
                });
                let delegate = TwoDimensionalChildDelegate::new(
                    model.row_count() + 1,
                    model.columns.len(),
                    move |cell| Some(factory.build(cell.y_index, cell.x_index)),
                )
                // Text cells are cheap to paint: a layer for each costs more
                // than it saves.
                .add_repaint_boundaries(false);
                view.build(model, delegate, mounted.input.clone())
            },
        )
    }
}

/// The parts of a grid that do not depend on its row type.
#[derive(Clone)]
struct View {
    controller: DataGridController,
    style: Rc<DataGridStyle>,
    options: Options,
    /// The header, then each row.
    heights: [f32; 2],
    rtl: bool,
    label: Option<Rc<str>>,
    empty: Option<Widget>,
}

impl View {
    fn build<T: 'static>(
        self,
        model: Rc<Model<T>>,
        delegate: TwoDimensionalChildDelegate<Widget>,
        input: Rc<input::Pointer>,
    ) -> Widget {
        let controller = self.controller.clone();
        let label = self.label.clone();
        let autofocus = self.options.autofocus;
        let size = SemanticTableInfo::size(model.row_count() + 1, model.columns.len());
        let titles: Rc<[Rc<str>]> = model
            .columns
            .iter()
            .map(|column| column.title.clone())
            .collect();
        let body = LayoutBuilder::new(move |_, constraints| {
            let viewport = viewport_size(constraints);
            let widths = model.widths(viewport.width, &self.controller.chosen_widths());
            let geometry = Geometry::new(
                viewport,
                widths,
                self.heights,
                model.row_count(),
                self.options.frozen_columns,
                self.rtl,
            );
            self.controller.set_geometry(geometry.clone());
            self.viewport(&geometry, delegate.clone(), &input, titles.clone())
        });
        let mut table = Semantics::new(body)
            .role(SemanticRole::Table)
            .table(size)
            .container(true)
            .explicit_child_nodes(true);
        if let Some(label) = label {
            table = table.label(&*label);
        }
        let copied = controller.clone();
        let all = controller.clone();
        let keys = controller.clone();
        let focused = controller.clone();
        let focus = Focus::new(table)
            .node(controller.focus_node().clone())
            .autofocus(autofocus)
            // The active cell reports focus to screen readers, not the grid.
            .include_semantics(false)
            .on_key_event(move |_, event| {
                if input::key(&keys, &event) {
                    KeyEventResult::Handled
                } else {
                    KeyEventResult::Ignored
                }
            })
            .on_focus_change(move |has_focus| input::focus_changed(&focused, has_focus));
        CopyScope::new(focus, move || copied.copy_text())
            .on_select_all(move || all.select_all())
            .into()
    }

    fn viewport(
        &self,
        geometry: &Geometry,
        delegate: TwoDimensionalChildDelegate<Widget>,
        input: &Rc<input::Pointer>,
        titles: Rc<[Rc<str>]>,
    ) -> Widget {
        let (horizontal, vertical) = self.controller.scroll_controllers();
        let [header, row] = self.heights;
        let mut view = TwoDimensionalScrollView::with_controllers(
            delegate,
            horizontal.clone(),
            vertical.clone(),
            row,
            1.0,
        );
        let direction = if self.rtl {
            AxisDirection::Left
        } else {
            AxisDirection::Right
        };
        view.try_set_axis_directions(direction, AxisDirection::Down)
            .expect("left and right are horizontal, down is vertical");
        let viewport = view.viewport_mut();
        // Cells are built on the frame that shows them either way, so a wide
        // margin only makes a jump to another page slower.
        viewport.set_cache_extent(2.0 * row, CacheExtentStyle::Pixels);
        viewport.set_pinned(Axis::Vertical, 1);
        viewport.set_pinned(Axis::Horizontal, geometry.frozen);
        viewport
            .try_set_extents(Axis::Vertical, [header])
            .expect("the header height is finite and positive");
        viewport
            .try_set_extents(Axis::Horizontal, geometry.widths.clone())
            .expect("column widths are clamped to finite, positive numbers");

        let listener = {
            let (down, moved, up, cancel) =
                (input.clone(), input.clone(), input.clone(), input.clone());
            let controllers = [(); 3].map(|()| self.controller.clone());
            let [on_down, on_move, on_up] = controllers;
            Listener::new(view)
                .on_pointer_down(move |event| down.down(&on_down, &event))
                .on_pointer_move(move |event| moved.moved(&on_move, &event))
                .on_pointer_up(move |event| up.up(&on_up, &event))
                .on_pointer_cancel(move |event| cancel.cancel(&event))
        };
        // The bars run beside the cells that scroll, not beside the pinned ones.
        let frozen = geometry.frozen_width();
        let (left, right) = if self.rtl {
            (0.0, frozen)
        } else {
            (frozen, 0.0)
        };
        let scrollbar = |controller: &ScrollController, padding, child: Widget| {
            RawScrollbar::new(controller.clone())
                .padding(padding)
                .into_widget(child)
        };
        let scrolling = scrollbar(
            vertical,
            EdgeInsets::only(0.0, header, 0.0, 0.0),
            scrollbar(
                horizontal,
                EdgeInsets::only(left, 0.0, right, 0.0),
                listener.into(),
            ),
        );

        let mut layers = vec![scrolling];
        if geometry.rows == 0
            && let Some(empty) = &self.empty
        {
            layers.push(
                Positioned::new(empty.clone())
                    .left(0.0)
                    .right(0.0)
                    .top(header)
                    .bottom(0.0)
                    .into(),
            );
        }
        layers.push(editor::layer(
            &self.controller,
            geometry,
            titles,
            &self.style,
        ));
        layers.push(self.edit_error());
        Stack::new(layers).into()
    }

    /// Why a column refused the text of the open editor, along the bottom
    /// edge, where no cell can hide it.
    fn edit_error(&self) -> Widget {
        let controller = self.controller.clone();
        let style = self.style.clone();
        let message = Builder::new(move |_| {
            let Some(error) = controller.edit().and_then(|edit| edit.error) else {
                return incular_widgets::SizedBox::shrink().into();
            };
            Semantics::new(
                incular_widgets::Container::new()
                    .padding(EdgeInsets::symmetric(12.0, 6.0))
                    .color(style.error)
                    .child(
                        Text::new(error.to_string())
                            .style(style.text.clone().color(style.background)),
                    ),
            )
            .container(true)
            .live_region(true)
            .into()
        });
        Positioned::new(message)
            .left(0.0)
            .right(0.0)
            .bottom(0.0)
            .into()
    }
}

fn viewport_size(constraints: Constraints) -> Size {
    // An unbounded grid reports its error from the viewport's layout.
    let bounded = |extent: f32| if extent.is_finite() { extent } else { 0.0 };
    Size::new(
        bounded(constraints.max_width()),
        bounded(constraints.max_height()),
    )
}
