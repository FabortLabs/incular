//! `DataGrid` driven through a runtime, with the input a user would give it.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_controls::data_grid::{
    CellIndex, CellRange, DataGrid, DataGridController, GridColumn, SelectionMode, SortKey,
};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset,
    PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_platform::{TextInputAction, TransferReadRequest};
use incular_runtime::Runtime;
use incular_semantics::{
    Role, SemanticAction, SemanticNode, SemanticSortDirection, SemanticTableInfo,
};
use incular_widgets::{
    Column, Directionality, EditableText, Expanded, FocusNode, SizedBox, StateSetter,
    StatefulBuilder, Text, Widget, internal::TextEditingController,
};

const VIEW: Size = Size {
    width: 400.0,
    height: 330.0,
};
/// The header and the rows of these tests.
const HEIGHT: f32 = 30.0;

#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: usize,
    name: String,
    price: u32,
}

fn items(count: usize) -> Rc<[Item]> {
    (0..count)
        .map(|index| Item {
            id: index,
            name: format!("item {index}"),
            price: (index as u32 * 7) % 10,
        })
        .collect()
}

fn columns() -> [GridColumn<Item>; 3] {
    [
        GridColumn::new("Name", |item: &Item| item.name.clone())
            .width(100.0)
            .sort_by_key(|item| item.name.clone()),
        GridColumn::new("Price", |item: &Item| item.price)
            .width(100.0)
            .number()
            .sort_by_key(|item| item.price),
        GridColumn::new("Note", |item: &Item| format!("note {}", item.price)).width(100.0),
    ]
}

fn grid(count: usize) -> DataGrid<Item> {
    DataGrid::new(items(count), columns())
        .row_height(HEIGHT)
        .header_height(HEIGHT)
}

struct Rig {
    runtime: Runtime,
    start: Instant,
    millis: u64,
    grid: DataGridController,
}

impl Rig {
    fn new<T: 'static>(grid: DataGrid<T>) -> Self {
        Self::with(grid, |grid| grid)
    }

    fn with<T: 'static>(grid: DataGrid<T>, wrap: impl FnOnce(Widget) -> Widget) -> Self {
        let controller = DataGridController::new();
        let widget = wrap(grid.controller(controller.clone()).into());
        Self::mount(widget, controller)
    }

    fn mount(widget: Widget, grid: DataGridController) -> Self {
        let widget = Directionality::new(TextDirection::Ltr, widget);
        let mut runtime = Runtime::new(widget.into()).unwrap();
        runtime.set_text_target_platform(TargetPlatform::Linux);
        let mut rig = Self {
            runtime,
            start: Instant::now(),
            millis: 0,
            grid,
        };
        rig.frame();
        rig
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.millis)
    }

    fn wait(&mut self, millis: u64) {
        self.millis += millis;
        self.frame();
    }

    fn frame(&mut self) {
        // A focus request is granted in one frame and reported in the next.
        for _ in 0..3 {
            self.one_frame();
        }
    }

    fn one_frame(&mut self) {
        self.millis += 16;
        let now = self.now();
        self.runtime
            .run_frame_at(Constraints::tight(VIEW), now)
            .unwrap();
    }

    fn chord(&mut self, key: KeyboardKey, code: Code, modifiers: Modifiers) {
        let mut down = KeyboardEvent::key_down(key.clone(), code);
        down.modifiers = modifiers;
        let mut up = KeyboardEvent::key_up(key, code);
        up.modifiers = modifiers;
        for event in [down, up] {
            let now = self.now();
            self.runtime.handle_input_at(InputEvent::Key(event), now);
        }
        self.frame();
    }

    fn press(&mut self, key: NamedKey) {
        self.press_with(key, Modifiers::empty());
    }

    fn press_with(&mut self, key: NamedKey, modifiers: Modifiers) {
        let code = match key {
            NamedKey::ArrowUp => Code::ArrowUp,
            NamedKey::ArrowDown => Code::ArrowDown,
            NamedKey::ArrowLeft => Code::ArrowLeft,
            NamedKey::ArrowRight => Code::ArrowRight,
            NamedKey::Home => Code::Home,
            NamedKey::End => Code::End,
            NamedKey::PageDown => Code::PageDown,
            NamedKey::PageUp => Code::PageUp,
            NamedKey::Enter => Code::Enter,
            NamedKey::Escape => Code::Escape,
            NamedKey::Tab => Code::Tab,
            NamedKey::F2 => Code::F2,
            other => panic!("no code for {other:?}"),
        };
        self.chord(KeyboardKey::Named(key), code, modifiers);
    }

    fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            let key = KeyboardKey::Character(character.to_string());
            let now = self.now();
            let event = KeyboardEvent::key_down(key.clone(), Code::KeyX);
            self.runtime.handle_input_at(InputEvent::Key(event), now);
            // Hosts drop the text of a key press that the app has used.
            if !self.runtime.key_press_handled() {
                let text = InputEvent::Text(character.to_string());
                self.runtime.handle_input_at(text, now);
            }
            let event = KeyboardEvent::key_up(key, Code::KeyX);
            self.runtime.handle_input_at(InputEvent::Key(event), now);
        }
        self.frame();
    }

    fn pointer(&mut self, kind: PointerDeviceKind, phase: PointerPhase, position: (f32, f32)) {
        let held = matches!(phase, PointerPhase::Down | PointerPhase::Move);
        let now = self.now();
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind,
                phase,
                position: Offset::new(position.0, position.1),
                buttons: if held { PRIMARY_POINTER_BUTTON } else { 0 },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            },
            now,
        );
    }

    fn click(&mut self, position: (f32, f32)) {
        self.pointer(PointerDeviceKind::Mouse, PointerPhase::Down, position);
        self.pointer(PointerDeviceKind::Mouse, PointerPhase::Up, position);
        self.frame();
    }

    /// The middle of a cell of an unscrolled grid.
    fn at(row: usize, column: usize) -> (f32, f32) {
        (
            column as f32 * 100.0 + 50.0,
            HEIGHT + row as f32 * HEIGHT + 15.0,
        )
    }

    fn active(&self) -> (usize, usize) {
        let active = self.grid.selection().expect("a selection").active;
        (active.row, active.column)
    }

    fn clipboard(&mut self) -> String {
        self.runtime
            .read_clipboard(TransferReadRequest::all())
            .unwrap()
            .plain_text_value()
            .unwrap()
            .unwrap()
            .to_string()
    }

    fn nodes(&mut self, role: Role) -> Vec<SemanticNode> {
        self.runtime.tree_mut().update_semantics();
        self.runtime
            .tree()
            .semantics()
            .iter()
            .filter(|(_, node)| node.role == role)
            .map(|(_, node)| node.clone())
            .collect()
    }

    fn cell(&mut self, label: &str) -> Option<SemanticNode> {
        self.nodes(Role::Cell)
            .into_iter()
            .find(|node| node.label.as_deref() == Some(label))
    }

    fn first_name(&mut self) -> String {
        self.grid.select(CellIndex::new(0, 0));
        self.grid.copy_text().unwrap()
    }
}

fn range(anchor: (usize, usize), active: (usize, usize)) -> CellRange {
    CellRange::new(
        CellIndex::new(anchor.0, anchor.1),
        CellIndex::new(active.0, active.1),
    )
}

#[test]
fn only_the_cells_near_the_viewport_are_built() {
    let built = Rc::new(Cell::new(0));
    let counter = built.clone();
    let grid = DataGrid::from_fn(
        1_000_000,
        |row| row,
        (0..200).map(|column| {
            let counter = counter.clone();
            GridColumn::new(format!("c{column}"), move |row: &usize| {
                counter.set(counter.get() + 1);
                format!("{row}/{column}")
            })
            .width(100.0)
        }),
    )
    .row_height(HEIGHT);
    let mut rig = Rig::new(grid);
    assert!(built.get() < 400, "{} cells were built", built.get());

    built.set(0);
    rig.grid.select(CellIndex::new(500_000, 100));
    rig.frame();
    assert!(built.get() < 800, "{} cells were built", built.get());
    assert!(rig.cell("c100: 500000/100").is_some());
}

#[test]
fn a_new_selection_rebuilds_only_the_cells_it_changes() {
    let built = Rc::new(RefCell::new(Vec::new()));
    let log = built.clone();
    let grid = DataGrid::new(
        items(1000),
        [GridColumn::new("Name", move |item: &Item| {
            log.borrow_mut().push(item.name.clone());
            item.name.clone()
        })],
    )
    .row_height(HEIGHT);
    let mut rig = Rig::new(grid);
    rig.grid.select(CellIndex::new(2, 0));
    rig.frame();
    built.borrow_mut().clear();
    rig.grid.select(CellIndex::new(5, 0));
    rig.frame();
    let mut rebuilt = built.take();
    rebuilt.sort();
    assert_eq!(rebuilt, ["item 2", "item 5"]);
}

#[test]
fn clicks_and_drags_select_cells() {
    let selections = Rc::new(RefCell::new(Vec::new()));
    let log = selections.clone();
    let mut rig = Rig::new(grid(100).on_selection_change(move |range| {
        log.borrow_mut().push(range);
    }));
    rig.click(Rig::at(1, 1));
    assert_eq!(rig.grid.selection(), Some(range((1, 1), (1, 1))));
    assert!(rig.grid.focus_node().has_focus());
    assert_eq!(selections.take(), [Some(range((1, 1), (1, 1)))]);

    let mouse = PointerDeviceKind::Mouse;
    rig.wait(500);
    rig.pointer(mouse, PointerPhase::Down, Rig::at(2, 0));
    rig.pointer(mouse, PointerPhase::Move, Rig::at(4, 1));
    // Past the last column still selects the last column.
    rig.pointer(mouse, PointerPhase::Move, (390.0, Rig::at(5, 0).1));
    rig.pointer(mouse, PointerPhase::Up, (390.0, Rig::at(5, 0).1));
    rig.frame();
    assert_eq!(rig.grid.selection(), Some(range((2, 0), (5, 2))));
    // Moving without the button changes nothing.
    rig.pointer(mouse, PointerPhase::Move, Rig::at(0, 0));
    assert_eq!(rig.grid.selection(), Some(range((2, 0), (5, 2))));

    let shift = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Shift), Code::ShiftLeft);
    let now = rig.now();
    rig.runtime.handle_input_at(InputEvent::Key(shift), now);
    rig.click(Rig::at(3, 1));
    assert_eq!(rig.grid.selection(), Some(range((2, 0), (3, 1))));
}

#[test]
fn a_scrollbar_drag_scrolls_without_selecting() {
    let columns = (0..20)
        .map(|column| GridColumn::new(format!("c{column}"), |row: &usize| *row).width(100.0));
    let mut rig = Rig::new(DataGrid::from_fn(100, |row| row, columns).row_height(HEIGHT));
    // Scrolling shows the bar.
    rig.grid.scroll_controllers().1.jump_to(1.0);
    rig.frame();
    rig.wait(400);
    let mouse = PointerDeviceKind::Mouse;
    for (phase, y) in [
        (PointerPhase::Down, 40.0),
        (PointerPhase::Move, 80.0),
        (PointerPhase::Move, 120.0),
        (PointerPhase::Up, 120.0),
    ] {
        rig.pointer(mouse, phase, (397.0, y));
        rig.frame();
    }
    let offset = rig.grid.scroll_controllers().1.offset();
    assert!(offset > 300.0, "{offset}");
    assert_eq!(rig.grid.selection(), None);
}

#[test]
fn a_finger_scrolls_and_a_tap_selects() {
    let mut rig = Rig::new(grid(100));
    let touch = PointerDeviceKind::Touch;
    rig.pointer(touch, PointerPhase::Down, Rig::at(6, 0));
    for step in 1..=10 {
        rig.millis += 16;
        let (x, y) = Rig::at(6, 0);
        rig.pointer(touch, PointerPhase::Move, (x, y - step as f32 * 10.0));
    }
    rig.frame();
    assert_eq!(rig.grid.selection(), None);
    assert!(rig.grid.scroll_controllers().1.offset() > 50.0);
    rig.pointer(touch, PointerPhase::Up, Rig::at(3, 0));
    rig.wait(3000);

    rig.grid.scroll_controllers().1.jump_to(0.0);
    rig.frame();
    rig.pointer(touch, PointerPhase::Down, Rig::at(2, 1));
    assert_eq!(rig.grid.selection(), None);
    rig.pointer(touch, PointerPhase::Up, Rig::at(2, 1));
    rig.frame();
    assert_eq!(rig.active(), (2, 1));
}

#[test]
fn the_keyboard_moves_and_extends_the_selection() {
    let mut rig = Rig::new(grid(100).autofocus(true));
    let (shift, control) = (Modifiers::SHIFT, Modifiers::CONTROL);
    assert_eq!(rig.active(), (0, 0), "focus gives the keyboard a cell");
    for (key, modifiers, active) in [
        (NamedKey::ArrowDown, Modifiers::empty(), (1, 0)),
        (NamedKey::ArrowRight, Modifiers::empty(), (1, 1)),
        (NamedKey::End, Modifiers::empty(), (1, 2)),
        (NamedKey::ArrowRight, Modifiers::empty(), (1, 2)),
        (NamedKey::Home, Modifiers::empty(), (1, 0)),
        // The viewport shows ten rows below the header.
        (NamedKey::PageDown, Modifiers::empty(), (11, 0)),
        (NamedKey::PageUp, Modifiers::empty(), (1, 0)),
        (NamedKey::End, control, (99, 2)),
        (NamedKey::ArrowDown, Modifiers::empty(), (99, 2)),
        (NamedKey::ArrowUp, control, (0, 2)),
        (NamedKey::ArrowLeft, Modifiers::META, (0, 0)),
    ] {
        rig.press_with(key, modifiers);
        assert_eq!(rig.active(), active, "after {key:?}");
    }
    rig.press_with(NamedKey::ArrowDown, shift);
    rig.press_with(NamedKey::ArrowRight, shift);
    assert_eq!(rig.grid.selection(), Some(range((0, 0), (1, 1))));
    rig.press_with(NamedKey::End, shift | control);
    assert_eq!(rig.grid.selection(), Some(range((0, 0), (99, 2))));
    // The last row is in view, whole.
    assert_eq!(rig.grid.scroll_controllers().1.offset(), 90.0 * HEIGHT);
}

#[test]
fn a_right_to_left_grid_mirrors_columns_and_arrows() {
    let mut rig = Rig::with(grid(10).autofocus(true), |grid| {
        Directionality::new(TextDirection::Rtl, grid).into()
    });
    rig.press(NamedKey::ArrowLeft);
    assert_eq!(rig.active(), (0, 1));
    rig.click((390.0, Rig::at(2, 0).1));
    assert_eq!(rig.active(), (2, 0));
    let name = rig.cell("Name: item 2").unwrap();
    assert_eq!(name.bounds.origin.x, 300.0);
}

#[test]
fn copy_puts_the_selected_cells_on_the_clipboard() {
    let rows: Rc<[Item]> = Rc::from([
        Item {
            id: 0,
            name: "plain".into(),
            price: 1,
        },
        Item {
            id: 1,
            name: "a \"quoted\"\ttab".into(),
            price: 2,
        },
    ]);
    let mut rig = Rig::new(DataGrid::new(rows, columns()).autofocus(true));
    rig.press_with(NamedKey::ArrowRight, Modifiers::SHIFT);
    rig.press_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    let c = KeyboardKey::Character("c".into());
    rig.chord(c.clone(), Code::KeyC, Modifiers::CONTROL);
    assert_eq!(rig.clipboard(), "plain\t1\n\"a \"\"quoted\"\"\ttab\"\t2");

    let a = KeyboardKey::Character("a".into());
    rig.chord(a, Code::KeyA, Modifiers::CONTROL);
    rig.chord(c, Code::KeyC, Modifiers::CONTROL);
    assert_eq!(
        rig.clipboard(),
        "plain\t1\tnote 1\n\"a \"\"quoted\"\"\ttab\"\t2\tnote 2"
    );
}

#[test]
fn whole_rows_select_and_copy_in_row_mode() {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let log = opened.clone();
    let mut rig = Rig::new(
        grid(10)
            .selection_mode(SelectionMode::Rows)
            .on_activate(move |index, item| log.borrow_mut().push((index, item.price))),
    );
    rig.click(Rig::at(1, 1));
    rig.press_with(NamedKey::ArrowDown, Modifiers::SHIFT);
    assert_eq!(rig.grid.selected_source_rows(), [1, 2]);
    assert_eq!(
        rig.grid.copy_text().unwrap(),
        "item 1\t7\tnote 7\nitem 2\t4\tnote 4"
    );
    assert!(rig.cell("Note: note 7").unwrap().state.selected);
    rig.press(NamedKey::Enter);
    assert_eq!(opened.take(), [(2, 4)]);
}

#[test]
fn a_header_click_sorts_and_keeps_the_selected_row() {
    let sorts = Rc::new(RefCell::new(Vec::new()));
    let log = sorts.clone();
    let mut rig = Rig::new(grid(10).on_sort_change(move |sort| {
        log.borrow_mut().push(sort.to_vec());
    }));
    rig.grid.select(CellIndex::new(3, 1));
    let header = (150.0, 15.0);
    rig.click(header);
    assert_eq!(rig.grid.sort(), [SortKey::ascending(1)]);
    // Prices are 0 7 4 1 8 5 2 9 6 3: "item 3" costs 1 and comes second.
    assert_eq!(rig.active(), (1, 1));
    assert_eq!(rig.grid.source_row(1), Some(3));
    rig.wait(500);
    rig.click(header);
    assert_eq!(rig.grid.sort(), [SortKey::descending(1)]);
    assert_eq!(rig.active(), (8, 1));
    assert_eq!(rig.first_name(), "item 7");
    let price = rig.nodes(Role::ColumnHeader).remove(1);
    assert_eq!(price.label.as_deref(), Some("Price"));
    assert_eq!(price.value.as_deref(), Some("sorted descending"));
    rig.wait(500);
    rig.click(header);
    assert_eq!(rig.grid.sort(), []);
    assert_eq!(rig.first_name(), "item 0");
    assert_eq!(sorts.borrow().len(), 3);

    // The last column cannot be sorted.
    rig.click((250.0, 15.0));
    assert_eq!(rig.grid.sort(), []);
}

#[test]
fn equal_rows_fall_back_to_the_next_sort_column() {
    let rows: Rc<[Item]> = [("b", 1), ("a", 2), ("a", 1)]
        .map(|(name, price)| Item {
            id: 0,
            name: name.into(),
            price,
        })
        .into();
    let mut rig = Rig::new(DataGrid::new(rows, columns()));
    rig.grid
        .set_sort([SortKey::ascending(0), SortKey::descending(1)]);
    rig.frame();
    let order: Vec<_> = (0..3)
        .map(|row| rig.grid.source_row(row).unwrap())
        .collect();
    assert_eq!(order, [1, 2, 0]);
}

#[test]
fn the_keyboard_reaches_the_header() {
    let mut rig = Rig::new(grid(10).autofocus(true));
    rig.press(NamedKey::ArrowUp);
    rig.press(NamedKey::ArrowRight);
    let price = rig.nodes(Role::ColumnHeader).remove(1);
    assert!(price.state.focused);
    rig.press(NamedKey::Enter);
    assert_eq!(rig.grid.sort(), [SortKey::ascending(1)]);
    rig.press(NamedKey::ArrowUp);
    rig.press_with(NamedKey::ArrowRight, Modifiers::ALT);
    assert_eq!(rig.grid.column_width(1), Some(110.0));
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.active(), (0, 1));
}

#[test]
fn dragging_a_header_edge_resizes_the_column() {
    let mut rig = Rig::new(grid(10));
    let mouse = PointerDeviceKind::Mouse;
    rig.pointer(mouse, PointerPhase::Down, (96.0, 15.0));
    for x in [110.0, 130.0, 146.0] {
        rig.pointer(mouse, PointerPhase::Move, (x, 15.0));
        rig.frame();
    }
    let width = rig.grid.column_width(0).unwrap();
    assert!((130.0..=150.0).contains(&width), "{width}");
    // A long way left stops at the least width.
    rig.pointer(mouse, PointerPhase::Move, (-300.0, 15.0));
    rig.pointer(mouse, PointerPhase::Up, (-300.0, 15.0));
    rig.frame();
    assert_eq!(rig.grid.column_width(0), Some(48.0));
    assert_eq!(rig.grid.sort(), [], "a resize is not a click");
    let price = rig.cell("Price: 0").unwrap();
    assert_eq!(price.bounds.origin.x, 48.0);

    rig.wait(500);
    for _ in 0..2 {
        rig.pointer(mouse, PointerPhase::Down, (44.0, 15.0));
        rig.pointer(mouse, PointerPhase::Up, (44.0, 15.0));
        rig.millis += 60;
    }
    rig.wait(500);
    assert_eq!(rig.grid.column_width(0), Some(100.0));
}

#[test]
fn flexible_columns_share_the_free_width() {
    let column =
        |title: &str| GridColumn::new(title.to_owned(), |item: &Item| item.price).width(50.0);
    let mut rig = Rig::new(DataGrid::new(
        items(3),
        [
            column("fixed"),
            column("one").flex(1.0),
            column("three").flex(3.0),
            column("capped").flex(10.0).max_width(90.0),
        ],
    ));
    let widths = |rig: &Rig| -> Vec<f32> {
        (0..4)
            .map(|column| rig.grid.column_width(column).unwrap())
            .collect()
    };
    // 400 - 50 - 90 leaves 260: 50 each, and 160 shared 1 to 3.
    let expected = [50.0, 90.0, 170.0, 90.0];
    for (width, expected) in std::iter::zip(widths(&rig), expected) {
        assert!((width - expected).abs() < 0.01, "{width} is not {expected}");
    }
    rig.grid.set_column_width(2, 60.0);
    rig.frame();
    assert_eq!(widths(&rig), [50.0, 200.0, 60.0, 90.0]);
}

#[test]
fn frozen_columns_stay_and_reveals_keep_clear_of_them() {
    let columns = (0..20).map(|column| {
        GridColumn::new(format!("c{column}"), move |row: &usize| {
            format!("{row}/{column}")
        })
        .width(100.0)
    });
    let grid = DataGrid::from_fn(50, |row| row, columns)
        .row_height(HEIGHT)
        .header_height(HEIGHT)
        .frozen_columns(1);
    let mut rig = Rig::new(grid);
    rig.grid.select(CellIndex::new(0, 10));
    rig.frame();
    assert_eq!(rig.cell("c10: 0/10").unwrap().bounds.origin.x, 300.0);
    assert_eq!(rig.cell("c0: 0/0").unwrap().bounds.origin.x, 0.0);
    rig.grid.select(CellIndex::new(0, 5));
    rig.frame();
    assert_eq!(rig.cell("c5: 0/5").unwrap().bounds.origin.x, 100.0);
    rig.click((50.0, Rig::at(1, 0).1));
    assert_eq!(rig.active(), (1, 0));
    rig.click((150.0, Rig::at(1, 0).1));
    assert_eq!(rig.active(), (1, 5));
}

/// A grid whose application stores what the user types.
fn editable() -> (Rig, Rc<RefCell<Rc<[Item]>>>) {
    let rows = Rc::new(RefCell::new(items(5)));
    let controller = DataGridController::new();
    let (store, shared) = (rows.clone(), controller.clone());
    let widget = StatefulBuilder::new(move |_, setter: StateSetter| {
        let store = store.clone();
        let rows = store.borrow().clone();
        let edit = move |index: usize, change: &dyn Fn(&mut Item)| {
            setter.set_state(|| {
                let mut rows = store.borrow().to_vec();
                change(&mut rows[index]);
                *store.borrow_mut() = rows.into();
            });
        };
        let rename = edit.clone();
        DataGrid::new(
            rows,
            [
                GridColumn::new("Name", |item: &Item| item.name.clone())
                    .width(100.0)
                    .on_edit(move |index, _, text| {
                        rename(index, &|item| item.name = text.to_owned());
                        Ok(())
                    }),
                GridColumn::new("Price", |item: &Item| item.price)
                    .width(100.0)
                    .sort_by_key(|item| item.price)
                    .on_edit(move |index, _, text| {
                        let price = text.parse().map_err(|_| "Enter a number".to_owned())?;
                        edit(index, &|item| item.price = price);
                        Ok(())
                    }),
                GridColumn::new("Note", |item: &Item| item.price).width(100.0),
            ],
        )
        .row_key(|item| item.id)
        .row_height(HEIGHT)
        .header_height(HEIGHT)
        .autofocus(true)
        .controller(shared.clone())
        .into()
    });
    (Rig::mount(widget.into(), controller), rows)
}

#[test]
fn enter_edits_and_enter_keeps_the_text() {
    let (mut rig, rows) = editable();
    rig.press(NamedKey::Enter);
    assert_eq!(rig.grid.editing(), Some(CellIndex::new(0, 0)));
    rig.type_text("!");
    // Arrow keys belong to the editor while it is open.
    rig.press(NamedKey::ArrowLeft);
    rig.type_text("?");
    rig.press(NamedKey::Enter);
    assert_eq!(rig.grid.editing(), None);
    assert_eq!(rows.borrow()[0].name, "item 0?!");
    assert_eq!(rig.active(), (1, 0));
    assert!(rig.cell("Name: item 0?!").is_some());
    // The keyboard is back in the grid.
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.active(), (2, 0));
}

#[test]
fn typing_replaces_and_escape_discards() {
    let (mut rig, rows) = editable();
    // Slowly, so that the editor gains focus after the first letter.
    for letter in ["n", "e", "w"] {
        rig.type_text(letter);
    }
    rig.press(NamedKey::Tab);
    assert_eq!(rows.borrow()[0].name, "new");
    assert_eq!(rig.active(), (0, 1));
    rig.type_text("99");
    rig.press(NamedKey::Escape);
    assert_eq!(rig.grid.editing(), None);
    assert_eq!(rows.borrow()[0].price, 0);
    // A column without `on_edit` has no editor.
    rig.press(NamedKey::ArrowRight);
    rig.type_text("5");
    rig.press(NamedKey::F2);
    assert_eq!(rig.grid.editing(), None);
}

#[test]
fn refused_text_keeps_the_editor_open_with_the_reason() {
    let (mut rig, rows) = editable();
    rig.press(NamedKey::ArrowRight);
    rig.type_text("x");
    rig.press(NamedKey::Enter);
    assert_eq!(rig.grid.editing(), Some(CellIndex::new(0, 1)));
    let alerts = |rig: &mut Rig| {
        rig.runtime.tree_mut().update_semantics();
        let tree = rig.runtime.tree().semantics();
        tree.iter()
            .any(|(_, node)| node.label.as_deref() == Some("Enter a number"))
    };
    assert!(alerts(&mut rig));
    // Leaving the cell gives up on text the column will not take.
    rig.click(Rig::at(3, 0));
    assert_eq!(rig.grid.editing(), None);
    assert_eq!(rig.active(), (3, 0));
    assert_eq!(rows.borrow()[0].price, 0);
    assert!(!alerts(&mut rig));
}

#[test]
fn a_double_click_edits_and_a_click_elsewhere_keeps_the_text() {
    let (mut rig, rows) = editable();
    let mouse = PointerDeviceKind::Mouse;
    for _ in 0..2 {
        rig.pointer(mouse, PointerPhase::Down, Rig::at(2, 0));
        rig.pointer(mouse, PointerPhase::Up, Rig::at(2, 0));
        rig.millis += 60;
    }
    rig.frame();
    assert_eq!(rig.grid.editing(), Some(CellIndex::new(2, 0)));
    rig.type_text("z");
    // A click inside the editor moves its caret.
    rig.click((20.0, Rig::at(2, 0).1));
    assert_eq!(rig.grid.editing(), Some(CellIndex::new(2, 0)));
    rig.click(Rig::at(4, 1));
    assert_eq!(rig.grid.editing(), None);
    assert_eq!(rows.borrow()[2].name, "item 2z");
    assert_eq!(rig.active(), (4, 1));
}

#[test]
fn edits_reach_the_row_behind_a_sorted_cell() {
    let (mut rig, rows) = editable();
    rig.grid.set_sort([SortKey::descending(1)]);
    rig.frame();
    rig.grid.select(CellIndex::new(0, 0));
    rig.type_text("top");
    rig.press(NamedKey::Enter);
    // Prices are 0 7 4 1 8.
    assert_eq!(rows.borrow()[4].name, "top");
}

#[test]
fn fewer_rows_pull_the_selection_back() {
    let count = Rc::new(Cell::new(50));
    let controller = DataGridController::new();
    let (shown, shared) = (count.clone(), controller.clone());
    let setter = Rc::new(RefCell::new(None));
    let slot = setter.clone();
    let widget = StatefulBuilder::new(move |_, set: StateSetter| {
        slot.replace(Some(set));
        grid(shown.get())
            .empty(Text::new("Nothing here"))
            .controller(shared.clone())
            .into()
    });
    let mut rig = Rig::mount(widget.into(), controller);
    rig.grid.select(CellIndex::new(40, 1));
    let set = |rig: &mut Rig, rows| {
        let setter = setter.borrow().clone().unwrap();
        assert!(setter.set_state(|| count.set(rows)));
        rig.frame();
    };
    set(&mut rig, 5);
    assert_eq!(rig.active(), (4, 1));
    assert!(rig.cell("Name: item 4").is_some());
    set(&mut rig, 0);
    assert_eq!(rig.grid.selection(), None);
    assert_eq!(rig.grid.copy_text(), None);
    rig.press(NamedKey::ArrowDown);
    set(&mut rig, 5);
    assert!(rig.cell("Name: item 4").is_some());
}

#[test]
fn rebuilding_with_the_same_rows_does_not_sort_again() {
    let compared = Rc::new(Cell::new(0));
    let rows = items(1000);
    let controller = DataGridController::new();
    let setter = Rc::new(RefCell::new(None));
    let (counter, slot, shared) = (compared.clone(), setter.clone(), controller.clone());
    let widget = StatefulBuilder::new(move |_, set: StateSetter| {
        slot.replace(Some(set));
        let counter = counter.clone();
        let column = GridColumn::new("Price", |item: &Item| item.price).sort_by(move |a, b| {
            counter.set(counter.get() + 1);
            a.price.cmp(&b.price)
        });
        DataGrid::new(rows.clone(), [column])
            .controller(shared.clone())
            .into()
    });
    let mut rig = Rig::mount(widget.into(), controller);
    rig.grid.set_sort([SortKey::ascending(0)]);
    rig.frame();
    assert!(compared.replace(0) > 0);
    let setter = setter.borrow().clone().unwrap();
    assert!(setter.set_state(|| {}));
    rig.frame();
    assert_eq!(compared.get(), 0);
}

#[test]
fn screen_readers_get_a_table_whose_cells_they_can_select_and_open() {
    let mut rig = Rig::new(grid(10).semantic_label("Stock"));
    let table = rig.nodes(Role::Table).remove(0);
    assert_eq!(table.label.as_deref(), Some("Stock"));
    assert_eq!(rig.nodes(Role::ColumnHeader).len(), 3);
    let find = |rig: &mut Rig, label: &str| {
        rig.runtime.tree_mut().update_semantics();
        let tree = rig.runtime.tree().semantics();
        tree.iter()
            .find(|(_, node)| node.label.as_deref() == Some(label))
            .map(|(id, _)| id)
            .unwrap()
    };
    let cell = find(&mut rig, "Price: 4");
    assert!(
        rig.runtime
            .dispatch_semantic_action(cell, SemanticAction::Activate)
    );
    rig.frame();
    assert_eq!(rig.active(), (2, 1));
    let cell = rig.cell("Price: 4").unwrap();
    assert!(cell.state.selected && cell.state.focused);
    let header = find(&mut rig, "Price");
    assert!(
        rig.runtime
            .dispatch_semantic_action(header, SemanticAction::Activate)
    );
    rig.frame();
    assert_eq!(rig.grid.sort(), [SortKey::ascending(1)]);
}

/// Edits the application was told of: the row's name, and the new text.
type Edits = Rc<RefCell<Vec<(String, String)>>>;
type Change = Rc<dyn Fn(&mut dyn FnMut(&mut Vec<Item>))>;

/// A grid of items by name, whose application changes them on its own, and a
/// text field below it.
struct Changing {
    rig: Rig,
    edits: Edits,
    selections: Rc<Cell<usize>>,
    change: Change,
    search: FocusNode,
}

fn changing(count: usize) -> Changing {
    let rows = Rc::new(RefCell::new(items(count)));
    let edits = Edits::default();
    let selections = Rc::new(Cell::new(0));
    let controller = DataGridController::new();
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let search = FocusNode::new();
    let change: Change = {
        let (rows, setter) = (rows.clone(), setter.clone());
        Rc::new(move |change| {
            let mut changed = rows.borrow().to_vec();
            change(&mut changed);
            *rows.borrow_mut() = changed.into();
            assert!(setter.borrow().as_ref().unwrap().set_state(|| {}));
        })
    };
    let (told, counted, shared, node) = (
        edits.clone(),
        selections.clone(),
        controller.clone(),
        search.clone(),
    );
    let widget = StatefulBuilder::new(move |_, set: StateSetter| {
        setter.replace(Some(set));
        let edit = |edits: &Edits| {
            let edits = edits.clone();
            move |_: usize, item: &Item, text: &str| {
                if text == "no" {
                    return Err("Refused".to_owned());
                }
                edits
                    .borrow_mut()
                    .push((item.name.clone(), text.to_owned()));
                Ok(())
            }
        };
        let columns = [
            GridColumn::new("Name", |item: &Item| item.name.clone()).width(100.0),
            GridColumn::new("Price", |item: &Item| item.price)
                .width(100.0)
                .sort_by_key(|item| item.price)
                .on_edit(edit(&told)),
            GridColumn::new("Note", |item: &Item| item.price)
                .width(100.0)
                .on_edit(edit(&told)),
        ];
        let counted = counted.clone();
        let grid = DataGrid::new(rows.borrow().clone(), columns)
            .row_key(|item| item.id)
            .row_height(HEIGHT)
            .header_height(HEIGHT)
            .autofocus(true)
            .on_selection_change(move |_| counted.set(counted.get() + 1))
            .controller(shared.clone());
        let field = EditableText::new(TextEditingController::new()).focus_node(node.clone());
        Column::new([
            Widget::from(Expanded::new(grid)),
            SizedBox::new().height(40.0).child(field).into(),
        ])
        .into()
    });
    Changing {
        rig: Rig::mount(widget.into(), controller),
        edits,
        selections,
        change,
        search,
    }
}

fn newcomer() -> Item {
    Item {
        id: 1000,
        name: "new".into(),
        price: 100,
    }
}

impl Changing {
    fn change(&mut self, change: impl Fn(&mut Vec<Item>)) {
        (self.change)(&mut |rows: &mut Vec<Item>| change(rows));
        self.rig.frame();
    }

    fn edits(&self) -> Vec<(String, String)> {
        self.edits.take()
    }
}

fn edit(name: &str, text: &str) -> (String, String) {
    (name.to_owned(), text.to_owned())
}

#[test]
fn an_open_editor_stays_with_its_row() {
    let mut app = changing(5);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("4");
    app.change(|rows| rows.insert(0, newcomer()));
    assert_eq!(app.rig.grid.editing(), Some(CellIndex::new(3, 1)));
    assert_eq!(app.rig.active(), (3, 1));
    app.rig.type_text("2");
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("item 2", "42")]);
    // The keyboard goes on from the row as it is shown now.
    assert_eq!(app.rig.active(), (4, 1));

    // Without its row there is nothing to edit.
    app.rig.type_text("9");
    app.change(|rows| rows.retain(|item| item.name != "item 3"));
    assert_eq!(app.rig.grid.editing(), None);
    app.rig.press(NamedKey::Enter);
    app.rig.press(NamedKey::Escape);
    assert_eq!(app.edits(), []);
}

#[test]
#[should_panic(expected = "the column \"Price\" has on_edit, so the grid needs a row_key")]
fn a_grid_that_edits_asks_for_a_row_key() {
    let [name, price, _] = columns();
    let columns = [name, price.on_edit(|_, _, _| Ok(()))];
    let _ = Widget::from(DataGrid::new(items(3), columns));
}

#[test]
fn text_the_user_did_not_change_is_not_saved_over_a_newer_value() {
    let mut app = changing(5);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.press(NamedKey::F2);
    app.change(|rows| rows[2].price = 77);
    assert!(app.rig.grid.editing().is_some());
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), []);
    assert!(app.rig.cell("Price: 77").is_some());
}

#[test]
fn the_keyboard_stays_in_a_row_that_an_edit_moves() {
    let mut app = changing(5);
    app.rig.grid.set_sort([SortKey::ascending(1)]);
    app.rig.frame();
    // Prices are 0 7 4 1 8, so item 3 is second.
    app.rig.grid.select(CellIndex::new(1, 1));
    app.rig.type_text("9");
    app.rig.press(NamedKey::Tab);
    assert_eq!(app.edits(), [edit("item 3", "9")]);
    app.change(|rows| rows[3].price = 9);
    assert_eq!(app.rig.active(), (4, 2));
    app.rig.type_text("n");
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("item 3", "n")]);
}

#[test]
fn a_selection_follows_its_rows_and_reports_what_it_loses() {
    let mut app = changing(6);
    let selected = |app: &Changing| app.rig.grid.selected_source_rows();
    app.rig
        .grid
        .select_range(CellRange::new(CellIndex::new(3, 0), CellIndex::new(1, 0)));
    app.rig.frame();
    app.selections.set(0);
    app.change(|rows| rows.insert(0, newcomer()));
    assert_eq!(selected(&app), [2, 3, 4]);
    assert_eq!(app.selections.replace(0), 1);
    // A row in between was not selected by the user.
    app.change(|rows| {
        rows.insert(
            3,
            Item {
                id: 1001,
                name: "between".into(),
                price: 1,
            },
        )
    });
    assert_eq!(selected(&app), [2]);
    assert_eq!(app.selections.replace(0), 1);
    app.change(|rows| rows.push(newcomer()));
    assert_eq!(app.selections.get(), 0);
    app.change(Vec::clear);
    assert_eq!(app.rig.grid.selection(), None);
    assert_eq!(app.selections.get(), 1);
}

#[test]
fn focus_that_leaves_an_editor_stays_where_it_went() {
    let mut app = changing(5);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("3");
    app.search.request_focus();
    app.rig.frame();
    app.rig.frame();
    assert_eq!(app.edits(), [edit("item 2", "3")]);
    assert_eq!(app.rig.grid.editing(), None);
    assert!(app.search.has_focus());
    app.rig.type_text("5");
    assert_eq!(app.rig.grid.editing(), None);
    assert!(app.search.has_focus());
}

#[test]
fn the_action_of_a_phone_keyboard_keeps_refused_text() {
    let mut app = changing(5);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("n");
    app.rig.type_text("o");
    let done = |rig: &mut Rig| {
        rig.runtime.handle_text_input_action(TextInputAction::Done);
        rig.frame();
    };
    done(&mut app.rig);
    assert_eq!(app.rig.grid.editing(), Some(CellIndex::new(2, 1)));
    app.rig.type_text("w");
    done(&mut app.rig);
    assert_eq!(app.edits(), [edit("item 2", "now")]);
}

#[test]
fn a_comparison_that_contradicts_itself_does_not_panic() {
    let prices: Vec<f64> = (0..500)
        .map(|index| match index * 7919 % 100 {
            0..10 => f64::NAN,
            price => f64::from(price),
        })
        .collect();
    let column = GridColumn::new("Price", |price: &f64| *price)
        .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut rig = Rig::new(DataGrid::new(prices, [column]));
    rig.grid.set_sort([SortKey::ascending(0)]);
    rig.frame();
    let mut rows: Vec<_> = (0..500)
        .map(|row| rig.grid.source_row(row).unwrap())
        .collect();
    rows.sort_unstable();
    assert!(rows.into_iter().eq(0..500));
}

#[test]
fn copying_reads_each_row_once_and_stops_at_the_limit() {
    let read = Rc::new(Cell::new(0));
    let refused = Rc::new(Cell::new(None));
    let (counter, told) = (read.clone(), refused.clone());
    let columns = (0..3).map(|index| {
        GridColumn::new(index.to_string(), move |row: &usize| row * 10 + index)
            .sort_by_key(|row| *row)
    });
    let grid = DataGrid::from_fn(
        1_000_000,
        move |row| {
            counter.set(counter.get() + 1);
            row
        },
        columns,
    )
    .copy_limit(6)
    .on_copy_limit(move |range| told.set(Some(range)));
    let mut rig = Rig::new(grid);
    rig.grid
        .select_range(CellRange::new(CellIndex::new(0, 0), CellIndex::new(1, 2)));
    rig.frame();
    read.set(0);
    assert_eq!(rig.grid.copy_text().unwrap(), "0\t1\t2\n10\t11\t12");
    assert_eq!(read.replace(0), 2);
    assert_eq!(refused.get(), None);
    rig.grid.select_all();
    rig.frame();
    read.set(0);
    assert_eq!(rig.grid.copy_text(), None);
    assert_eq!(read.get(), 0);
    assert_eq!(refused.get(), rig.grid.selection());

    // Sorting would have to read every row as well.
    rig.click((50.0, 10.0));
    assert_eq!(rig.grid.sort(), []);
}

#[test]
fn shift_counts_only_while_it_is_down() {
    let mut app = changing(5);
    app.rig.click(Rig::at(3, 0));
    let shift = |rig: &mut Rig, down: bool| {
        let key = KeyboardKey::Named(NamedKey::Shift);
        let event = if down {
            KeyboardEvent::key_down(key, Code::ShiftLeft)
        } else {
            KeyboardEvent::key_up(key, Code::ShiftLeft)
        };
        let now = rig.now();
        rig.runtime.handle_input_at(InputEvent::Key(event), now);
        rig.frame();
    };
    // Shift goes down in the grid and up in the field.
    shift(&mut app.rig, true);
    app.search.request_focus();
    app.rig.frame();
    shift(&mut app.rig, false);
    app.rig.click(Rig::at(1, 0));
    let range = app.rig.grid.selection().unwrap();
    assert_eq!(range.anchor, range.active);

    // A header takes the keyboard, so Shift works right after a click on one.
    app.search.request_focus();
    app.rig.frame();
    app.rig.click((150.0, 15.0));
    assert_eq!(app.rig.grid.sort(), [SortKey::ascending(1)]);
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.rig.grid.sort(), [SortKey::descending(1)]);
}

#[test]
fn widths_and_sort_order_go_with_their_columns() {
    let hidden = Rc::new(Cell::new(false));
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let controller = DataGridController::new();
    let (hide, slot, shared) = (hidden.clone(), setter.clone(), controller.clone());
    let rows = items(5);
    let widget = StatefulBuilder::new(move |_, set: StateSetter| {
        slot.replace(Some(set));
        let columns = columns().into_iter().skip(usize::from(hide.get()));
        DataGrid::new(rows.clone(), columns)
            .row_height(HEIGHT)
            .header_height(HEIGHT)
            .controller(shared.clone())
            .into()
    });
    let mut rig = Rig::mount(widget.into(), controller);
    let set = |rig: &mut Rig, hide| {
        assert!(
            setter
                .borrow()
                .as_ref()
                .unwrap()
                .set_state(|| hidden.set(hide))
        );
        rig.frame();
    };
    rig.grid.set_column_width(0, 60.0);
    rig.grid.set_column_width(1, 150.0);
    rig.grid
        .set_sort([SortKey::ascending(0), SortKey::descending(1)]);
    rig.grid.select(CellIndex::new(0, 2));
    rig.frame();
    set(&mut rig, true);
    assert_eq!(rig.grid.column_width(0), Some(150.0));
    assert_eq!(rig.grid.column_width(1), Some(100.0));
    assert_eq!(rig.grid.sort(), [SortKey::descending(0)]);
    assert_eq!(rig.active().1, 1);
    // Prices are 0 7 4 1 8.
    assert_eq!(rig.grid.source_row(0), Some(4));
    set(&mut rig, false);
    assert_eq!(rig.grid.column_width(0), Some(60.0));
    assert_eq!(rig.grid.column_width(1), Some(150.0));
    assert_eq!(rig.grid.sort(), [SortKey::descending(1)]);
}

#[test]
fn frozen_columns_leave_room_for_the_others() {
    let mut rig = Rig::new(grid(5).frozen_columns(2));
    rig.grid.set_column_width(1, 280.0);
    rig.frame();
    rig.grid.select(CellIndex::new(0, 2));
    rig.frame();
    let note = rig.cell("Note: note 0").unwrap().bounds;
    assert!(note.origin.x >= 100.0 && note.origin.x + note.size.width <= VIEW.width);
}

#[test]
fn a_column_wider_than_the_view_does_not_jump_back() {
    let columns = [GridColumn::new("Text", |row: &usize| *row).width(900.0)];
    let mut rig = Rig::new(DataGrid::from_fn(5, |row| row, columns).row_height(HEIGHT));
    rig.grid.scroll_controllers().0.jump_to(300.0);
    rig.frame();
    rig.click(Rig::at(1, 0));
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.grid.scroll_controllers().0.offset(), 300.0);
}

#[test]
fn shared_width_never_scrolls() {
    for width in 800..1000 {
        let columns = (0..3).map(|index| {
            GridColumn::new(index.to_string(), |row: &usize| *row)
                .width(140.0)
                .flex(1.0)
        });
        let controller = DataGridController::new();
        let grid = DataGrid::from_fn(1, |row| row, columns).controller(controller.clone());
        let root = Directionality::new(TextDirection::Ltr, grid);
        let mut runtime = Runtime::new(root.into()).unwrap();
        let view = Constraints::tight(Size::new(width as f32, 100.0));
        runtime.run_frame_at(view, Instant::now()).unwrap();
        assert_eq!(
            controller.scroll_controllers().0.max_offset(),
            0.0,
            "{width}"
        );
    }
}

#[test]
fn a_selection_made_early_is_shown_once_it_can_be() {
    let controller = DataGridController::new();
    controller.select(CellIndex::new(500, 0));
    let mut rig = Rig::mount(grid(1000).controller(controller.clone()).into(), controller);
    rig.frame();
    assert_eq!(rig.active(), (500, 0));
    assert!(rig.cell("Name: item 500").is_some());

    // The row is added and selected before the grid is built with it.
    let mut app = changing(50);
    let added = app.rig.grid.clone();
    app.change(move |rows| {
        rows.push(newcomer());
        added.select(CellIndex::new(rows.len() - 1, 0));
    });
    app.rig.frame();
    assert_eq!(app.rig.active(), (50, 0));
    assert!(app.rig.cell("Name: new").is_some());
}

#[test]
fn keyboard_focus_shows_when_no_cell_can_have_it() {
    let mut rig = Rig::new(grid(5).selection_mode(SelectionMode::Rows).autofocus(true));
    assert_eq!(rig.grid.selection(), None);
    let focused: Vec<_> = rig
        .nodes(Role::ColumnHeader)
        .into_iter()
        .filter(|node| node.state.focused)
        .collect();
    assert_eq!(focused.len(), 1);
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.active(), (0, 0));
}

#[test]
fn screen_readers_learn_the_size_of_the_table_and_the_place_in_it() {
    let mut rig = Rig::new(grid(1000));
    rig.grid.set_sort([SortKey::ascending(1)]);
    rig.grid.select(CellIndex::new(998, 0));
    rig.frame();
    rig.frame();
    let table = |node: &SemanticNode| **node.state.table.as_ref().unwrap();
    let node = rig.nodes(Role::Table).remove(0);
    assert_eq!(table(&node), SemanticTableInfo::size(1001, 3));
    let cell = rig
        .nodes(Role::Cell)
        .into_iter()
        .find(|node| node.state.focused || node.state.selected)
        .unwrap();
    assert_eq!(table(&cell), SemanticTableInfo::cell(999, 0));
    let header = rig.nodes(Role::ColumnHeader).remove(1);
    assert_eq!(table(&header).sort, Some(SemanticSortDirection::Ascending));
}

#[test]
fn a_key_past_the_last_row_wishes_for_no_other_row() {
    for key in [NamedKey::ArrowDown, NamedKey::PageDown] {
        let mut app = changing(5);
        app.rig.grid.select(CellIndex::new(4, 1));
        app.rig.press(key);
        app.change(|rows| rows.push(newcomer()));
        assert_eq!(app.rig.active(), (4, 1));
    }
    // An application can still ask for the row it is about to add.
    let mut app = changing(5);
    app.rig.grid.select(CellIndex::new(5, 1));
    app.change(|rows| rows.push(newcomer()));
    assert_eq!(app.rig.active(), (5, 1));
    // The wish ends with another selection, and with rows that do not come.
    app.rig.grid.select(CellIndex::new(6, 1));
    app.rig.grid.select_all();
    app.change(|rows| rows.push(newcomer()));
    assert_eq!(app.rig.grid.selection().unwrap().rows().len(), 6);
    app.rig.grid.select(CellIndex::new(9, 1));
    app.rig.grid.select_range(range((0, 0), (1, 1)));
    app.change(|_| {});
    assert_eq!(app.rig.grid.selection(), Some(range((0, 0), (1, 1))));
}

#[test]
fn an_editor_follows_its_row_out_of_view() {
    let mut app = changing(400);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("4");
    for (added, row) in [(100, 102), (150, 252)] {
        app.change(|rows| {
            for index in 0..added {
                rows.insert(
                    0,
                    Item {
                        id: 2000 + rows.len(),
                        name: format!("new {} {index}", rows.len()),
                        price: 1,
                    },
                );
            }
        });
        assert_eq!(app.edits(), []);
        assert_eq!(app.rig.grid.editing(), Some(CellIndex::new(row, 1)));
    }
    app.rig.type_text("2");
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("item 2", "42")]);

    // Leaving the editor afterwards still keeps its text.
    app.rig.type_text("7");
    app.change(|rows| rows.rotate_right(100));
    app.rig.frame();
    app.search.request_focus();
    app.rig.frame();
    assert_eq!(app.edits(), [edit("item 3", "7")]);
    assert!(app.search.has_focus());
}

#[test]
fn saving_a_cell_leaves_the_next_editor_in_its_row_open() {
    let (mut rig, rows) = editable();
    let price = CellIndex::new(1, 1);
    rig.grid.start_edit(CellIndex::new(1, 0));
    rig.frame();
    rig.type_text("s");
    // The application moves on before the grid is built again.
    assert!(rig.grid.commit_edit() && rig.grid.start_edit(price));
    rig.frame();
    assert_eq!(rows.borrow()[1].name, "item 1s");
    assert_eq!(rig.grid.editing(), Some(price));
    rig.press(NamedKey::Escape);
    rig.press(NamedKey::Escape);
    assert_eq!(rig.grid.editing(), None);
}

#[test]
fn an_editor_follows_its_record_when_a_save_sorts_the_rows_again() {
    let mut app = changing(3);
    let price = CellIndex::new(1, 1);
    app.rig.grid.select(price);
    app.rig.type_text("4");
    // The application has moved the record of the last save meanwhile, and
    // every row looks alike but for its name.
    app.change(|rows| {
        rows.iter_mut().for_each(|item| item.price = 0);
        rows[1].name = "z".into();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
    });
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("z", "4")]);
}

#[test]
fn a_user_who_leaves_while_rows_move_has_left() {
    for step in [1, 200] {
        let mut app = changing(400);
        app.rig.grid.select(CellIndex::new(2, 1));
        app.rig.type_text("5");
        // The rows go on moving, before and after.
        for round in 0..6 {
            (app.change)(&mut |rows: &mut Vec<Item>| rows.rotate_right(step));
            if round == 3 {
                app.search.request_focus();
            }
            app.rig.one_frame();
        }
        app.rig.frame();
        assert_eq!(app.edits(), [edit("item 2", "5")]);
        assert_eq!(app.rig.grid.editing(), None);
        assert!(app.search.has_focus());
    }
}

#[test]
fn an_editor_keeps_text_typed_while_its_row_moves() {
    let mut app = changing(400);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("4");
    for text in ["2", "7"] {
        (app.change)(&mut |rows: &mut Vec<Item>| rows.rotate_right(150));
        app.rig.one_frame();
        app.rig.type_text(text);
    }
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("item 2", "427")]);
}

#[test]
fn an_editor_waits_while_the_user_looks_elsewhere() {
    let mut app = changing(400);
    app.rig.grid.select(CellIndex::new(2, 1));
    app.rig.type_text("4");
    // The wheel scrolls the grid with the pointer on the editor too.
    let (x, y) = Rig::at(2, 1);
    let now = app.rig.now();
    app.rig.runtime.handle_input_at(
        InputEvent::ScrollAt {
            position: Offset::new(x, y),
            delta: Offset::new(0.0, 900.0),
        },
        now,
    );
    app.rig.frame();
    let offset = |app: &Changing| app.rig.grid.scroll_controllers().1.offset();
    assert_eq!(offset(&app), 900.0);
    assert!(app.rig.grid.editing().is_some());
    // Rows that move do not take the user back, but going on to type does.
    app.change(|rows| rows.rotate_right(1));
    assert_eq!(offset(&app), 900.0);
    app.rig.type_text("2");
    assert!(offset(&app) < 100.0);
    app.rig.press(NamedKey::Enter);
    assert_eq!(app.edits(), [edit("item 2", "42")]);
}
