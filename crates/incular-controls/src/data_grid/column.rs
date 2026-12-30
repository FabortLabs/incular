use incular_config::Alignment;
use incular_widgets::Widget;
use std::{cmp::Ordering, rc::Rc};

pub(super) type Compare<T> = Rc<dyn Fn(&T, &T) -> Ordering>;
type CellBuilder<T> = Rc<dyn Fn(&T) -> Widget>;
type Commit<T> = Rc<dyn Fn(usize, &T, &str) -> Result<(), String>>;

/// Where a column puts its content, in reading direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    #[default]
    Start,
    Center,
    End,
}

impl ColumnAlign {
    pub(super) fn alignment(self, rtl: bool) -> Alignment {
        match (self, rtl) {
            (Self::Center, _) => Alignment::CENTER,
            (Self::Start, false) | (Self::End, true) => Alignment::CENTER_LEFT,
            (Self::Start, true) | (Self::End, false) => Alignment::CENTER_RIGHT,
        }
    }
}

/// How a click on a header can order the rows.
#[derive(Clone)]
pub(super) enum Sorting<T> {
    Off,
    /// The grid orders the rows itself.
    Grid(Compare<T>),
    /// The application orders them and supplies the rows again.
    Source,
}

/// One column of a [`DataGrid`](super::DataGrid): its title, the text it shows
/// for a row, and what the user can do with it.
///
/// The text is what the cell displays, what is copied and what screen readers
/// announce.
///
/// ```
/// use incular_controls::data_grid::GridColumn;
///
/// struct Person {
///     name: String,
///     age: u32,
/// }
///
/// let columns = [
///     GridColumn::new("Name", |person: &Person| person.name.clone())
///         .flex(1.0)
///         .sort_by_key(|person| person.name.to_lowercase()),
///     GridColumn::new("Age", |person: &Person| person.age)
///         .number()
///         .sort_by_key(|person| person.age),
/// ];
/// ```
pub struct GridColumn<T> {
    pub(super) title: Rc<str>,
    id: Option<Rc<str>>,
    pub(super) text: Rc<dyn Fn(&T) -> String>,
    pub(super) cell: Option<CellBuilder<T>>,
    pub(super) sorting: Sorting<T>,
    pub(super) commit: Option<Commit<T>>,
    pub(super) width: f32,
    pub(super) min_width: f32,
    pub(super) max_width: f32,
    pub(super) flex: f32,
    pub(super) resizable: bool,
    pub(super) align: ColumnAlign,
}

impl<T> Clone for GridColumn<T> {
    fn clone(&self) -> Self {
        Self {
            title: self.title.clone(),
            id: self.id.clone(),
            text: self.text.clone(),
            cell: self.cell.clone(),
            sorting: match &self.sorting {
                Sorting::Off => Sorting::Off,
                Sorting::Grid(compare) => Sorting::Grid(compare.clone()),
                Sorting::Source => Sorting::Source,
            },
            commit: self.commit.clone(),
            ..*self
        }
    }
}

impl<T: 'static> GridColumn<T> {
    /// A column that shows `text` for each row. Any value that can be
    /// displayed works, such as a number or a `String`.
    #[must_use]
    pub fn new<S: ToString>(title: impl Into<Rc<str>>, text: impl Fn(&T) -> S + 'static) -> Self {
        Self {
            title: title.into(),
            id: None,
            text: Rc::new(move |row| text(row).to_string()),
            cell: None,
            sorting: Sorting::Off,
            commit: None,
            width: 140.0,
            min_width: 48.0,
            max_width: f32::INFINITY,
            flex: 0.0,
            resizable: true,
            align: ColumnAlign::Start,
        }
    }

    /// Names the column, so that its width and its place in the sort order go
    /// with it when columns are added, hidden or moved. Defaults to the title.
    ///
    /// Give a column a new id when its comparison starts to mean something
    /// else: rows that are sorted by it are then sorted again.
    #[must_use]
    pub fn key(mut self, id: impl Into<Rc<str>>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub(super) fn id(&self) -> &Rc<str> {
        self.id.as_ref().unwrap_or(&self.title)
    }

    /// The width in logical pixels, until the user resizes the column.
    /// Defaults to 140.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The least width that resizing and [`flex`](Self::flex) allow.
    /// Defaults to 48.
    #[must_use]
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    /// The greatest width that resizing and [`flex`](Self::flex) allow.
    #[must_use]
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    /// Takes a share of the width that the columns leave free, on top of
    /// [`width`](Self::width). A column that the user has resized keeps the
    /// width they gave it.
    #[must_use]
    pub fn flex(mut self, share: f32) -> Self {
        self.flex = share;
        self
    }

    /// Whether the user can drag the edge of the header. On by default.
    #[must_use]
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Where the title and the cells sit.
    #[must_use]
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }

    /// Aligns the column for numbers, at the end of the cell.
    #[must_use]
    pub fn number(self) -> Self {
        self.align(ColumnAlign::End)
    }

    /// Lets the user sort by `key`. Rows with equal keys keep their order.
    ///
    /// The grid can only sort rows in memory. For
    /// [`DataGrid::from_fn`](super::DataGrid::from_fn) use
    /// [`sort_in_source`](Self::sort_in_source).
    #[must_use]
    pub fn sort_by_key<K: Ord>(self, key: impl Fn(&T) -> K + 'static) -> Self {
        self.sort_by(move |left, right| key(left).cmp(&key(right)))
    }

    /// Lets the user sort with a comparison, for example
    /// `|a, b| a.price.total_cmp(&b.price)`. A comparison that contradicts
    /// itself, such as `partial_cmp` with NaN taken as equal, leaves the rows
    /// in no useful order.
    #[must_use]
    pub fn sort_by(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.sorting = Sorting::Grid(Rc::new(compare));
        self
    }

    /// Lets the user sort by this column, but leaves the ordering to the
    /// application: answer
    /// [`DataGrid::on_sort_change`](super::DataGrid::on_sort_change) with new
    /// rows. For rows that come from a database or a server.
    #[must_use]
    pub fn sort_in_source(mut self) -> Self {
        self.sorting = Sorting::Source;
        self
    }

    /// Builds the content of each cell instead of a line of text. Copying and
    /// accessibility still use the text.
    #[must_use]
    pub fn cell<W: Into<Widget>>(mut self, build: impl Fn(&T) -> W + 'static) -> Self {
        self.cell = Some(Rc::new(move |row| build(row).into()));
        self
    }

    /// Lets the user edit the cells. `commit` gets the index of the row in
    /// the rows given to the grid, the row, and the new text. Where rows come
    /// and go on their own, find the row to change by its id: the index is
    /// the one it had when the grid was last built.
    ///
    /// Text that the user did not change is not reported.
    ///
    /// Return an error to refuse the text: the grid shows the message and
    /// keeps the editor open. Otherwise change your data and rebuild the grid
    /// with the new rows.
    ///
    /// The grid then needs a [`row_key`](super::DataGrid::row_key).
    #[must_use]
    pub fn on_edit(
        mut self,
        commit: impl Fn(usize, &T, &str) -> Result<(), String> + 'static,
    ) -> Self {
        self.commit = Some(Rc::new(commit));
        self
    }

    pub(super) fn clamp_width(&self, width: f32) -> f32 {
        // Not `f32::clamp`, which panics on a minimum above the maximum.
        let width = width.min(self.max_width).max(self.min_width);
        if width.is_finite() {
            width.max(1.0)
        } else if self.min_width.is_finite() {
            self.min_width.max(1.0)
        } else {
            1.0
        }
    }
}
