//! Retained-key lifecycle and inherited dependency removal in framework_test.dart.
use std::{cell::RefCell, collections::HashSet, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, ColoredBox, Column, Directionality, GlobalKey, GlobalKeyLifecyclePhase as Phase,
    InheritedModel, InheritedModelData, SizedBox, Text, Widget, internal::Key,
};

fn scene(children: impl IntoIterator<Item = Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Column::new(children)).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn publish(runtime: &mut Runtime, next: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), next)
        .unwrap();
    frame(runtime);
}

struct Probe(Rc<RefCell<Vec<&'static str>>>);

impl Drop for Probe {
    fn drop(&mut self) {
        self.0.borrow_mut().push("dispose");
    }
}

fn child(trace: &Rc<RefCell<Vec<&'static str>>>, key: Option<GlobalKey>) -> Widget {
    let trace = trace.clone();
    let widget = Widget::with_mounted_value(
        move || {
            trace.borrow_mut().push("init");
            Probe(trace.clone())
        },
        |state, _| {
            state.0.borrow_mut().push("build");
            Text::new("probe").into()
        },
    );
    match key {
        Some(key) => widget.with_key(key),
        None => widget,
    }
}

fn wrapped(child: Widget) -> Widget {
    ColoredBox::new(Color::TRANSPARENT, child).into()
}

fn phases(runtime: &mut Runtime) -> Vec<Phase> {
    runtime
        .tree_mut()
        .take_global_key_lifecycle_trace()
        .events
        .into_iter()
        .map(|event| event.phase)
        .collect()
}

#[test]
fn keyed_reparenting_parks_and_adopts_where_an_unkeyed_state_restarts() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = Runtime::new(scene([child(&log, None)])).unwrap();
    runtime.tree_mut().set_global_key_lifecycle_tracing(true);
    frame(&mut runtime);
    assert_eq!(log.take(), ["init", "build"]);
    assert!(phases(&mut runtime).is_empty());

    publish(&mut runtime, scene([wrapped(child(&log, None))]));
    assert_eq!(log.take(), ["dispose", "init", "build"]);
    assert!(phases(&mut runtime).is_empty());
    publish(&mut runtime, scene([Widget::from(SizedBox::shrink())]));
    assert_eq!(log.take(), ["dispose"]);

    let key = GlobalKey::new();
    let key_value = Key::Global(key);
    publish(&mut runtime, scene([child(&log, Some(key))]));
    let element = runtime.tree().element_with_key(&key_value).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    assert_eq!(log.take(), ["init", "build"]);

    publish(&mut runtime, scene([wrapped(child(&log, Some(key)))]));
    assert_eq!(runtime.tree().element_with_key(&key_value), Some(element));
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(phases(&mut runtime), [Phase::Deactivated, Phase::Adopted]);
    assert_eq!(log.take(), ["build"]);

    publish(&mut runtime, scene([Widget::from(SizedBox::shrink())]));
    assert_eq!(runtime.tree().element_with_key(&key_value), None);
    assert_eq!(runtime.tree().render_size(render), None);
    assert_eq!(phases(&mut runtime), [Phase::Deactivated, Phase::Discarded]);
    assert_eq!(log.take(), ["dispose"]);
}

struct TracedProvider {
    value: u8,
    notifications: Rc<RefCell<Vec<&'static str>>>,
}

impl InheritedModelData for TracedProvider {
    type Aspect = &'static str;

    fn update_should_notify(&self, old: &Self) -> bool {
        self.value != old.value
    }

    fn update_should_notify_dependent(&self, _: &Self, aspects: &HashSet<Self::Aspect>) -> bool {
        self.notifications
            .borrow_mut()
            .extend(aspects.iter().copied());
        true
    }
}

#[test]
fn a_removed_inherited_reader_is_not_consulted_on_later_provider_changes() {
    let notifications = Rc::new(RefCell::new(Vec::new()));
    let builds = Rc::new(RefCell::new(Vec::new()));
    let reader = |aspect| {
        let builds = builds.clone();
        Widget::from(Builder::new(move |context| {
            let provider = InheritedModel::<TracedProvider>::inherit_from(context, Some(aspect))
                .expect("mounted provider");
            builds.borrow_mut().push((aspect, provider.value));
            SizedBox::shrink().into()
        }))
        .with_key(aspect)
    };
    let removed = reader("removed");
    let kept = reader("kept");
    let view = |value, include| {
        let children = if include {
            vec![removed.clone(), kept.clone()]
        } else {
            vec![kept.clone()]
        };
        scene([InheritedModel::new(
            TracedProvider {
                value,
                notifications: notifications.clone(),
            },
            Column::new(children),
        )
        .into()])
    };
    let mut runtime = Runtime::new(view(0, true)).unwrap();
    frame(&mut runtime);
    assert_eq!(*builds.borrow(), [("removed", 0), ("kept", 0)]);
    assert!(notifications.borrow().is_empty());

    publish(&mut runtime, view(0, false));
    assert_eq!(runtime.tree().element_with_key(&"removed".into()), None);
    assert!(notifications.borrow().is_empty());

    publish(&mut runtime, view(1, false));
    assert_eq!(*notifications.borrow(), ["kept"]);
    assert_eq!(*builds.borrow(), [("removed", 0), ("kept", 0), ("kept", 1)]);
}
