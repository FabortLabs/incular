//! The tree view through a runtime: rows, input, dragging and semantics.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular::prelude::*;
use incular_config::Constraints;
use incular_controls::{
    TreeController, TreeDragGroup, TreeError, TreeMove, TreeNode, TreePlace, TreeSelection,
    TreeView,
};
use incular_core::{
    Code, KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset,
    PRIMARY_POINTER_BUTTON, PointerPhase, Size,
};
use incular_gestures::{PointerDeviceKind, RawPointerEvent};
use incular_runtime::Runtime;
use incular_semantics::{Role, SemanticAction, SemanticNode};

type Tree = TreeController<&'static str, &'static str>;

const ROW: f32 = 28.;

fn node(name: &'static str) -> TreeNode<&'static str, &'static str> {
    TreeNode::new(name, name)
}

/// src (open: main, ui (closed: button, menu)), docs (closed: intro), readme
fn files() -> Tree {
    TreeController::new([
        node("src").expanded(true).children([
            node("main"),
            node("ui").children([node("button"), node("menu")]),
        ]),
        node("docs").children([node("intro")]),
        node("readme"),
    ])
}

struct Harness {
    runtime: Runtime,
    size: Size,
    now: Instant,
}

impl Harness {
    fn new(view: impl Fn() -> Widget + 'static) -> Self {
        Self::directed(TextDirection::Ltr, view)
    }

    fn directed(direction: TextDirection, view: impl Fn() -> Widget + 'static) -> Self {
        let app = Application::new(move |_| Directionality::new(direction, view()).into())
            .expect("application");
        let mut harness = Self {
            runtime: app.into_runtime(),
            size: Size::new(240., 280.),
            now: Instant::now(),
        };
        harness.frame();
        harness
    }

    fn of(tree: &Tree) -> Self {
        let tree = tree.clone();
        Self::new(move || TreeView::new(&tree).into())
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(self.size), self.now)
            .expect("frame");
    }

    fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.now += Duration::from_millis(16);
            self.frame();
        }
    }

    fn pointer(
        &mut self,
        kind: PointerDeviceKind,
        phase: PointerPhase,
        at: Offset,
        held: Modifiers,
    ) {
        let buttons = u32::from(phase != PointerPhase::Up);
        self.now += Duration::from_millis(4);
        let mut event = RawPointerEvent::new(1, 1, kind, buttons, at, phase, self.now);
        event.button = (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON);
        let _ = self
            .runtime
            .handle_raw_pointer_event(event.with_modifiers(held));
        self.frame();
    }

    fn mouse(&mut self, phase: PointerPhase, at: Offset) {
        self.pointer(PointerDeviceKind::Mouse, phase, at, Modifiers::empty());
    }

    fn click_with(&mut self, row: usize, held: Modifiers) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.pointer(PointerDeviceKind::Mouse, phase, at_row(row, 0.5), held);
        }
    }

    fn click(&mut self, row: usize) {
        self.click_with(row, Modifiers::empty());
    }

    fn drag(&mut self, from: usize, to: Offset) {
        self.mouse(PointerPhase::Down, at_row(from, 0.5));
        self.mouse(
            PointerPhase::Move,
            at_row(from, 0.5) + Offset::new(10., 10.),
        );
        self.mouse(PointerPhase::Move, to);
    }

    fn press_with(&mut self, key: KeyboardKey, held: Modifiers) {
        let mut event = KeyboardEvent::key_down(key, Code::Unidentified);
        event.modifiers = held;
        let _ = self.runtime.handle_input(InputEvent::Key(event.clone()));
        event.state = KeyState::Up;
        let _ = self.runtime.handle_input(InputEvent::Key(event));
        // Let go of the modifiers too.
        let event = KeyboardEvent::key_up(KeyboardKey::Named(NamedKey::Shift), Code::ShiftLeft);
        let _ = self.runtime.handle_input(InputEvent::Key(event));
        self.frame();
    }

    fn press(&mut self, key: NamedKey) {
        self.press_with(KeyboardKey::Named(key), Modifiers::empty());
    }

    fn type_text(&mut self, text: &str) {
        self.press_with(KeyboardKey::Character(text.into()), Modifiers::empty());
    }

    fn items(&self) -> Vec<SemanticNode> {
        let semantics = self.runtime.tree().semantics();
        let mut items: Vec<SemanticNode> = semantics
            .iter()
            .filter(|(_, node)| node.role == Role::TreeItem)
            .map(|(_, node)| node.clone())
            .collect();
        items.sort_by(|a, b| a.bounds.origin.y.total_cmp(&b.bounds.origin.y));
        items
    }
}

/// A point over the text of a row, `part` of the way down.
fn at_row(row: usize, part: f32) -> Offset {
    Offset::new(120., (row as f32 + part) * ROW)
}

#[test]
fn the_controller_edits_the_tree_and_refuses_what_makes_no_sense() {
    let tree = files();
    assert_eq!(tree.row_keys(), ["src", "main", "ui", "docs", "readme"]);
    assert_eq!((tree.len(), tree.row_count()), (8, 5));

    assert!(tree.expand(&"ui"));
    assert!(!tree.expand(&"ui"), "already open");
    assert!(!tree.expand(&"readme"), "a leaf has nothing to open");
    assert_eq!(
        tree.row_keys(),
        ["src", "main", "ui", "button", "menu", "docs", "readme"]
    );
    // Closing the outer branch keeps the inner one open for later.
    tree.collapse(&"src");
    assert_eq!(tree.row_keys(), ["src", "docs", "readme"]);
    tree.expand(&"src");
    assert_eq!(tree.row_count(), 7);

    assert_eq!(
        tree.insert(node("menu"), &TreePlace::End),
        Err(TreeError::DuplicateKey)
    );
    assert_eq!(
        tree.insert(node("new"), &TreePlace::Before("gone")),
        Err(TreeError::UnknownKey)
    );
    assert_eq!(
        tree.move_to(&["src"], &TreePlace::Inside("ui")),
        Err(TreeError::IntoItself)
    );
    assert_eq!(
        tree.row_count(),
        7,
        "a refused change leaves the tree alone"
    );

    tree.insert(node("lib"), &TreePlace::After("main")).unwrap();
    tree.move_to(&["readme", "button"], &TreePlace::Before("src"))
        .unwrap();
    assert_eq!(
        tree.row_keys(),
        [
            "button", "readme", "src", "main", "lib", "ui", "menu", "docs"
        ]
    );
    let docs = tree.remove(&"docs").unwrap();
    assert_eq!(docs.child_nodes()[0].key(), &"intro");
    assert!(!tree.contains(&"intro"));
    tree.insert(docs, &TreePlace::Inside("button")).unwrap();
    assert_eq!(tree.parent(&"intro"), Some("docs"));
    assert_eq!(tree.children(Some(&"button")), ["docs"]);

    tree.collapse_all();
    assert_eq!(tree.row_keys(), ["button", "readme", "src"]);
    tree.expand_all();
    assert_eq!(tree.row_count(), tree.len());
    assert!(TreeController::try_new([node("a"), node("a")]).is_err());
}

#[test]
fn moves_inside_one_parent_count_from_before_the_move() {
    let tree = TreeController::new(["a", "b", "c", "d", "e"].map(node));
    tree.move_to(&["b", "c"], &TreePlace::After("d")).unwrap();
    assert_eq!(tree.row_keys(), ["a", "d", "b", "c", "e"]);
    tree.move_to(&["e"], &TreePlace::Before("a")).unwrap();
    assert_eq!(tree.row_keys(), ["e", "a", "d", "b", "c"]);
    tree.move_to(&["a", "c"], &TreePlace::Before("c")).unwrap();
    assert_eq!(tree.row_keys(), ["e", "d", "b", "a", "c"]);
}

#[test]
fn the_keyboard_follows_the_aria_tree_pattern() {
    let tree = files();
    let mut ui = Harness::of(&tree);
    tree.focus(&"src");
    ui.frame();

    ui.press(NamedKey::ArrowDown);
    assert_eq!(tree.active(), Some("main"));
    assert_eq!(
        tree.selected(),
        ["main"],
        "the selection follows the keyboard"
    );
    ui.press(NamedKey::ArrowRight);
    assert_eq!(tree.active(), Some("main"), "a leaf does not open");
    ui.press(NamedKey::ArrowDown);
    ui.press(NamedKey::ArrowRight);
    assert!(tree.is_expanded(&"ui"));
    ui.press(NamedKey::ArrowRight);
    assert_eq!(tree.active(), Some("button"));
    ui.press(NamedKey::ArrowLeft);
    assert_eq!(tree.active(), Some("ui"));
    ui.press(NamedKey::ArrowLeft);
    assert!(!tree.is_expanded(&"ui"));
    ui.press(NamedKey::End);
    assert_eq!(tree.active(), Some("readme"));
    ui.press(NamedKey::Home);
    assert_eq!(tree.active(), Some("src"));

    // Typing finds rows by their label, and one letter steps through them.
    ui.type_text("r");
    assert_eq!(tree.active(), Some("readme"));
    ui.press(NamedKey::Home);
    ui.type_text("*");
    assert!(tree.is_expanded(&"docs"));
}

#[test]
fn typing_a_word_narrows_the_search() {
    let tree = TreeController::new(["alpha", "beta", "bench", "bent"].map(node));
    let mut ui = Harness::of(&tree);
    tree.focus(&"alpha");
    ui.type_text("b");
    assert_eq!(tree.active(), Some("beta"));
    ui.type_text("e");
    ui.type_text("n");
    assert_eq!(tree.active(), Some("bench"));
    ui.type_text("t");
    assert_eq!(tree.active(), Some("bent"));
}

#[test]
fn arrows_are_mirrored_in_right_to_left_text() {
    let tree = files();
    let shown = tree.clone();
    let mut ui = Harness::directed(TextDirection::Rtl, move || TreeView::new(&shown).into());
    tree.focus(&"docs");
    ui.press(NamedKey::ArrowLeft);
    assert!(tree.is_expanded(&"docs"));
    ui.press(NamedKey::ArrowRight);
    assert!(!tree.is_expanded(&"docs"));
}

#[test]
fn clicks_select_and_modifiers_extend_the_selection() {
    let tree = files().selection(TreeSelection::Multiple);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (shown, log) = (tree.clone(), seen.clone());
    let mut ui = Harness::new(move || {
        let log = log.clone();
        TreeView::new(&shown)
            .on_selection_changed(move |keys| log.borrow_mut().push(keys.to_vec()))
            .into()
    });

    ui.click(1);
    assert_eq!(tree.selected(), ["main"]);
    ui.click_with(3, Modifiers::SHIFT);
    assert_eq!(tree.selected(), ["main", "ui", "docs"]);
    ui.click_with(2, Modifiers::CONTROL);
    assert_eq!(tree.selected(), ["main", "docs"]);
    ui.press_with(KeyboardKey::Character("a".into()), Modifiers::CONTROL);
    assert_eq!(tree.selected().len(), 5);
    ui.press(NamedKey::Home);
    ui.press_with(KeyboardKey::Named(NamedKey::ArrowDown), Modifiers::SHIFT);
    assert_eq!(tree.selected(), ["src", "main"]);
    assert_eq!(seen.borrow().last().unwrap(), &["src", "main"]);
    // Below the last row there is nothing to select.
    ui.click(8);
    assert!(tree.selected().is_empty());
    // The application's own changes are not news to it.
    let count = seen.borrow().len();
    tree.select([&"ui"]);
    assert_eq!(seen.borrow().len(), count);
}

#[test]
fn a_single_selection_ignores_the_modifiers() {
    let tree = files();
    let mut ui = Harness::of(&tree);
    ui.click(1);
    ui.click_with(3, Modifiers::SHIFT);
    assert_eq!(tree.selected(), ["docs"]);
    ui.click_with(4, Modifiers::CONTROL);
    assert_eq!(tree.selected(), ["readme"]);
    ui.click_with(4, Modifiers::CONTROL);
    assert!(tree.selected().is_empty());
}

#[test]
fn a_held_key_reaches_the_click_through_the_runtime() {
    let tree = files().selection(TreeSelection::Multiple);
    let mut ui = Harness::of(&tree);
    ui.click(1);
    let shift = KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Shift), Code::ShiftLeft);
    let _ = ui.runtime.handle_input(InputEvent::Key(shift));
    ui.click(2);
    assert_eq!(tree.selected(), ["main", "ui"]);
}

#[test]
fn double_clicks_taps_and_enter_activate() {
    let tree = files();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let (shown, log) = (tree.clone(), opened.clone());
    let mut ui = Harness::new(move || {
        let log = log.clone();
        TreeView::new(&shown)
            .on_activate(move |key| log.borrow_mut().push(*key))
            .into()
    });
    ui.click(4);
    assert!(opened.borrow().is_empty());
    ui.click(4);
    assert_eq!(*opened.borrow(), ["readme"]);
    ui.press(NamedKey::Enter);
    assert_eq!(opened.borrow().len(), 2);

    // A finger has no double click, so one tap opens the branch.
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        ui.pointer(
            PointerDeviceKind::Touch,
            phase,
            at_row(3, 0.5),
            Modifiers::empty(),
        );
    }
    assert!(tree.is_expanded(&"docs"));

    // The arrow opens a branch without selecting it.
    let before = tree.selected();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        ui.mouse(phase, Offset::new(16., 0.5 * ROW));
    }
    assert!(!tree.is_expanded(&"src"));
    assert_eq!(tree.selected(), before);
}

#[test]
fn lazy_children_load_once_and_may_fail() {
    let asked = Rc::new(Cell::new(0));
    let count = asked.clone();
    let tree = TreeController::new([TreeNode::lazy("disk", "disk")]).on_load(move |_, key| {
        assert_eq!(*key, "disk");
        count.set(count.get() + 1);
    });
    let mut ui = Harness::of(&tree);
    tree.expand(&"disk");
    ui.frame();
    assert!(ui.items()[0].state.busy);
    tree.load_failed(&"disk").unwrap();
    assert!(!tree.is_expanded(&"disk"));
    tree.expand(&"disk");
    assert_eq!(asked.get(), 2);
    tree.set_children(&"disk", [node("a"), node("b")]).unwrap();
    ui.frame();
    assert_eq!(tree.row_keys(), ["disk", "a", "b"]);
    assert!(!ui.items()[0].state.busy);
    tree.collapse(&"disk");
    tree.expand(&"disk");
    assert_eq!(asked.get(), 2, "loaded children stay");
}

#[test]
fn a_loader_may_answer_at_once() {
    let tree = TreeController::new([TreeNode::lazy("disk", "disk")])
        .on_load(|tree: &Tree, key| tree.set_children(key, [node("a")]).unwrap());
    tree.expand(&"disk");
    assert_eq!(tree.row_keys(), ["disk", "a"]);
}

#[test]
fn a_change_to_one_row_rebuilds_only_the_rows_it_concerns() {
    let tree = files();
    let built = Rc::new(RefCell::new(Vec::new()));
    let (shown, log) = (tree.clone(), built.clone());
    let mut ui = Harness::new(move || {
        let log = log.clone();
        TreeView::new(&shown)
            .row(move |row| {
                log.borrow_mut().push(row.key);
                Text::new(*row.value).into()
            })
            .into()
    });
    tree.select([&"main"]);
    ui.frame();
    built.borrow_mut().clear();
    tree.select([&"docs"]);
    ui.frame();
    let mut rows = built.take();
    rows.sort_unstable();
    assert_eq!(rows, ["docs", "main"]);
    tree.set_value(&"readme", "read me").unwrap();
    ui.frame();
    assert_eq!(built.take(), ["readme"]);
}

#[test]
fn only_the_rows_on_screen_are_built() {
    let tree =
        TreeController::new((0..1_000).map(|outer| {
            TreeNode::new(outer * 1_000, format!("Folder {outer}"))
                .expanded(true)
                .children((1..100).map(move |inner| {
                    TreeNode::new(outer * 1_000 + inner, format!("File {inner}"))
                }))
        }));
    assert_eq!(tree.row_count(), 100_000);
    let built = Rc::new(Cell::new(0));
    let (shown, count) = (tree.clone(), built.clone());
    let mut ui = Harness::new(move || {
        let count = count.clone();
        TreeView::new(&shown)
            .row(move |row| {
                count.set(count.get() + 1);
                Text::new(row.value.as_str()).into()
            })
            .into()
    });
    assert!(built.get() < 60, "{} rows were built", built.get());

    tree.collapse(&999_000);
    tree.reveal(&999_050).unwrap();
    ui.frame();
    ui.frame();
    let shown = ui.items();
    assert!(
        shown
            .iter()
            .any(|item| item.label.as_deref() == Some("File 50")),
        "the revealed row is on screen"
    );
}

#[test]
fn screen_readers_hear_the_level_the_place_and_the_state() {
    let tree = files();
    let mut ui = Harness::of(&tree);
    tree.select([&"ui"]);
    ui.frame();
    let items = ui.items();
    let labels: Vec<_> = items
        .iter()
        .filter_map(|item| item.label.as_deref())
        .collect();
    assert_eq!(labels, ["src", "main", "ui", "docs", "readme"]);
    let ui_row = &items[2].state;
    assert_eq!(ui_row.level, Some(2));
    assert_eq!((ui_row.item_index, ui_row.set_size), (Some(1), Some(2)));
    assert_eq!(ui_row.expanded, Some(false));
    assert!(ui_row.selected);
    assert_eq!(
        items[1].state.expanded, None,
        "a leaf neither opens nor closes"
    );
    assert_eq!(items[0].state.level, Some(1));

    let id = items[2].id;
    let _ = ui
        .runtime
        .dispatch_semantic_action(id, SemanticAction::Expand);
    assert!(tree.is_expanded(&"ui"));
    let docs = items[3].id;
    let _ = ui
        .runtime
        .dispatch_semantic_action(docs, SemanticAction::Activate);
    assert_eq!(tree.selected(), ["docs"]);
}

fn movable(tree: &Tree) -> (Harness, Rc<RefCell<Vec<TreeMove<&'static str>>>>) {
    let moves = Rc::new(RefCell::new(Vec::new()));
    let (shown, log) = (tree.clone(), moves.clone());
    let ui = Harness::new(move || {
        let log = log.clone();
        TreeView::new(&shown)
            .can_drop(|change| change.place != TreePlace::Inside("readme"))
            .on_move(move |change| log.borrow_mut().push(change.clone()))
            .into()
    });
    (ui, moves)
}

#[test]
fn rows_drop_above_below_and_into_others() {
    let tree = files();
    let (mut ui, moves) = movable(&tree);
    // Onto the lower edge of the last row.
    ui.drag(1, at_row(4, 0.9));
    ui.mouse(PointerPhase::Up, at_row(4, 0.9));
    assert_eq!(tree.row_keys(), ["src", "ui", "docs", "readme", "main"]);
    assert_eq!(
        moves.borrow()[0],
        TreeMove {
            keys: vec!["main"],
            place: TreePlace::After("readme")
        }
    );
    assert_eq!(tree.selected(), ["main"]);
    // Into the closed folder, which opens to show it.
    ui.drag(4, at_row(2, 0.5));
    ui.mouse(PointerPhase::Up, at_row(2, 0.5));
    assert_eq!(tree.children(Some(&"docs")), ["intro", "main"]);
    assert!(tree.is_expanded(&"docs"));
    // Not into itself.
    let before = tree.row_keys();
    ui.drag(0, at_row(1, 0.5));
    ui.mouse(PointerPhase::Up, at_row(1, 0.5));
    assert_eq!(tree.row_keys(), before);
}

#[test]
fn a_refused_place_falls_back_to_the_nearest_allowed_one() {
    let tree = files();
    let (mut ui, moves) = movable(&tree);
    ui.drag(1, at_row(4, 0.45));
    ui.mouse(PointerPhase::Up, at_row(4, 0.45));
    assert_eq!(moves.borrow()[0].place, TreePlace::Before("readme"));
}

#[test]
fn the_pointer_picks_the_level_below_the_end_of_a_branch() {
    let tree = files();
    let (mut ui, moves) = movable(&tree);
    // Below "ui", the last node of "src": far in means inside "src".
    ui.drag(4, at_row(2, 0.9));
    ui.mouse(PointerPhase::Up, at_row(2, 0.9));
    assert_eq!(moves.borrow()[0].place, TreePlace::After("ui"));
    // Far out means below "src" itself.
    ui.drag(1, Offset::new(6., 3.9 * ROW));
    ui.mouse(PointerPhase::Up, Offset::new(6., 3.9 * ROW));
    assert_eq!(tree.row_keys(), ["src", "ui", "readme", "main", "docs"]);
    assert_eq!(tree.parent(&"main"), None);
    // Back onto its own place, nothing moves.
    ui.drag(3, Offset::new(6., 2.9 * ROW));
    ui.mouse(PointerPhase::Up, Offset::new(6., 2.9 * ROW));
    assert_eq!(moves.borrow().len(), 2);
}

#[test]
fn a_selection_moves_together() {
    let tree = files().selection(TreeSelection::Multiple);
    let (mut ui, _) = movable(&tree);
    tree.select([&"main", &"readme"]);
    ui.frame();
    ui.drag(1, at_row(3, 0.5));
    ui.mouse(PointerPhase::Up, at_row(3, 0.5));
    assert_eq!(tree.children(Some(&"docs")), ["intro", "main", "readme"]);
    assert_eq!(tree.selected(), ["main", "readme"]);
}

#[test]
fn a_drag_that_rests_opens_a_branch_and_scrolls_at_the_edge() {
    let tree = TreeController::new(
        std::iter::once(node("folder").children([node("inner")]))
            .chain((0..100).map(|index| node(format!("{index}").leak()))),
    );
    let (mut ui, _) = movable(&tree);
    ui.drag(3, at_row(0, 0.5));
    assert!(!tree.is_expanded(&"folder"));
    ui.wait(Duration::from_millis(900));
    assert!(tree.is_expanded(&"folder"));
    let edge = Offset::new(120., 275.);
    ui.mouse(PointerPhase::Move, edge);
    ui.wait(Duration::from_millis(500));
    let scrolled = tree.scroll().offset();
    assert!(scrolled > 100., "scrolled to {scrolled}");
    ui.mouse(PointerPhase::Up, edge);
    ui.wait(Duration::from_millis(500));
    let settled = tree.scroll().offset();
    ui.wait(Duration::from_millis(200));
    assert_eq!(
        tree.scroll().offset(),
        settled,
        "the drop ends the scrolling"
    );
}

#[test]
fn a_finger_scrolls_unless_it_holds_first() {
    let tree = TreeController::new((0..100).map(|index| node(format!("{index}").leak())));
    let (mut ui, moves) = movable(&tree);
    let finger = |ui: &mut Harness, phase, at| {
        ui.pointer(PointerDeviceKind::Touch, phase, at, Modifiers::empty());
    };
    finger(&mut ui, PointerPhase::Down, at_row(5, 0.5));
    for step in 1..=5 {
        finger(
            &mut ui,
            PointerPhase::Move,
            at_row(5, 0.5) - Offset::new(0., 20. * step as f32),
        );
    }
    finger(
        &mut ui,
        PointerPhase::Up,
        at_row(5, 0.5) - Offset::new(0., 100.),
    );
    assert!(tree.scroll().offset() > 0.);
    assert!(moves.borrow().is_empty());

    ui.wait(Duration::from_secs(3));
    tree.scroll().jump_to(0.);
    ui.frame();
    finger(&mut ui, PointerPhase::Down, at_row(1, 0.5));
    ui.wait(Duration::from_millis(600));
    finger(&mut ui, PointerPhase::Move, at_row(3, 0.9));
    finger(&mut ui, PointerPhase::Up, at_row(3, 0.9));
    assert_eq!(moves.borrow().len(), 1);
    assert_eq!(tree.row_keys()[..4], ["0", "2", "3", "1"]);
}

#[test]
fn alt_and_the_arrows_move_a_node_without_a_pointer() {
    let tree = files();
    let (mut ui, moves) = movable(&tree);
    tree.focus(&"readme");
    let alt = |ui: &mut Harness, key| ui.press_with(KeyboardKey::Named(key), Modifiers::ALT);
    alt(&mut ui, NamedKey::ArrowUp);
    assert_eq!(tree.row_keys(), ["src", "main", "ui", "readme", "docs"]);
    alt(&mut ui, NamedKey::ArrowRight);
    assert_eq!(tree.parent(&"readme"), Some("src"));
    alt(&mut ui, NamedKey::ArrowLeft);
    assert_eq!(tree.row_keys(), ["src", "main", "ui", "readme", "docs"]);
    alt(&mut ui, NamedKey::ArrowDown);
    assert_eq!(tree.row_keys(), ["src", "main", "ui", "docs", "readme"]);
    assert_eq!(moves.borrow().len(), 4);
    assert_eq!(tree.active(), Some("readme"));
}

#[test]
fn trees_of_one_group_exchange_nodes() {
    let left = files();
    let right = TreeController::new([node("inbox"), node("main2")]);
    let group = TreeDragGroup::new();
    let (a, b) = (left.clone(), right.clone());
    let mut ui = Harness::new(move || {
        Row::new([
            Expanded::new(TreeView::new(&a).drag_group(&group)).into(),
            Widget::from(Expanded::new(TreeView::new(&b).drag_group(&group))),
        ])
        .into()
    });
    let to = Offset::new(200., 0.5 * ROW);
    ui.mouse(PointerPhase::Down, Offset::new(80., 3.5 * ROW));
    ui.mouse(PointerPhase::Move, Offset::new(100., 3. * ROW));
    ui.mouse(PointerPhase::Move, to);
    ui.mouse(PointerPhase::Up, to);
    assert!(!left.contains(&"docs"));
    assert_eq!(right.children(Some(&"inbox")), ["docs"]);
    assert_eq!(
        right.children(Some(&"docs")),
        ["intro"],
        "the subtree comes along"
    );
}

#[test]
fn removing_the_active_row_passes_the_keyboard_on() {
    let tree = files();
    let mut ui = Harness::of(&tree);
    tree.focus(&"docs");
    tree.remove(&"docs").unwrap();
    ui.frame();
    assert_eq!(tree.active(), Some("readme"));
    tree.remove(&"readme").unwrap();
    assert_eq!(tree.active(), Some("src"));
    tree.focus(&"main");
    tree.collapse(&"src");
    assert_eq!(tree.active(), Some("src"));
}

#[test]
fn whoever_reads_the_active_row_hears_when_the_tree_moves_it() {
    let tree = files();
    let seen = Rc::new(RefCell::new(None));
    let (shown, log) = (tree.clone(), seen.clone());
    let mut ui = Harness::new(move || {
        let (tree, log) = (shown.clone(), log.clone());
        incular_widgets::Builder::new(move |_| {
            log.replace(tree.active());
            incular_widgets::SizedBox::shrink().into()
        })
        .into()
    });
    let now_active = |ui: &mut Harness| {
        ui.frame();
        *seen.borrow()
    };
    tree.focus(&"main");
    assert_eq!(now_active(&mut ui), Some("main"));
    tree.collapse(&"src");
    assert_eq!(now_active(&mut ui), Some("src"));
    tree.expand(&"src");
    tree.focus(&"main");
    tree.collapse_all();
    assert_eq!(now_active(&mut ui), Some("src"));
    tree.focus(&"readme");
    tree.remove(&"readme").unwrap();
    assert_eq!(now_active(&mut ui), Some("docs"));
    // Into a closed branch, where the keyboard can't follow.
    tree.move_to(&["docs"], &TreePlace::Inside("src")).unwrap();
    assert_eq!(now_active(&mut ui), Some("src"));
}
