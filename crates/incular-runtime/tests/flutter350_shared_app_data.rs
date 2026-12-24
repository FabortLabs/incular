use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Center, Column, Directionality, GestureDetector, HitTestBehavior, SharedAppData, Text,
    TextDirection, Widget, WidgetsApp,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const CORNER: Offset = Offset::new(10., 10.);

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn mount(widget: Widget) -> Runtime {
    let mut runtime = Runtime::new(widget).unwrap();
    frame(&mut runtime);
    runtime
}

fn tap(runtime: &mut Runtime, position: Offset) {
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons,
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        });
    }
    frame(runtime);
}

fn label_count(runtime: &Runtime, label: &str) -> usize {
    runtime
        .tree()
        .semantics()
        .iter()
        // The gesture detector's node has the text of both readers.
        .flat_map(|(_, node)| node.label.as_deref().unwrap_or_default().split('\n'))
        .filter(|part| *part == label)
        .count()
}

fn reader(key: &'static str, builds: Rc<Cell<usize>>) -> Widget {
    Builder::new(move |context| {
        builds.set(builds.get() + 1);
        Text::new(SharedAppData::get_value(context, key, || "null")).into()
    })
    .into()
}

/// shared_app_data_test.dart:9
#[test]
fn clicks_notify_only_readers_of_each_changed_key() {
    type Changes = Vec<(&'static str, &'static str)>;

    let counts: [Rc<Cell<usize>>; 3] = Default::default();
    let changes = Rc::new(RefCell::new(Changes::new()));
    let content = Builder::new({
        let counts = counts.clone();
        let changes = changes.clone();
        move |context| {
            counts[0].set(counts[0].get() + 1);
            let store = SharedAppData::of(context).unwrap();
            let changes = changes.clone();
            GestureDetector::new(Column::new([
                reader("child1", counts[1].clone()),
                reader("child2", counts[2].clone()),
            ]))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move || {
                for (key, value) in changes.borrow().iter().copied() {
                    store.set_value(key, value);
                }
            })
            .into()
        }
    });
    let mut runtime =
        mount(Directionality::new(TextDirection::Ltr, SharedAppData::new(content)).into());
    let actual = || counts.each_ref().map(|count| count.get());
    assert_eq!(actual(), [1, 1, 1]);
    assert_eq!(label_count(&runtime, "null"), 2);

    for (updates, expected, labels) in [
        (&[("child1", "child1")][..], [1, 2, 1], [1, 1, 0]),
        (&[("child2", "child2")], [1, 2, 2], [0, 1, 1]),
        (
            &[("child1", "child1"), ("child2", "child2")],
            [1, 2, 2],
            [0, 1, 1],
        ),
        (&[("child1", "null")], [1, 3, 2], [1, 0, 1]),
        (&[("child2", "null")], [1, 3, 3], [2, 0, 0]),
    ] {
        *changes.borrow_mut() = updates.to_vec();
        tap(&mut runtime, CORNER);
        assert_eq!(actual(), expected);
        assert_eq!(
            ["null", "child1", "child2"].map(|label| label_count(&runtime, label)),
            labels
        );
    }
}

/// shared_app_data_test.dart:131
#[test]
fn a_widgets_app_supplies_shared_data_to_its_builder_without_manual_wrapping() {
    let counts: [Rc<Cell<usize>>; 2] = Default::default();
    let app = WidgetsApp::empty()
        .builder({
            let counts = counts.clone();
            move |_| {
                let counts = counts.clone();
                Builder::new(move |context| {
                    counts[0].set(counts[0].get() + 1);
                    let store = SharedAppData::of(context).expect("automatic application store");
                    GestureDetector::new(Center::new(reader("label", counts[1].clone())))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || store.set_value("label", "child"))
                        .into()
                })
                .into()
            }
        })
        .checked_mode_banner(false);
    let mut runtime = mount(app.into());
    assert_eq!(label_count(&runtime, "null"), 1);
    assert_eq!(counts.each_ref().map(|count| count.get()), [1, 1]);
    tap(&mut runtime, CORNER);
    assert_eq!(label_count(&runtime, "child"), 1);
    assert_eq!(counts.each_ref().map(|count| count.get()), [1, 2]);
}

/// shared_app_data_test.dart:171
#[test]
fn an_inner_shared_data_scope_shadows_the_app_store_during_real_taps() {
    let taps: [Rc<Cell<usize>>; 2] = Default::default();
    let app = WidgetsApp::empty()
        .builder({
            let taps = taps.clone();
            move |_| {
                let taps = taps.clone();
                Builder::new(move |context| {
                    let outer = SharedAppData::of(context).expect("automatic application store");
                    let inner_taps = taps[1].clone();
                    let outer_taps = taps[0].clone();
                    let inner = Builder::new(move |context| {
                        let inner = SharedAppData::of(context).unwrap();
                        let name = SharedAppData::get_value(context, "label", || "null");
                        let inner_taps = inner_taps.clone();
                        GestureDetector::new(Text::new(name))
                            .behavior(HitTestBehavior::Opaque)
                            .on_tap(move || {
                                inner_taps.set(inner_taps.get() + 1);
                                inner.set_value("label", "child");
                            })
                            .into()
                    });
                    GestureDetector::new(Center::new(SharedAppData::new(inner)))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || {
                            outer_taps.set(outer_taps.get() + 1);
                            outer.set_value("label", "child");
                        })
                        .into()
                })
                .into()
            }
        })
        .checked_mode_banner(false);
    let mut runtime = mount(app.into());
    assert_eq!(label_count(&runtime, "null"), 1);
    tap(&mut runtime, CORNER);
    assert_eq!(taps.each_ref().map(|count| count.get()), [1, 0]);
    assert_eq!(label_count(&runtime, "null"), 1);
    tap(&mut runtime, Offset::new(400., 300.));
    assert_eq!(taps.each_ref().map(|count| count.get()), [1, 1]);
    assert_eq!(label_count(&runtime, "child"), 1);
}

#[test]
fn application_data_survives_live_locale_changes() {
    let seen = Rc::new(RefCell::new(None));
    let app = WidgetsApp::new(Builder::new({
        let seen = seen.clone();
        move |context| {
            *seen.borrow_mut() = SharedAppData::of(context);
            Text::new(SharedAppData::get_value(context, "label", || "null")).into()
        }
    }))
    .supported_locales(["en-US".parse().unwrap(), "en-GB".parse().unwrap()])
    .on_generate_title(ToString::to_string)
    .checked_mode_banner(false);
    let mut runtime = mount(app.into());
    let store = seen.borrow_mut().take().unwrap();
    store.set_value("label", "retained");
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "retained"), 1);

    runtime.set_environment(RuntimeEnvironment {
        locales: vec!["en-GB".parse().unwrap()],
        ..Default::default()
    });
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "retained"), 1);
}

#[test]
fn independent_mounts_of_the_same_scope_descriptor_do_not_share_values() {
    let stores = Rc::new(RefCell::new(Vec::new()));
    let root: Widget = SharedAppData::new(Builder::new({
        let stores = stores.clone();
        move |context| {
            stores
                .borrow_mut()
                .push(SharedAppData::of(context).unwrap());
            Text::new(SharedAppData::get_value(context, "label", || "null")).into()
        }
    }))
    .into();
    let root: Widget = Directionality::new(TextDirection::Ltr, root).into();
    let mut first = mount(root.clone());
    let mut second = mount(root);
    let first_store = stores.borrow()[0].clone();
    first_store.set_value("label", "only first");
    frame(&mut first);
    frame(&mut second);
    assert_eq!(label_count(&first, "only first"), 1);
    assert_eq!(label_count(&second, "only first"), 0);
    assert_eq!(label_count(&second, "null"), 1);
}

#[test]
fn equal_value_keys_share_a_cell_but_distinct_objects_do_not() {
    use incular_core::{ObjectKey, ValueKey};
    use incular_widgets::SharedAppDataKey;

    let first = SharedAppDataKey::from_key(ObjectKey::new(Rc::new(())));
    let second = SharedAppDataKey::from_key(ObjectKey::new(Rc::new(())));
    let builds = Rc::new(Cell::new(0));
    let seen = Rc::new(RefCell::new(None));
    let leaf = Builder::new({
        let builds = builds.clone();
        let seen = seen.clone();
        let first = first.clone();
        move |context| {
            let store = SharedAppData::of(context).unwrap();
            *seen.borrow_mut() = Some(store);
            builds.set(builds.get() + 1);
            let a = SharedAppData::get_value(context, first.clone(), || 1);
            let b = SharedAppData::get_value(context, second.clone(), || 2);
            let c = SharedAppData::get_value(
                context,
                SharedAppDataKey::from_key(ValueKey::new(42)),
                || 3,
            );
            Text::new(format!("{a}/{b}/{c}")).into()
        }
    });
    let mut runtime =
        mount(Directionality::new(TextDirection::Ltr, SharedAppData::new(leaf)).into());
    assert_eq!(label_count(&runtime, "1/2/3"), 1);
    let store = seen.borrow_mut().take().unwrap();
    store.set_value(SharedAppDataKey::from_key(ValueKey::new(42)), 4);
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "1/2/4"), 1);
    assert_eq!(builds.get(), 2);
    store.set_value(first, 8);
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "8/2/4"), 1);
    assert_eq!(builds.get(), 3);
}

#[test]
fn null_initializes_each_read_until_a_value_is_set() {
    let counts: [Rc<Cell<usize>>; 2] = Default::default();
    let seen = Rc::new(RefCell::new(None));
    let child = Builder::new({
        let counts = counts.clone();
        let seen = seen.clone();
        move |context| {
            *seen.borrow_mut() = SharedAppData::of(context);
            counts[0].set(counts[0].get() + 1);
            let init = || {
                counts[1].set(counts[1].get() + 1);
                None::<i32>
            };
            let label = |value: Option<i32>| {
                value.map_or_else(|| "null".to_owned(), |value| value.to_string())
            };
            let once = label(SharedAppData::get_nullable_value(context, "nullable", init));
            let twice = label(SharedAppData::get_nullable_value(context, "nullable", init));
            Text::new(format!("{once}/{twice}")).into()
        }
    });
    let mut runtime =
        mount(Directionality::new(TextDirection::Ltr, SharedAppData::new(child)).into());
    let counts = || counts.each_ref().map(|count| count.get());
    assert_eq!(label_count(&runtime, "null/null"), 1);
    assert_eq!(counts(), [1, 2]);
    let store = seen.borrow_mut().take().unwrap();
    store.set_nullable_value("nullable", Some(7));
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "7/7"), 1);
    assert_eq!(counts(), [2, 2]);

    store.set_nullable_value::<i32>("nullable", None);
    frame(&mut runtime);
    assert_eq!(label_count(&runtime, "null/null"), 1);
    assert_eq!(counts(), [3, 4]);
    store.set_nullable_value::<i32>("nullable", None);
    frame(&mut runtime);
    assert_eq!(counts(), [3, 4]);
}
