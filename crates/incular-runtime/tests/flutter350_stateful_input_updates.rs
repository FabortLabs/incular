//! Exact Flutter StateSetter sequences from real mounted pointer events.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, GestureDetector, HitTestBehavior, Listener, StateSetter, StatefulBuilder, Text, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn text(label: &str) -> Text {
    Text::new(label).text_direction(TextDirection::Ltr)
}

fn position(runtime: &Runtime, key: &str) -> Offset {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    let rect = tree.element_bounds(id).unwrap();
    rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
}

fn pointer(runtime: &mut Runtime, phase: PointerPhase, position: Offset) {
    let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
}

#[test]
fn a_pointer_down_can_rebuild_both_nested_state_owners_without_rebuilding_outer() {
    let builds = Rc::new(RefCell::new(Vec::new()));
    let inside = Widget::from(StatefulBuilder::new({
        let builds = builds.clone();
        move |_, set_state| {
            builds.borrow_mut().push("inside");
            Listener::new(Widget::from(text("INSIDE")).with_key("inside target"))
                .on_pointer_down(move |_| {
                    assert!(set_state.set_state(|| {}));
                })
                .into()
        }
    }));
    let middle = Widget::from(StatefulBuilder::new({
        let builds = builds.clone();
        move |_, set_state| {
            builds.borrow_mut().push("middle");
            Listener::new(inside.clone())
                .on_pointer_down(move |_| {
                    assert!(set_state.set_state(|| {}));
                })
                .into()
        }
    }));
    let outer = Builder::new({
        let builds = builds.clone();
        move |_| {
            builds.borrow_mut().push("outside");
            middle.clone()
        }
    });
    let mut runtime = Runtime::new(outer.into()).unwrap();
    frame(&mut runtime);
    let initial = builds.take();
    assert_eq!(initial, ["outside", "middle", "inside"]);

    let target = position(&runtime, "inside target");
    pointer(&mut runtime, PointerPhase::Down, target);
    frame(&mut runtime);
    assert_eq!(builds.take(), ["middle", "inside"]);
    pointer(&mut runtime, PointerPhase::Up, target);
    frame(&mut runtime);
    assert!(builds.take().is_empty());
}

#[test]
fn a_tap_rebuilds_the_stateful_branch_but_not_outer_or_retained_inner_builders() {
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let value = Rc::new(Cell::new(0));
    let inner: Widget = Builder::new({
        let log = log.clone();
        move |_| {
            log.borrow_mut().push("inner".into());
            Widget::from(text("inner")).with_key("inner target")
        }
    })
    .into();
    let root = Builder::new({
        let log = log.clone();
        let value = value.clone();
        move |_| {
            log.borrow_mut().push("outer".into());
            StatefulBuilder::new({
                let log = log.clone();
                let value = value.clone();
                let inner = inner.clone();
                move |_, set_state| {
                    log.borrow_mut().push("stateful".into());
                    let middle = Builder::new({
                        let log = log.clone();
                        let value = value.clone();
                        let inner = inner.clone();
                        move |_| {
                            log.borrow_mut().push(format!("middle {}", value.get()));
                            inner.clone()
                        }
                    });
                    GestureDetector::new(middle)
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap({
                            let value = value.clone();
                            move || {
                                assert!(set_state.set_state(|| value.set(value.get() + 1)));
                            }
                        })
                        .into()
                }
            })
            .into()
        }
    });
    let mut runtime = Runtime::new(root.into()).unwrap();
    frame(&mut runtime);
    let target = position(&runtime, "inner target");
    log.borrow_mut().push("---".into());
    pointer(&mut runtime, PointerPhase::Down, target);
    pointer(&mut runtime, PointerPhase::Up, target);
    frame(&mut runtime);
    log.borrow_mut().push("---".into());
    assert_eq!(
        *log.borrow(),
        [
            "outer", "stateful", "middle 0", "inner", "---", "stateful", "middle 1", "---"
        ]
    );
    assert_eq!(value.get(), 1);
}

#[test]
fn switching_a_nested_wrapper_after_identical_root_pumps_keeps_the_leaf_visible() {
    let wrapped = Rc::new(Cell::new(false));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let leaf: Widget =
        StatefulBuilder::new(|_, _| Widget::from(text("leaf")).with_key("leaf label")).into();
    let original: Widget = Builder::new(move |_| leaf.clone()).into();
    let scene: Widget = StatefulBuilder::new({
        let setter = setter.clone();
        let wrapped = wrapped.clone();
        move |_, set_state| {
            setter.replace(Some(set_state));
            if wrapped.get() {
                let child = original.clone();
                Builder::new(move |_| child.clone()).into()
            } else {
                original.clone()
            }
        }
    })
    .into();
    let mut runtime = Runtime::new(scene.clone()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene).unwrap();
    frame(&mut runtime);
    let before = position(&runtime, "leaf label");
    let handle = setter.borrow().as_ref().unwrap().clone();
    assert!(handle.set_state(|| wrapped.set(true)));
    frame(&mut runtime);
    assert_eq!(position(&runtime, "leaf label"), before);
    assert!(handle.is_mounted());
    runtime.tree().verify_invariants().unwrap();
}
