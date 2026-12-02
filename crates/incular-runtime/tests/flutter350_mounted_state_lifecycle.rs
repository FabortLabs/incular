//! Mounted counterparts to the pinned Flutter State lifecycle registrations.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Builder, Directionality, StateSetter, StatefulBuilder, Text, View, Widget};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn labels(runtime: &Runtime, text: &str) -> usize {
    runtime
        .tree()
        .semantics()
        .iter()
        .filter(|(_, node)| node.label.as_deref() == Some(text))
        .count()
}

#[derive(Default)]
struct RetainedText {
    text: Cell<Option<&'static str>>,
    replacements: Cell<usize>,
    setter_calls: Cell<usize>,
    builds: Cell<usize>,
}

#[test]
fn updating_a_retained_builder_can_synchronously_refresh_its_owned_text_once() {
    let state = Rc::new(RetainedText::default());
    let scene = |input| {
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(StatefulBuilder::new({
                let state = state.clone();
                move |_, setter| {
                    state.builds.set(state.builds.get() + 1);
                    match state.text.get() {
                        None => state.text.set(Some(input)),
                        Some(previous) if previous != input => {
                            state.replacements.set(state.replacements.get() + 1);
                            assert!(setter.set_state(|| state.text.set(Some(input))));
                            state.setter_calls.set(state.setter_calls.get() + 1);
                        }
                        _ => {}
                    }
                    Text::new(state.text.get().unwrap()).into()
                }
            }))
            .with_key("retained text"),
        )
        .into()
    };

    let mut runtime = Runtime::new(scene("hello")).unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    let id = runtime
        .tree()
        .element_with_key(&"retained text".into())
        .unwrap();
    assert_eq!(
        (labels(&runtime, "hello"), labels(&runtime, "world")),
        (1, 0)
    );
    assert_eq!(
        (
            state.replacements.get(),
            state.setter_calls.get(),
            state.builds.get()
        ),
        (0, 0, 1)
    );

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene("world")).unwrap();
    frame(&mut runtime);
    assert_eq!(
        (labels(&runtime, "hello"), labels(&runtime, "world")),
        (0, 1)
    );
    assert_eq!(
        runtime.tree().element_with_key(&"retained text".into()),
        Some(id)
    );
    assert_eq!(
        (
            state.replacements.get(),
            state.setter_calls.get(),
            state.builds.get()
        ),
        (1, 1, 2)
    );
    frame(&mut runtime);
    assert_eq!(
        state.builds.get(),
        2,
        "the setter must not queue a second build"
    );
}

#[test]
fn a_stateful_builder_can_walk_its_mounted_ancestors_on_its_first_invocation() {
    let ancestors = Rc::new(RefCell::new(Vec::new()));
    let child = StatefulBuilder::new({
        let ancestors = ancestors.clone();
        move |context, setter| {
            assert!(setter.is_mounted());
            let mut ancestors = ancestors.borrow_mut();
            assert!(ancestors.is_empty(), "initial build runs once");
            context.visit_ancestor_elements(|_, widget| {
                for label in ["parent", "view", "root"] {
                    if widget.key() == Some(&label.into()) {
                        ancestors.push(label);
                    }
                }
                true
            });
            Text::new("child").text_direction(TextDirection::Ltr).into()
        }
    });
    let child: Widget = child.into();
    let parent = Widget::from(Builder::new(move |_| child.clone())).with_key("parent");
    let view = Widget::from(View::primary(parent)).with_key("view");
    let root = Widget::from(Builder::new(move |_| view.clone())).with_key("root");
    let mut runtime = Runtime::new(root).unwrap();
    frame(&mut runtime);
    assert_eq!(*ancestors.borrow(), ["parent", "view", "root"]);
    frame(&mut runtime);
}

#[derive(Default)]
struct Trace {
    input: Cell<Option<i32>>,
    direction: Cell<Option<TextDirection>>,
    counts: Cell<[usize; 4]>,
    setter: RefCell<Option<StateSetter>>,
}

#[test]
fn same_build_state_updates_coalesce_across_replacement_dirty_and_dependency_frames() {
    // Build, first invocation, direction change, descriptor input change.
    let trace = Rc::new(Trace::default());
    let descriptor = |value| {
        Widget::from(StatefulBuilder::new({
            let trace = trace.clone();
            move |context, setter| {
                trace
                    .setter
                    .borrow_mut()
                    .get_or_insert_with(|| setter.clone());
                let direction = Directionality::of(context);
                let previous = trace.input.replace(Some(value));
                let last_direction = trace.direction.replace(Some(direction));
                let bump = |i: usize| {
                    assert!(setter.set_state(|| {
                        let mut counts = trace.counts.get();
                        counts[i] += 1;
                        trace.counts.set(counts);
                    }));
                };
                if previous.is_none() {
                    bump(1);
                }
                if last_direction != Some(direction) {
                    bump(2);
                }
                if previous.is_some_and(|previous| previous != value) {
                    bump(3);
                }
                bump(0);
                Text::new(format!("{value}: {direction:?}")).into()
            }
        }))
        .with_key("observed builder")
    };
    let initial = Widget::from(Directionality::new(TextDirection::Ltr, descriptor(1)));
    let mut runtime = Runtime::new(initial).unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    assert_eq!(trace.counts.get(), [1, 1, 1, 0]);
    assert_eq!(labels(&runtime, "1: Ltr"), 1);

    let root = runtime.tree().root().unwrap();
    let child = descriptor(2);
    runtime
        .schedule_update(
            root,
            Directionality::new(TextDirection::Ltr, child.clone()).into(),
        )
        .unwrap();
    frame(&mut runtime);
    assert_eq!(trace.counts.get(), [2, 1, 1, 1]);
    assert_eq!(labels(&runtime, "2: Ltr"), 1);

    assert!(trace.setter.borrow().as_ref().unwrap().set_state(|| {}));
    frame(&mut runtime);
    assert_eq!(trace.counts.get(), [3, 1, 1, 1]);

    runtime
        .schedule_update(root, Directionality::new(TextDirection::Rtl, child).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(trace.counts.get(), [4, 1, 2, 1]);
    assert_eq!(labels(&runtime, "2: Rtl"), 1);
    frame(&mut runtime);
    assert_eq!(trace.counts.get(), [4, 1, 2, 1]);
}

#[test]
fn duplicate_explicit_build_scheduling_is_coalesced_for_the_same_live_element() {
    let text = |label| Widget::from(Text::new(label).text_direction(TextDirection::Ltr));
    let mut runtime = Runtime::new(text("initial")).unwrap();
    frame(&mut runtime);
    let element = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(element);
    assert!(!runtime.tree().is_build_dirty(element));
    assert_eq!(labels(&runtime, "initial"), 1);
    let before = runtime.tree().diagnostics();

    runtime
        .schedule_update(element, text("superseded"))
        .unwrap();
    assert!(runtime.tree().is_build_dirty(element));
    runtime.schedule_update(element, text("latest")).unwrap();
    assert!(runtime.tree().is_build_dirty(element));
    assert!(runtime.frame_requested());
    let queued = runtime.tree().diagnostics();
    assert_eq!(
        queued.dirty_queue_insertions - before.dirty_queue_insertions,
        1
    );
    assert_eq!(
        queued.dirty_queue_deduplicated - before.dirty_queue_deduplicated,
        1
    );
    assert_eq!(labels(&runtime, "superseded"), 0);

    let (_, stats) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(stats.updated_elements, 1);
    assert_eq!(stats.rebuilt_elements, 1);
    assert_eq!(runtime.tree().root(), Some(element));
    assert_eq!(runtime.tree().render_id(element), render);
    assert_eq!(labels(&runtime, "latest"), 1);
    assert_eq!(labels(&runtime, "superseded"), 0);
    assert!(!runtime.tree().is_build_dirty(element));
    assert!(!runtime.frame_requested());
}
