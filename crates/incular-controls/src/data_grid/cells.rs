use super::{
    SortDirection, SortKey,
    column::GridColumn,
    controller::{CellIndex, DataGridController, Edit, Grid, HEADER},
    input,
    model::Model,
    style::{DataGridStyle, mix},
};
use crate::{ControlIcon, EDITOR_SELECTION_COLOR};
use incular_core::Color;
use incular_semantics::{SemanticRole, SemanticSortDirection, SemanticTableInfo};
use incular_widgets::{
    Align, Border, BorderSide, BoxDecoration, Builder, DecoratedBox, EditableText, Expanded, Focus,
    GestureDetector, HitTestBehavior, MouseCursor, MouseRegion, Padding, Positioned, Row,
    Semantics, SizedBox, Stack, Text, TextOverflow, Widget,
};
use std::{cell::Cell, rc::Rc};

const SORT_ICON: f32 = 14.0;
/// The part of a header that resizes its column, for a mouse and a finger.
const HANDLE: f32 = 12.0;
const FOCUS_RING: f32 = 2.0;

/// Builds the cells of one build of a grid.
pub(super) struct CellFactory<T: 'static> {
    pub(super) model: Rc<Model<T>>,
    pub(super) controller: DataGridController,
    pub(super) style: Rc<DataGridStyle>,
    pub(super) striped: bool,
    pub(super) rtl: bool,
    pub(super) sort: Vec<SortKey>,
    pub(super) sort_labels: [Rc<str>; 2],
}

impl<T: 'static> CellFactory<T> {
    /// The cell of the viewport at `row`, where row 0 is the header.
    pub(super) fn build(self: &Rc<Self>, row: usize, column: usize) -> Widget {
        let factory = self.clone();
        match row.checked_sub(1) {
            None => Builder::new(move |_| factory.header(column)).into(),
            Some(row) => {
                let cell = CellIndex::new(row, column);
                Builder::new(move |_| factory.cell(cell)).into()
            }
        }
    }

    fn column(&self, index: usize) -> &GridColumn<T> {
        &self.model.columns[index]
    }

    fn cell(&self, cell: CellIndex) -> Widget {
        let status = self.controller.track_cell(cell);
        let column = self.column(cell.column);
        let style = &self.style;
        let mut background = if self.striped && cell.row % 2 == 1 {
            style.alternate_background
        } else {
            style.background
        };
        let edit = status.editing.then(|| self.controller.edit()).flatten();
        if status.selected && edit.is_none() {
            background = mix(background, style.selection);
        }
        let ring = match (&edit, status.invalid) {
            (Some(_), true) => Some(style.error),
            _ => status.active.then_some(style.focus),
        };
        let content = self.model.with_row(cell.row, |row| {
            (
                (column.text)(row),
                column.cell.as_ref().map(|build| build(row)),
            )
        });
        let Some((text, custom)) = content else {
            return self.frame(SizedBox::shrink(), background, None);
        };

        let editing = edit.is_some();
        let is_custom = custom.is_some() && !editing;
        let content: Widget = match (edit, custom) {
            (Some(edit), _) => self.editor(edit),
            (None, Some(custom)) => custom,
            (None, None) => Text::new(text.clone())
                .style(style.text.clone())
                .max_lines(Some(1))
                .overflow(TextOverflow::Ellipsis)
                .into(),
        };
        let aligned = if editing {
            content
        } else {
            Align::new(column.align.alignment(self.rtl), content).into()
        };
        let framed = self.frame(Padding::new(style.cell_padding, aligned), background, ring);
        if editing {
            // The editor describes itself.
            return framed;
        }
        let (tapped, focused) = (self.controller.clone(), self.controller.clone());
        Semantics::new(framed)
            .role(SemanticRole::Cell)
            .container(true)
            // The label already says what a line of text would.
            .exclude_semantics(!is_custom)
            // Not every platform relates a cell to its header, so each cell
            // names its column.
            .label(format!("{}: {text}", column.title))
            .table(SemanticTableInfo::cell(cell.row + 1, cell.column))
            .selected(status.selected)
            .focusable(true)
            .focused(status.focused)
            .on_focus(move || {
                focused.focus_node().request_focus();
                focused.select(cell);
            })
            .on_tap(move || {
                // The first tap selects, as with a finger; the next opens.
                tapped.focus_node().request_focus();
                if tapped.current().is_some_and(|range| range.active == cell) {
                    input::open(&tapped, cell);
                } else {
                    tapped.select(cell);
                }
            })
            .into()
    }

    /// An opaque box with grid lines, or with a ring if it is the active cell.
    fn frame(&self, child: impl Into<Widget>, background: Color, ring: Option<Color>) -> Widget {
        let border = match ring {
            Some(color) => Border::new(FOCUS_RING, color),
            None => {
                let line = BorderSide::solid(self.style.grid_line, 1.0);
                let border = Border::builder().bottom(line);
                if self.rtl {
                    border.left(line).build()
                } else {
                    border.right(line).build()
                }
            }
        };
        DecoratedBox::new(child)
            .decoration(BoxDecoration::new().color(background).border(border))
            .into()
    }

    fn editor(&self, edit: Edit) -> Widget {
        let controller = self.controller.clone();
        let (cell, focus) = (edit.cell, edit.focus.clone());
        let label = self.column(cell.column).title.clone();
        let editor = EditableText::new(edit.editor)
            .focus_node(focus)
            // The first typed letter is already in the editor.
            .select_all_on_focus(false)
            .center_single_line_vertically(true)
            .platform_tap_selection(true)
            .selection_color(EDITOR_SELECTION_COLOR)
            .cursor_color(self.style.focus)
            .style(self.style.text.clone())
            .context_menu_builder_rc(Some(
                crate::text_context_menu::default_text_context_menu_builder(),
            ));
        let (submitted, editing) = (self.controller.clone(), edit.focus.clone());
        // Phones have no Enter key event, only the action of their keyboard.
        let editor = editor.on_submit(move |_| {
            // That action also takes focus away. Refused text needs it back.
            if submitted.current_edit() == Some(cell) && !submitted.commit_edit() {
                editing.request_focus();
            }
        });
        let field = Focus::new(editor)
            .can_request_focus(false)
            .skip_traversal(true)
            .include_semantics(false)
            .on_focus_change(move |has_focus| {
                if !has_focus
                    && controller.current_edit() == Some(cell)
                    && !controller.is_edit_moving()
                {
                    controller.finish_edit();
                }
            });
        let mut semantics = Semantics::new(field)
            .label(&*label)
            .invalid(edit.error.is_some());
        if let Some(error) = &edit.error {
            semantics = semantics.hint(&**error);
        }
        semantics.into()
    }

    fn header(&self, index: usize) -> Widget {
        let status = self.controller.track_cell(CellIndex::new(HEADER, index));
        let column = self.column(index);
        let style = &self.style;
        let direction = self
            .sort
            .iter()
            .find(|key| key.column == index)
            .map(|key| key.direction);
        let title: Widget = Text::new(column.title.to_string())
            .style(style.header_text.clone())
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
            .into();
        let mut parts =
            vec![Expanded::new(Align::new(column.align.alignment(self.rtl), title)).into()];
        if let Some(direction) = direction {
            let icon = match direction {
                SortDirection::Ascending => ControlIcon::ChevronUp,
                SortDirection::Descending => ControlIcon::ChevronDown,
            };
            let color = style.header_text.color;
            parts.push(icon.widget(SORT_ICON, color));
        }
        let framed = self.frame(
            Padding::new(style.cell_padding, Row::new(parts)),
            style.header_background,
            status.active.then_some(style.focus),
        );
        let sortable = self.model.is_sortable(index);
        let controller = self.controller.clone();
        let mut semantics = Semantics::new(framed)
            .role(SemanticRole::ColumnHeader)
            .container(true)
            .exclude_semantics(true)
            .label(&*column.title)
            .focusable(true)
            .focused(status.focused)
            .on_focus({
                let controller = self.controller.clone();
                move || {
                    controller.set_header(Some(index));
                    controller.focus_node().request_focus();
                }
            })
            .table(SemanticTableInfo {
                sort: direction.map(|direction| match direction {
                    SortDirection::Ascending => SemanticSortDirection::Ascending,
                    SortDirection::Descending => SemanticSortDirection::Descending,
                }),
                ..SemanticTableInfo::cell(0, index)
            });
        if let Some(direction) = direction {
            let [ascending, descending] = &self.sort_labels;
            semantics = semantics.value(match direction {
                SortDirection::Ascending => &**ascending,
                SortDirection::Descending => &**descending,
            });
        }
        if sortable {
            let controller = self.controller.clone();
            semantics = semantics.on_tap(move || controller.cycle_sort(index, false));
        }
        let mut surface = GestureDetector::new(semantics)
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true);
        if sortable {
            surface = surface.on_tap(move || controller.cycle_sort(index, controller.shift()));
        }
        let surface = MouseRegion::new(surface).cursor(if sortable {
            MouseCursor::Click
        } else {
            MouseCursor::Defer
        });
        if !column.resizable {
            return surface.into();
        }
        let handle = Positioned::new(self.resize_handle(index))
            .top(0.0)
            .bottom(0.0)
            .width(HANDLE);
        let handle = if self.rtl {
            handle.left(0.0)
        } else {
            handle.right(0.0)
        };
        Stack::new([Widget::from(Positioned::fill(surface)), handle.into()]).into()
    }

    /// Drags the edge of a column. A double click gives the column back the
    /// width it asks for.
    fn resize_handle(&self, column: usize) -> Widget {
        let rtl = self.rtl;
        // Where the drag began, so that a pointer that has gone past the
        // least width has to come back before the column grows again.
        let start = Rc::new(Cell::new((0.0, 0.0)));
        let (began, controller) = (start.clone(), self.controller.clone());
        let (moving, reset) = (self.controller.clone(), self.controller.clone());
        let detector = GestureDetector::new(SizedBox::expand())
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true)
            .on_horizontal_drag_start(move |details| {
                let width = controller.column_width(column).unwrap_or_default();
                began.set((details.global_position.x, width));
            })
            .on_horizontal_drag_update(move |details| {
                let (x, width) = start.get();
                let travel = details.global_position.x - x;
                moving.set_column_width(column, width + if rtl { -travel } else { travel });
            })
            .on_double_tap(move || reset.reset_column_width(column));
        MouseRegion::new(detector)
            .cursor(MouseCursor::ResizeHorizontal)
            .into()
    }
}
