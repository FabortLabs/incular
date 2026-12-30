//! Keyboard and pointer input of a mounted grid.

use super::{
    controller::{CellIndex, CellRange, DataGridController, SelectionMode},
    geometry::Hit,
};
use incular_core::{
    KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind, SECONDARY_POINTER_BUTTON, time::Instant,
};
use incular_widgets::internal::RawPointerEvent;
use std::{cell::Cell, time::Duration};

/// How far the keyboard moves the edge of a column.
const RESIZE_STEP: f32 = 10.0;
/// Flutter `kDoubleTapTimeout`.
const DOUBLE_CLICK: Duration = Duration::from_millis(300);
/// Flutter `kTouchSlop`: a touch that travels farther scrolls.
const TOUCH_SLOP: f32 = 18.0;

pub(super) fn focus_changed(controller: &DataGridController, has_focus: bool) {
    controller.set_focused(has_focus);
    if !has_focus && controller.is_edit_moving() {
        // The editor is only being built again where its row is now.
        controller.set_shift(false);
    } else if !has_focus {
        // The user has gone elsewhere, for example with a click outside.
        controller.finish_edit();
        controller.set_header(None);
        // The key may be released elsewhere.
        controller.set_shift(false);
    } else if controller.current().is_none() && controller.header().is_none() {
        // Keyboard users need a place to start from.
        controller.activate_first();
    }
}

/// Handles a key. Returns whether the grid used it.
pub(super) fn key(controller: &DataGridController, event: &KeyboardEvent) -> bool {
    let down = event.state == KeyState::Down;
    let shift = match event.key {
        KeyboardKey::Named(NamedKey::Shift) => down,
        _ => event.modifiers.contains(Modifiers::SHIFT),
    };
    controller.set_shift(shift);
    if !down || event.is_composing {
        return false;
    }
    let jump = event
        .modifiers
        .intersects(Modifiers::CONTROL | Modifiers::META);
    let alt = event.modifiers.contains(Modifiers::ALT);
    if controller.current_edit().is_some() {
        return !jump && !alt && editing_key(controller, &event.key, shift);
    }
    if let Some(column) = controller.header() {
        return header_key(controller, column, &event.key, [shift, jump, alt]);
    }
    let Some(range) = controller.current() else {
        return first_key(controller, &event.key);
    };
    let Some(grid) = controller.grid() else {
        return false;
    };
    if alt {
        return false;
    }
    let (rows, columns) = (grid.row_count(), grid.column_count());
    if rows == 0 || columns == 0 {
        return false;
    }
    let CellIndex { row, column } = range.active;
    let page = controller.geometry().page();
    let next = match event.key {
        KeyboardKey::Named(NamedKey::ArrowUp) if row == 0 && !shift => {
            controller.set_header(Some(column));
            return true;
        }
        KeyboardKey::Named(NamedKey::ArrowUp) if jump => CellIndex::new(0, column),
        KeyboardKey::Named(NamedKey::ArrowUp) => CellIndex::new(row.saturating_sub(1), column),
        KeyboardKey::Named(NamedKey::ArrowDown) if jump => CellIndex::new(rows - 1, column),
        KeyboardKey::Named(NamedKey::ArrowDown) => CellIndex::new((row + 1).min(rows - 1), column),
        KeyboardKey::Named(NamedKey::PageUp) => CellIndex::new(row.saturating_sub(page), column),
        KeyboardKey::Named(NamedKey::PageDown) => {
            CellIndex::new((row + page).min(rows - 1), column)
        }
        KeyboardKey::Named(NamedKey::Home) => CellIndex::new(if jump { 0 } else { row }, 0),
        KeyboardKey::Named(NamedKey::End) => {
            CellIndex::new(if jump { rows - 1 } else { row }, columns - 1)
        }
        KeyboardKey::Named(arrow @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) => {
            CellIndex::new(row, beside(controller, arrow, column, columns, jump))
        }
        KeyboardKey::Named(NamedKey::Enter) => {
            return controller.open_editor(range.active, None) || grid.activate(row);
        }
        KeyboardKey::Named(NamedKey::F2) => return controller.open_editor(range.active, None),
        KeyboardKey::Character(ref text) if !jump && text != " " => {
            return controller.open_editor(range.active, Some(text));
        }
        _ => return false,
    };
    let anchor = if shift { range.anchor } else { next };
    controller.select_range(CellRange::new(anchor, next));
    true
}

/// With nothing selected, a key that moves selects the first cell.
fn first_key(controller: &DataGridController, key: &KeyboardKey) -> bool {
    let moves = matches!(
        key,
        KeyboardKey::Named(
            NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::Home
                | NamedKey::PageDown
        )
    );
    let has_rows = controller.grid().is_some_and(|grid| grid.row_count() > 0);
    if moves && has_rows {
        controller.select(CellIndex::default());
    }
    moves
}

/// The column that a horizontal arrow leads to. In a right-to-left grid the
/// next column is on the left.
fn beside(
    controller: &DataGridController,
    arrow: NamedKey,
    column: usize,
    columns: usize,
    jump: bool,
) -> usize {
    let forward = (arrow == NamedKey::ArrowRight) != controller.geometry().rtl;
    match (forward, jump) {
        (true, true) => columns - 1,
        (true, false) => (column + 1).min(columns - 1),
        (false, true) => 0,
        (false, false) => column.saturating_sub(1),
    }
}

fn editing_key(controller: &DataGridController, key: &KeyboardKey, shift: bool) -> bool {
    let Some(cell) = controller.current_edit() else {
        return false;
    };
    match key {
        KeyboardKey::Named(NamedKey::Escape) => controller.cancel_edit(),
        KeyboardKey::Named(NamedKey::Enter) => {
            if controller.commit_edit() {
                let last = controller
                    .grid()
                    .map_or(0, |grid| grid.row_count().saturating_sub(1));
                let row = if shift {
                    cell.row.saturating_sub(1)
                } else {
                    (cell.row + 1).min(last)
                };
                controller.select(CellIndex::new(row, cell.column));
            }
        }
        KeyboardKey::Named(NamedKey::Tab) => {
            if controller.commit_edit() {
                let column = if shift {
                    cell.column.saturating_sub(1)
                } else {
                    cell.column + 1
                };
                controller.select(CellIndex::new(cell.row, column));
            }
        }
        // Keys can come faster than the frame that focuses a new editor.
        KeyboardKey::Character(text) => return controller.type_ahead(text),
        _ => return false,
    }
    true
}

fn header_key(
    controller: &DataGridController,
    column: usize,
    key: &KeyboardKey,
    [shift, jump, alt]: [bool; 3],
) -> bool {
    let Some(grid) = controller.grid() else {
        return false;
    };
    let columns = grid.column_count();
    match key {
        KeyboardKey::Named(arrow @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) if alt => {
            if grid.is_resizable(column)
                && let Some(width) = controller.column_width(column)
            {
                let wider = (*arrow == NamedKey::ArrowRight) != controller.geometry().rtl;
                let step = if wider { RESIZE_STEP } else { -RESIZE_STEP };
                controller.set_column_width(column, width + step);
            }
        }
        KeyboardKey::Named(arrow @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) => {
            controller.set_header(Some(beside(controller, *arrow, column, columns, jump)));
        }
        KeyboardKey::Named(NamedKey::Home) => controller.set_header(Some(0)),
        KeyboardKey::Named(NamedKey::End) => controller.set_header(Some(columns - 1)),
        KeyboardKey::Named(NamedKey::ArrowDown) if grid.row_count() == 0 => {}
        KeyboardKey::Named(NamedKey::ArrowDown) => controller.select(CellIndex::new(0, column)),
        KeyboardKey::Named(NamedKey::Enter) => controller.cycle_sort(column, shift),
        KeyboardKey::Character(text) if text == " " => controller.cycle_sort(column, shift),
        _ => return false,
    }
    true
}

/// A press that may turn into a drag or a double click.
#[derive(Clone, Copy)]
struct Press {
    pointer: u64,
    position: Offset,
    mouse: bool,
}

#[derive(Default)]
pub(super) struct Pointer {
    press: Cell<Option<Press>>,
    last_click: Cell<Option<(Instant, CellIndex)>>,
}

impl Pointer {
    pub(super) fn down(&self, controller: &DataGridController, event: &RawPointerEvent) {
        let position = event.local_position;
        let hit = controller.geometry().hit(position, controller.scroll());
        if let Some(Hit::Header { column }) = hit {
            // From here on the grid hears of the Shift key and the arrows.
            controller.point_header(Some(column));
            controller.focus_node().request_focus();
            return;
        }
        let Some(Hit::Cell { row, column }) = hit else {
            return;
        };
        let cell = CellIndex::new(row, column);
        if controller.current_edit() == Some(cell) {
            return;
        }
        let mouse = event.kind == PointerDeviceKind::Mouse;
        let (horizontal, vertical) = controller.scroll_controllers();
        let reach = Offset::new(horizontal.max_offset(), vertical.max_offset());
        if mouse && controller.geometry().on_scrollbar(position, reach) {
            return;
        }
        if mouse && event.buttons & SECONDARY_POINTER_BUTTON != 0 {
            // A context menu acts on the selection the user clicked into.
            if !controller
                .current()
                .is_some_and(|range| range.contains(cell))
            {
                self.click(controller, cell, false, event.time);
            }
            return;
        }
        if mouse && event.buttons & PRIMARY_POINTER_BUTTON == 0 {
            return;
        }
        self.press.set(Some(Press {
            pointer: event.pointer,
            position,
            mouse,
        }));
        // A touch may still scroll, so it selects when it lifts.
        if mouse {
            self.click(controller, cell, controller.shift(), event.time);
        }
    }

    pub(super) fn moved(&self, controller: &DataGridController, event: &RawPointerEvent) {
        let Some(press) = self.press.get().filter(|it| it.pointer == event.pointer) else {
            return;
        };
        if !press.mouse {
            let travel = event.local_position - press.position;
            if travel.x.hypot(travel.y) > TOUCH_SLOP {
                self.press.set(None);
            }
            return;
        }
        let nearest = controller
            .geometry()
            .nearest_cell(event.local_position, controller.scroll());
        if let Some(range) = controller.current()
            && let Some((row, column)) = nearest
            && range.active != CellIndex::new(row, column)
            && controller.current_edit().is_none()
        {
            controller.select_range(CellRange::new(range.anchor, CellIndex::new(row, column)));
        }
    }

    pub(super) fn up(&self, controller: &DataGridController, event: &RawPointerEvent) {
        let Some(press) = self.press.take().filter(|it| it.pointer == event.pointer) else {
            return;
        };
        if press.mouse {
            return;
        }
        let hit = controller
            .geometry()
            .hit(event.local_position, controller.scroll());
        if let Some(Hit::Cell { row, column }) = hit {
            self.click(controller, CellIndex::new(row, column), false, event.time);
        }
    }

    pub(super) fn cancel(&self, event: &RawPointerEvent) {
        if self
            .press
            .get()
            .is_some_and(|press| press.pointer == event.pointer)
        {
            self.press.set(None);
        }
    }

    fn click(&self, controller: &DataGridController, cell: CellIndex, extend: bool, now: Instant) {
        let double = self
            .last_click
            .replace(Some((now, cell)))
            .is_some_and(|(before, last)| {
                last == cell && now.saturating_duration_since(before) <= DOUBLE_CLICK
            });
        controller.finish_edit();
        controller.focus_node().request_focus();
        if double {
            self.last_click.set(None);
            self.press.set(None);
            controller.select(cell);
            open(controller, cell);
            return;
        }
        match controller.current().filter(|_| extend) {
            Some(range) => controller.select_range(CellRange::new(range.anchor, cell)),
            None => controller.select(cell),
        }
    }
}

/// Edits a cell, or opens its row where the column cannot be edited.
pub(super) fn open(controller: &DataGridController, cell: CellIndex) {
    if !controller.open_editor(cell, None)
        && let Some(grid) = controller.grid()
    {
        grid.activate(cell.row);
    }
}

impl DataGridController {
    fn activate_first(&self) {
        let Some(grid) = self.grid().filter(|grid| grid.column_count() > 0) else {
            return;
        };
        // Whole rows light up, so only the user should select one.
        if grid.row_count() > 0 && grid.mode() != SelectionMode::Rows {
            self.select(CellIndex::default());
        } else {
            self.set_header(Some(0));
        }
    }
}
