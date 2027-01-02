//! An open alert dialog or drawer keeps the keyboard and a screen reader inside.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_controls::{Button, alert_dialog, drawer};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime, Signal};
use incular_semantics::{Role, SemanticAction, SemanticActionKind, SemanticNodeId};
use incular_widgets::{
    Builder, Column, Directionality, Focus, FocusNode, Positioned, Semantics, SizedBox, Stack,
    StackFit, Widget,
};

/// Builds the page with something open or closed above it.
type Modal = fn(page: Widget, inside: Widget, open: bool, change: &Rc<Changes>) -> Widget;
type Changes = RefCell<Vec<bool>>;

const MODALS: [(Modal, Role); 2] = [
    (
        |page, inside, open, changes| {
            let changes = changes.clone();
            let dialog = alert_dialog::Root::new()
                .open(open)
                .label("Delete?")
                .on_open_change(move |open| changes.borrow_mut().push(open))
                .child(inside);
            // In a corner: it lies over the window anyway.
            Stack::new([page, Positioned::new(dialog).right(0.).top(0.).into()]).into()
        },
        Role::AlertDialog,
    ),
    (
        |page, inside, open, changes| {
            let changes = changes.clone();
            drawer::Root::new()
                .open(open)
                .width(100.)
                .label("Delete?")
                .on_open_change(move |open| changes.borrow_mut().push(open))
                .child(page)
                .panel(inside)
                .into()
        },
        Role::Dialog,
    ),
];

struct Rig {
    runtime: Runtime,
    open: Signal<bool>,
    changes: Rc<Changes>,
    page: [FocusNode; 2],
    inside: [FocusNode; 2],
    page_builds: Rc<RefCell<usize>>,
}

fn stops(prefix: &str, nodes: &[FocusNode; 2]) -> Widget {
    let stops = nodes.iter().enumerate().map(|(index, node)| {
        let stop = Focus::new(SizedBox::square(20.)).node(node.clone());
        let label = format!("{prefix} {}", index + 1);
        Semantics::new(stop).label(label).container(true)
    });
    Column::new(stops).into()
}

impl Rig {
    fn new(modal: Modal) -> Self {
        let (open, changes) = (Signal::new(false), Rc::<Changes>::default());
        let (page, inside) = <([FocusNode; 2], [FocusNode; 2])>::default();
        let page_builds = Rc::<RefCell<usize>>::default();
        let page_widget: Widget = {
            let (page, builds) = (page.clone(), page_builds.clone());
            let built = Builder::new(move |_| {
                *builds.borrow_mut() += 1;
                stops("page", &page)
            });
            SizedBox::new().width(400.).height(300.).child(built).into()
        };
        let root = {
            let (open, changes, inside) = (open.clone(), changes.clone(), inside.clone());
            Builder::new(move |_| {
                modal(
                    page_widget.clone(),
                    stops("inside", &inside),
                    open.get(),
                    &changes,
                )
            })
        };
        let root = Directionality::new(TextDirection::Ltr, root);
        let runtime = Runtime::new(root.into()).expect("runtime");
        let mut rig = Self {
            runtime,
            open,
            changes,
            page,
            inside,
            page_builds,
        };
        rig.frame();
        rig
    }

    fn frame(&mut self) {
        for _ in 0..2 {
            self.runtime
                .run_frame(Constraints::tight(Size::new(400., 300.)))
                .expect("frame");
        }
    }

    fn show(&mut self, open: bool) {
        self.open.set(open);
        self.frame();
    }

    fn press(&mut self, key: NamedKey, code: Code) {
        let event = KeyboardEvent::key_down(KeyboardKey::Named(key), code);
        let _ = self.runtime.handle_input(InputEvent::Key(event));
        self.frame();
    }

    fn click(&mut self, x: f32, y: f32) {
        click(&mut self.runtime, x, y);
        self.frame();
    }

    fn labels(&self) -> Vec<String> {
        let nodes = self.runtime.tree().semantics();
        let mut labels: Vec<_> = nodes
            .iter()
            .filter_map(|(_, node)| node.label.clone())
            .collect();
        labels.sort();
        labels
    }

    fn dialogs(&self) -> Vec<(SemanticNodeId, Role)> {
        let nodes = self.runtime.tree().semantics();
        let dialogs = nodes
            .iter()
            .filter(|(_, node)| matches!(node.role, Role::Dialog | Role::AlertDialog));
        dialogs.map(|(id, node)| (id, node.role)).collect()
    }
}

fn click(runtime: &mut Runtime, x: f32, y: f32) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let position = Offset::new(x, y);
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
}

#[test]
fn a_screen_reader_reads_the_open_modal_alone() {
    for (modal, role) in MODALS {
        let mut rig = Rig::new(modal);
        assert_eq!(rig.labels(), ["page 1", "page 2"]);
        assert_eq!(rig.dialogs(), []);
        rig.show(true);
        assert_eq!(
            rig.labels(),
            ["Delete?", "inside 1", "inside 2"],
            "{role:?}"
        );
        let dialogs = rig.dialogs();
        assert_eq!(dialogs.len(), 1);
        assert_eq!(dialogs[0].1, role);
        rig.show(false);
        assert_eq!(rig.labels(), ["page 1", "page 2"]);
        assert_eq!(*rig.page_builds.borrow(), 1, "the page is left alone");
    }
}

#[test]
fn the_keyboard_stays_inside_and_goes_back() {
    for (modal, role) in MODALS {
        let mut rig = Rig::new(modal);
        rig.page[1].request_focus();
        rig.frame();
        rig.show(true);
        assert!(!rig.page[1].has_focus(), "{role:?}");
        let mut visited = Vec::new();
        for _ in 0..4 {
            rig.press(NamedKey::Tab, Code::Tab);
            visited.push(rig.inside.each_ref().map(FocusNode::has_primary_focus));
        }
        let (first, second) = ([true, false], [false, true]);
        assert_eq!(visited, [first, second, first, second], "{role:?}");
        rig.show(false);
        assert!(rig.page[1].has_primary_focus(), "{role:?}");
    }
}

#[test]
fn escape_and_the_dismiss_gesture_ask_to_close() {
    for (modal, role) in MODALS {
        let mut rig = Rig::new(modal);
        rig.press(NamedKey::Escape, Code::Escape);
        assert!(rig.changes.borrow().is_empty(), "nothing is open");
        rig.show(true);
        rig.press(NamedKey::Escape, Code::Escape);
        assert_eq!(*rig.changes.borrow(), [false], "{role:?}");
        let (id, _) = rig.dialogs()[0];
        assert!(
            rig.runtime
                .dispatch_semantic_action(id, SemanticAction::Dismiss)
        );
        assert_eq!(*rig.changes.borrow(), [false, false], "{role:?}");
    }
}

#[test]
fn a_click_on_the_page_closes_a_drawer_only() {
    for (modal, role) in MODALS {
        let mut rig = Rig::new(modal);
        rig.show(true);
        rig.click(10., 200.);
        let expected: &[bool] = if role == Role::Dialog { &[false] } else { &[] };
        assert_eq!(*rig.changes.borrow(), expected, "{role:?}");
    }
}

#[test]
fn a_drawer_that_is_not_modal_leaves_the_page_open_to_all() {
    let mut rig = Rig::new(|page, inside, open, _| {
        let drawer = drawer::Root::new().open(open).modal(false).width(100.);
        drawer.child(page).panel(inside).into()
    });
    rig.page[0].request_focus();
    rig.show(true);
    assert_eq!(rig.labels(), ["inside 1", "inside 2", "page 1", "page 2"]);
    assert_eq!(rig.dialogs(), []);
    assert!(rig.page[0].has_primary_focus());
}

#[test]
fn a_modal_without_a_handler_offers_no_way_to_dismiss_it() {
    let inside = || SizedBox::square(20.);
    for modal in [
        Widget::from(alert_dialog::Root::new().open(true).child(inside())),
        drawer::Root::new().open(true).panel(inside()).into(),
    ] {
        let root = Directionality::new(TextDirection::Ltr, modal);
        let mut runtime = Runtime::new(root.into()).expect("runtime");
        runtime
            .run_frame(Constraints::tight(Size::new(400., 300.)))
            .expect("frame");
        let nodes = runtime.tree().semantics();
        assert!(
            !nodes
                .iter()
                .any(|(_, node)| node.supports_action(SemanticActionKind::Dismiss))
        );
        assert!(runtime.handle_back_button(), "Back goes no further");
    }
}

#[test]
fn a_button_on_the_page_rests_while_a_modal_is_open() {
    for (modal, role) in MODALS {
        let (pressed, open) = (Rc::new(Cell::new(0)), Signal::new(false));
        let root = {
            let (pressed, open) = (pressed.clone(), open.clone());
            Builder::new(move |_| {
                let pressed = pressed.clone();
                let button =
                    Button::new("Page").on_click(move || pressed.set(pressed.get() + 1));
                let button = Positioned::new(button).left(0.).top(0.);
                let inside = SizedBox::square(20.).into();
                let page = Stack::new([button]).fit(StackFit::Expand);
                modal(page.into(), inside, open.get(), &Rc::default())
            })
        };
        let root = Directionality::new(TextDirection::Ltr, root);
        let mut runtime = Runtime::new(root.into()).expect("runtime");
        let mut pressed_while = |shown: bool| {
            open.set(shown);
            let frame = |runtime: &mut Runtime| {
                let view = Constraints::tight(Size::new(400., 300.));
                runtime.run_frame(view).expect("frame");
            };
            frame(&mut runtime);
            pressed.set(0);
            click(&mut runtime, 10., 10.);
            frame(&mut runtime);
            pressed.get()
        };
        let counts = [false, true, false].map(&mut pressed_while);
        assert_eq!(counts, [1, 0, 1], "{role:?}");
    }
}

/// The system's Back, which Android sends as a key too.
#[test]
fn back_closes_the_topmost_modal_and_nothing_else() {
    for (outer, role) in MODALS {
        for (inner, inner_role) in MODALS {
            let depth = Signal::new(2);
            let (outer_changes, inner_changes) =
                (Rc::<Changes>::default(), Rc::<Changes>::default());
            let root = {
                let depth = depth.clone();
                let changes = (outer_changes.clone(), inner_changes.clone());
                Builder::new(move |_| {
                    let page = || SizedBox::new().width(400.).height(300.).into();
                    let inside = || SizedBox::square(20.).into();
                    let shown = depth.get();
                    let page = outer(page(), inside(), shown > 0, &changes.0);
                    inner(page, inside(), shown > 1, &changes.1)
                })
            };
            let root = Directionality::new(TextDirection::Ltr, root);
            let navigator = Navigator::new();
            navigator.push(Route::new("/", SizedBox::shrink()));
            navigator.push(Route::new("/page", root));
            let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).expect("runtime");
            let outlet = RouteOutlet::new(&navigator, &runtime.spawner().scope());
            let host = runtime.tree().root().expect("a root");
            runtime
                .register_builder(host, move || {
                    let outlet = Directionality::new(TextDirection::Ltr, outlet.widget());
                    Stack::new([outlet]).into()
                })
                .expect("the outlet mounts");
            let mut back = |shown: usize| {
                depth.set(shown);
                for _ in 0..2 {
                    let view = Constraints::tight(Size::new(400., 300.));
                    runtime.run_frame(view).expect("frame");
                }
                outer_changes.borrow_mut().clear();
                inner_changes.borrow_mut().clear();
                assert!(runtime.handle_back_button());
                let counts = [&outer_changes, &inner_changes].map(|all| all.borrow().len());
                (counts, navigator.can_pop())
            };
            let name = format!("{role:?} {inner_role:?}");
            assert_eq!(back(2), ([0, 1], true), "{name}");
            assert_eq!(back(1), ([1, 0], true), "{name}");
            assert_eq!(back(0), ([0, 0], false), "{name}: the page goes");
        }
    }
}

#[test]
fn a_field_that_asks_for_the_focus_gets_it() {
    for (modal, role) in MODALS {
        for autofocus in [true, false] {
            let (page, inside) = (FocusNode::new(), FocusNode::new());
            let open = Signal::new(false);
            let root = {
                let (page, inside, open) = (page.clone(), inside.clone(), open.clone());
                Builder::new(move |_| {
                    let stop =
                        |node: &FocusNode| Focus::new(SizedBox::square(20.)).node(node.clone());
                    let field = stop(&inside).autofocus(autofocus);
                    let inside = Column::new([stop(&FocusNode::new()), field]);
                    modal(
                        stop(&page).into(),
                        inside.into(),
                        open.get(),
                        &Rc::default(),
                    )
                })
            };
            let root = Directionality::new(TextDirection::Ltr, root);
            let mut runtime = Runtime::new(root.into()).expect("runtime");
            let mut frames = || {
                for _ in 0..2 {
                    let view = Constraints::tight(Size::new(400., 300.));
                    runtime.run_frame(view).expect("frame");
                }
            };
            frames();
            page.request_focus();
            frames();
            open.set(true);
            frames();
            if !autofocus {
                inside.request_focus();
                frames();
            }
            assert!(inside.has_primary_focus(), "{role:?} {autofocus}");
        }
    }
}
