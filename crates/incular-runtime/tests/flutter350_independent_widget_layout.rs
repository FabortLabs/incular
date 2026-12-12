use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::{Runtime, RuntimeWake, Signal};
use incular_widgets::{Focus, FocusNode, SizedBox, Stack, Widget};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[derive(Default)]
struct Wakes(AtomicUsize);

impl RuntimeWake for Wakes {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn mounting_and_pumping_an_independent_tree_does_not_schedule_the_visible_runtime() {
    let mut on = Runtime::new(SizedBox::shrink().into()).unwrap();
    let wakes = Arc::new(Wakes::default());
    on.set_wake_handler(wakes.clone());
    frame(&mut on);
    assert!(!on.frame_requested());
    assert_eq!(wakes.0.swap(0, Ordering::Relaxed), 0);

    let mut off = Runtime::new(SizedBox::shrink().into()).unwrap();
    frame(&mut off);
    assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
    assert!(!on.frame_requested());
}

fn instrument(counter: &Rc<Cell<u8>>, trigger: &Signal<u8>) -> Runtime {
    let counter = counter.clone();
    let trigger = trigger.clone();
    Runtime::new(Widget::stateful_builder(Rc::new(Cell::new(0)), move |_| {
        counter.set(counter.get() + 1);
        let value = trigger.get();
        Widget::box_(Size::new(2., 2.), Color::rgba(value, 0, 0, 255))
    }))
    .unwrap()
}

#[test]
fn two_pending_builds_only_run_in_their_own_frame_in_both_orders() {
    let (one, two) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (t1, t2) = (Signal::new(0), Signal::new(0));
    let counts = || (one.get(), two.get());
    assert_eq!(counts(), (0, 0));
    let mut on = instrument(&one, &t1);
    frame(&mut on);
    assert_eq!(counts(), (1, 0));
    let mut off = instrument(&two, &t2);
    frame(&mut off);
    assert_eq!(counts(), (1, 1));

    t1.set(1);
    t2.set(1);
    assert_eq!(counts(), (1, 1));
    frame(&mut on);
    assert_eq!(counts(), (2, 1));
    frame(&mut off);
    assert_eq!(counts(), (2, 2));

    t1.set(2);
    t2.set(2);
    assert_eq!(counts(), (2, 2));
    frame(&mut off);
    assert_eq!(counts(), (2, 3));
    frame(&mut on);
    assert_eq!(counts(), (3, 3));
}

#[test]
fn both_independent_runtimes_can_hold_primary_focus_without_crosstalk() {
    let (one, two) = (FocusNode::new(), FocusNode::new());
    let private_tree = |node: &FocusNode| {
        Runtime::new(
            Focus::new(SizedBox::new().width(20.).height(20.))
                .node(node.clone())
                .autofocus(true)
                .into(),
        )
        .unwrap()
    };
    let mut on = private_tree(&one);
    frame(&mut on);
    let mut off = private_tree(&two);
    frame(&mut off);
    frame(&mut on);
    frame(&mut off);
    assert!(one.has_primary_focus());
    assert!(two.has_primary_focus());
    drop(off);
    assert!(one.has_primary_focus());
}

struct MountedResource(Rc<RefCell<Vec<&'static str>>>);

impl Drop for MountedResource {
    fn drop(&mut self) {
        self.0.borrow_mut().push("disposed");
    }
}

#[test]
fn clearing_an_offscreen_parent_drops_its_mounted_child_without_retiring_the_root() {
    let states = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::stateful_builder(Rc::new(Cell::new(0)), {
        let states = states.clone();
        let owner = std::cell::OnceCell::new();
        move |_| {
            owner.get_or_init(|| {
                states.borrow_mut().push("initialized");
                MountedResource(states.clone())
            });
            SizedBox::new().width(4.).height(7.).into()
        }
    });
    let mut runtime = Runtime::new(Stack::new([child]).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(*states.borrow(), ["initialized"]);
    let root = runtime.tree().root().unwrap();
    assert_eq!(runtime.tree().children(root).unwrap().len(), 1);
    runtime
        .schedule_update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().root(), Some(root));
    assert!(runtime.tree().children(root).unwrap().is_empty());
    assert_eq!(*states.borrow(), ["initialized", "disposed"]);
    frame(&mut runtime);
    assert_eq!(*states.borrow(), ["initialized", "disposed"]);
}
