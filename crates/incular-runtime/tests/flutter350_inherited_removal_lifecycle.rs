//! Flutter 3.50.0 framework_test.dart:1448, inherited changes and keyed removal.

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    GlobalKey, GlobalKeyLifecyclePhase as Phase, SizedBox, Widget, internal::Key,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct InheritedCounter(u32);

struct Retained {
    serial: usize,
    drop_count: Rc<Cell<usize>>,
}

impl Drop for Retained {
    fn drop(&mut self) {
        self.drop_count.set(self.drop_count.get() + 1);
    }
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn a_removed_state_never_builds_again_for_dirty_inherited_data() {
    let build_count = Rc::new(RefCell::new(Vec::new()));
    let created = Rc::new(Cell::new(0));
    let drop_count = Rc::new(Cell::new(0));
    let key = GlobalKey::new();
    let stateful = Widget::with_mounted_value(
        {
            let created = created.clone();
            let drop_count = drop_count.clone();
            move || {
                created.set(created.get() + 1);
                Retained {
                    serial: created.get(),
                    drop_count: drop_count.clone(),
                }
            }
        },
        {
            let build_count = build_count.clone();
            move |state, context| {
                let value = context.depend_on::<InheritedCounter>().unwrap();
                build_count.borrow_mut().push((value.0, state.serial));
                SizedBox::new().into()
            }
        },
    )
    .with_key(key);
    let content = |value, nested, present| {
        let child = match (present, nested) {
            (true, true) => SizedBox::new().child(stateful.clone()).into(),
            (true, false) => stateful.clone(),
            (false, _) => SizedBox::new().into(),
        };
        Widget::environment_scope_with_notification(InheritedCounter(value), child, |a, b| a != b)
    };
    let mut runtime = Runtime::new(content(1, false, true)).unwrap();
    runtime.tree_mut().set_global_key_lifecycle_tracing(true);
    frame(&mut runtime);
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let id = tree.element_with_key(&Key::Global(key)).unwrap();
    assert_eq!(*build_count.borrow(), [(1, 1)]);

    for (value, nested, expected) in [
        (2, false, &[][..]),
        (3, true, &[Phase::Deactivated, Phase::Adopted][..]),
    ] {
        runtime
            .schedule_update(root, content(value, nested, true))
            .unwrap();
        frame(&mut runtime);
        assert_eq!(runtime.tree().element_with_key(&Key::Global(key)), Some(id));
        assert_eq!(build_count.borrow().last(), Some(&(value, 1)));
        assert_eq!(build_count.borrow().len(), value as usize);
        let trace = runtime.tree_mut().take_global_key_lifecycle_trace();
        assert_eq!(
            trace
                .events
                .iter()
                .map(|event| event.phase)
                .collect::<Vec<_>>(),
            expected
        );
    }

    runtime
        .schedule_update(root, content(4, true, false))
        .unwrap();
    frame(&mut runtime);
    let trace = runtime.tree_mut().take_global_key_lifecycle_trace();
    assert_eq!(
        trace
            .events
            .iter()
            .map(|event| event.phase)
            .collect::<Vec<_>>(),
        [Phase::Deactivated, Phase::Discarded]
    );
    assert_eq!(runtime.tree().element_with_key(&Key::Global(key)), None);
    assert_eq!(*build_count.borrow(), [(1, 1), (2, 1), (3, 1)]);
    assert_eq!((created.get(), drop_count.get()), (1, 1));
}

#[test]
fn a_mounted_state_still_runs_its_normal_disposal_once() {
    use incular_widgets::Column;

    let drops = Rc::new(Cell::new(0));
    let child = Widget::with_mounted_value(
        {
            let drops = drops.clone();
            move || Retained {
                serial: 1,
                drop_count: drops.clone(),
            }
        },
        |_, _| SizedBox::new().into(),
    );
    let mut runtime = Runtime::new(Column::new([child]).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(drops.get(), 0);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, Column::new(Vec::<Widget>::new()).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(drops.get(), 1);
    frame(&mut runtime);
    assert_eq!(drops.get(), 1);
    drop(runtime);
    assert_eq!(drops.get(), 1);
}
