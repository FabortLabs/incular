//! Mounted state and current descriptor data must stay independent.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{ColoredBox, Column, Directionality, GlobalKey, SizedBox, Text, Widget};

const BLUE: Color = Color::rgba(0, 0, 255, 255);
const GREEN: Color = Color::rgba(0, 255, 0, 255);

#[derive(Debug, PartialEq, Eq)]
struct Sample {
    text: &'static str,
    persistent: u8,
    synced: u8,
    updates: u32,
}

#[derive(Default)]
struct Trace {
    builds: RefCell<Vec<Sample>>,
    disposed: RefCell<Vec<u8>>,
}

struct Mounted {
    persistent: u8,
    synced: Cell<u8>,
    builds: Cell<u32>,
    trace: Rc<Trace>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.trace.disposed.borrow_mut().push(self.persistent);
    }
}

fn descriptor(trace: &Rc<Trace>, text: &'static str, persistent: u8, synced: u8) -> Widget {
    Widget::with_mounted_value(
        {
            let trace = trace.clone();
            move || Mounted {
                persistent,
                synced: Cell::new(synced),
                builds: Cell::new(0),
                trace: trace.clone(),
            }
        },
        move |state, _| {
            state.synced.set(synced);
            let updates = state.builds.get();
            state.builds.set(updates + 1);
            state.trace.builds.borrow_mut().push(Sample {
                text,
                persistent: state.persistent,
                synced: state.synced.get(),
                updates,
            });
            Text::new(format!(
                "{text}:{:02x}:{:02x}",
                state.persistent,
                state.synced.get()
            ))
            .into()
        },
    )
}

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn mounted(child: impl Into<Widget>) -> Runtime {
    let mut runtime = Runtime::new(scene(child)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    runtime
}

fn publish(runtime: &mut Runtime, child: impl Into<Widget>) {
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(child)).unwrap();
    frame(runtime);
}

fn labels(runtime: &Runtime) -> Vec<String> {
    let mut labels: Vec<_> = runtime
        .tree()
        .semantics()
        .iter()
        .filter_map(|(_, node)| node.label.clone())
        .collect();
    labels.sort();
    labels
}

fn two_proxies(child: impl Into<Widget>) -> ColoredBox {
    ColoredBox::new(BLUE, ColoredBox::new(BLUE, child))
}

#[test]
fn a_new_descriptor_in_the_same_slot_does_not_replace_persistent_state() {
    let trace = Rc::new(Trace::default());
    let mut runtime = mounted(two_proxies(descriptor(&trace, "state", 1, 0)));
    assert_eq!(labels(&runtime), ["state:01:00"]);
    publish(&mut runtime, two_proxies(descriptor(&trace, "state", 2, 0)));
    assert_eq!(labels(&runtime), ["state:01:00"]);
    assert_eq!(
        *trace.builds.borrow(),
        [
            Sample {
                text: "state",
                persistent: 1,
                synced: 0,
                updates: 0
            },
            Sample {
                text: "state",
                persistent: 1,
                synced: 0,
                updates: 1
            },
        ]
    );
    assert!(trace.disposed.borrow().is_empty());
    frame(&mut runtime);
    assert_eq!(trace.builds.borrow().len(), 2);
    publish(&mut runtime, SizedBox::shrink());
    assert_eq!(*trace.disposed.borrow(), [1]);
}

#[test]
fn removing_a_proxy_remounts_the_unkeyed_child_with_its_new_initial_state() {
    let trace = Rc::new(Trace::default());
    let mut runtime = mounted(two_proxies(descriptor(&trace, "state", 10, 0)));
    assert_eq!(labels(&runtime), ["state:0a:00"]);
    publish(
        &mut runtime,
        ColoredBox::new(GREEN, descriptor(&trace, "state", 11, 0)),
    );
    assert_eq!(labels(&runtime), ["state:0b:00"]);
    assert_eq!(
        *trace.builds.borrow(),
        [
            Sample {
                text: "state",
                persistent: 10,
                synced: 0,
                updates: 0
            },
            Sample {
                text: "state",
                persistent: 11,
                synced: 0,
                updates: 0
            },
        ]
    );
    assert_eq!(*trace.disposed.borrow(), [10]);
}

#[test]
fn swapping_immutable_descriptors_changes_current_data_but_not_the_keyed_slots_state() {
    let trace = Rc::new(Trace::default());
    let a = descriptor(&trace, "apple", 0x61, 0x41);
    let b = descriptor(&trace, "banana", 0x62, 0x42);
    let ka = GlobalKey::new();
    let kb = GlobalKey::new();
    let column = |first: Widget, second: Widget| {
        Column::new([
            Widget::from(ColoredBox::new(Color::TRANSPARENT, first)).with_key(ka),
            Widget::from(ColoredBox::new(Color::TRANSPARENT, second)).with_key(kb),
        ])
    };
    let mut runtime = mounted(Column::new(Vec::<Widget>::new()));
    publish(&mut runtime, column(a.clone(), b.clone()));
    assert_eq!(labels(&runtime), ["apple:61:41", "banana:62:42"]);
    publish(&mut runtime, column(a.clone(), b.clone()));
    assert_eq!(labels(&runtime), ["apple:61:41", "banana:62:42"]);
    assert_eq!(
        trace.builds.borrow().len(),
        2,
        "identical descriptors stay cached"
    );
    publish(&mut runtime, column(b, a));
    assert_eq!(labels(&runtime), ["apple:62:41", "banana:61:42"]);
    assert_eq!(
        *trace.builds.borrow(),
        [
            Sample {
                text: "apple",
                persistent: 0x61,
                synced: 0x41,
                updates: 0
            },
            Sample {
                text: "banana",
                persistent: 0x62,
                synced: 0x42,
                updates: 0
            },
            Sample {
                text: "banana",
                persistent: 0x61,
                synced: 0x42,
                updates: 1
            },
            Sample {
                text: "apple",
                persistent: 0x62,
                synced: 0x41,
                updates: 1
            },
        ]
    );
    assert!(trace.disposed.borrow().is_empty());
}
