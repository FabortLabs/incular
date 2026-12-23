//! Mounted state identity while global keys move between real parents.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    time::Instant,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    Center, ColoredBox, Directionality, GlobalKey, KeyedSubtree, ListView, SizedBox, Stack, Widget,
    internal::{ElementId, WidgetTree},
};

type Marker = Rc<Cell<&'static str>>;

#[derive(Default, Clone)]
struct Markers(Rc<RefCell<BTreeMap<&'static str, Marker>>>);

impl Markers {
    fn widget(&self, label: &'static str, key: Option<GlobalKey>, child: Widget) -> Widget {
        let captured = self.clone();
        let widget = Widget::with_mounted_value(
            || Rc::new(Cell::new("fresh")),
            move |state, _| {
                captured.0.borrow_mut().insert(label, state.clone());
                child.clone()
            },
        );
        match key {
            Some(key) => widget.with_key(key),
            None => widget,
        }
    }

    fn get(&self, label: &str) -> Marker {
        self.0.borrow()[label].clone()
    }

    fn retains(&self, label: &str, identity: &Marker, value: &str) {
        let current = self.get(label);
        assert!(Rc::ptr_eq(&current, identity), "{label} was remounted");
        assert_eq!(current.get(), value);
    }
}

fn host(child: Widget) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.verify_invariants().unwrap();
}

fn update(tree: &mut WidgetTree, id: ElementId, child: Widget) {
    tree.update(id, host(child)).unwrap();
    frame(tree);
}

fn gap() -> Widget {
    SizedBox::new().width(100.).height(100.).into()
}

fn check_two_siblings(colored: bool) {
    let markers = Markers::default();
    let left_key = GlobalKey::new();
    let right_key = GlobalKey::new();
    let wrapped = |w: Widget| -> Widget {
        if colored {
            ColoredBox::new(Color::rgba(0, 255, 0, 255), w).into()
        } else {
            w
        }
    };
    let pair = || {
        [
            wrapped(markers.widget("left", Some(left_key), gap())),
            wrapped(markers.widget(
                "right",
                Some(right_key),
                markers.widget("grandchild", None, gap()),
            )),
        ]
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(Stack::new(pair()).into())).unwrap();
    frame(&mut tree);
    let left = markers.get("left");
    let right = markers.get("right");
    let grandchild = markers.get("grandchild");
    left.set("left");
    right.set("right");
    grandchild.set("grandchild");

    let [new_left, new_right] = pair();
    update(&mut tree, root, Stack::new([new_right, new_left]).into());
    markers.retains("left", &left, "left");
    markers.retains("right", &right, "right");
    markers.retains("grandchild", &grandchild, "grandchild");

    update(
        &mut tree,
        root,
        Center::new(ColoredBox::new(
            Color::rgba(0, 255, 0, 255),
            markers.widget("left", Some(left_key), gap()),
        ))
        .into(),
    );
    markers.retains("left", &left, "left");
    assert!(tree.element_with_key(&right_key.into()).is_none());
}

#[test]
fn keyed_state_and_its_unkeyed_grandchild_move_across_colored_parents() {
    check_two_siblings(true);
}

#[test]
fn keyed_siblings_reorder_without_losing_their_unkeyed_descendant_state() {
    check_two_siblings(false);
}

#[test]
fn the_same_state_moves_into_a_materialized_list_and_back_out() {
    let markers = Markers::default();
    let key = GlobalKey::new();
    let marker = || markers.widget("row", Some(key), gap());
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(marker())).unwrap();
    frame(&mut tree);
    let original = markers.get("row");
    original.set("marked");
    let list = ListView::new([
        Widget::from(SizedBox::new().height(100.).child(marker())).with_key("container")
    ])
    .item_extent(100.);
    update(&mut tree, root, list.into());
    markers.retains("row", &original, "marked");
    update(&mut tree, root, marker());
    markers.retains("row", &original, "marked");
}

#[test]
fn moving_a_keyed_child_across_unkeyed_slots_retains_state_in_both_directions() {
    let markers = Markers::default();
    let key = GlobalKey::new();
    let marker = || markers.widget("moved", Some(key), gap());
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(host(Stack::new([marker(), gap()]).into()))
        .unwrap();
    frame(&mut tree);
    let original = markers.get("moved");
    original.set("marked");
    for row in [[gap(), marker()], [marker(), gap()]] {
        update(&mut tree, root, Stack::new(row).into());
        markers.retains("moved", &original, "marked");
    }
}

#[test]
fn moving_a_keyed_sibling_under_either_new_parent_retains_state() {
    let markers = Markers::default();
    let key = GlobalKey::new();
    let marker = || markers.widget("moved", Some(key), gap());
    let wrapper = || Widget::from(SizedBox::new().width(100.).height(100.).child(marker()));
    let initial = || vec![gap(), marker(), gap()];
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(Stack::new(initial()).into())).unwrap();
    frame(&mut tree);
    let original = markers.get("moved");
    original.set("marked");
    for row in [
        vec![wrapper(), gap()],
        initial(),
        vec![gap(), wrapper()],
        initial(),
    ] {
        update(&mut tree, root, Stack::new(row).into());
        markers.retains("moved", &original, "marked");
    }
}

#[test]
fn independent_global_keys_can_move_at_once_from_the_same_old_branch() {
    use incular_widgets::Row;

    let markers = Markers::default();
    let [key1, key2, key3] = [GlobalKey::new(), GlobalKey::new(), GlobalKey::new()];
    let keyed = |label, key, child| markers.widget(label, Some(key), child);
    let first = Row::new([keyed(
        "one",
        key1,
        keyed(
            "two",
            key2,
            keyed("three", key3, markers.widget("leaf", None, gap())),
        ),
    )]);
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(first.into())).unwrap();
    frame(&mut tree);
    let names = ["one", "two", "three"];
    let saved = names.map(|label| {
        let state = markers.get(label);
        state.set(label);
        state
    });
    let next = Row::new([
        keyed("two", key2, markers.widget("leaf", None, gap())),
        keyed(
            "one",
            key1,
            keyed("three", key3, markers.widget("leaf", None, gap())),
        ),
    ]);
    update(&mut tree, root, next.into());
    assert_eq!(tree.global_key_count(), 3);
    for (name, state) in names.into_iter().zip(&saved) {
        markers.retains(name, state, name);
    }
}

#[test]
fn adopting_a_reused_keyed_builder_rebuilds_once_and_then_stays_idle() {
    use GlobalKeyLifecyclePhase::{Adopted, Deactivated};
    use incular_widgets::{GlobalKeyLifecyclePhase, UniqueKey};

    let key = GlobalKey::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let logger = Widget::with_mounted_value_and_deactivate(
        {
            let log = log.clone();
            move || log.clone()
        },
        |log, _| {
            log.borrow_mut().push("build");
            gap()
        },
        |log| log.borrow_mut().push("deactivate"),
    )
    .with_key(key);
    let parent = || {
        Widget::from(ColoredBox::new(Color::rgba(0, 255, 0, 255), logger.clone()))
            .with_key(UniqueKey::new())
    };
    let mut tree = WidgetTree::new();
    tree.set_global_key_lifecycle_tracing(true);
    let root = tree.mount(host(parent())).unwrap();
    frame(&mut tree);
    assert_eq!(&*log.borrow(), &["build"]);
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
    let original = tree.element_with_key(&key.into()).unwrap();

    update(&mut tree, root, parent());
    let trace = tree.take_global_key_lifecycle_trace();
    assert_eq!(trace.dropped, 0);
    assert_eq!(
        trace
            .events
            .iter()
            .map(|e| (e.phase, e.element))
            .collect::<Vec<_>>(),
        [(Deactivated, original), (Adopted, original)]
    );
    assert_eq!(&*log.borrow(), &["build", "deactivate", "build"]);
    log.borrow_mut().clear();
    frame(&mut tree);
    assert!(log.borrow().is_empty());
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
}

#[test]
fn retained_activation_runs_after_detachment_and_before_rebuild() {
    use incular_widgets::UniqueKey;
    let key = GlobalKey::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let logger = |name, child: Widget| {
        let log = log.clone();
        Widget::with_mounted_value_lifecycle(
            move || (name, log.clone()),
            move |(name, log), _| {
                log.borrow_mut().push((*name, "build"));
                child.clone()
            },
            |(name, log)| log.borrow_mut().push((*name, "deactivate")),
            |(name, log)| log.borrow_mut().push((*name, "activate")),
        )
    };
    let child = logger("inner", gap());
    let subtree = logger("outer", child).with_key(key);
    let parent = || Widget::from(Center::new(subtree.clone())).with_key(UniqueKey::new());
    let mut tree = WidgetTree::new();
    let initial = parent();
    let root = tree.mount(host(initial.clone())).unwrap();
    frame(&mut tree);
    let original = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(&*log.borrow(), &[("outer", "build"), ("inner", "build")]);
    log.borrow_mut().clear();

    update(&mut tree, root, initial);
    assert!(log.borrow().is_empty());
    for _ in 0..2 {
        update(&mut tree, root, parent());
        assert_eq!(
            &*log.borrow(),
            &[
                ("outer", "deactivate"),
                ("inner", "deactivate"),
                ("outer", "activate"),
                ("inner", "activate"),
                ("outer", "build"),
                ("inner", "build"),
            ]
        );
        assert_eq!(tree.element_with_key(&key.into()), Some(original));
        log.borrow_mut().clear();
    }
    update(&mut tree, root, gap());
    assert_eq!(
        &*log.borrow(),
        &[("outer", "deactivate"), ("inner", "deactivate")]
    );
    assert!(!tree.element_exists(original));
}

#[test]
fn throwing_attachment_callbacks_report_without_stranding_their_children() {
    use incular_core::FlutterError;

    for reparent in [false, true] {
        let errors = Rc::new(RefCell::new(Vec::new()));
        FlutterError::with_error_handler(
            {
                let errors = errors.clone();
                move |details| {
                    errors
                        .borrow_mut()
                        .push(details.summary().as_str().to_owned())
                }
            },
            || {
                let child: Widget = ColoredBox::new(Color::BLACK, gap()).into();
                let state_key = GlobalKey::new();
                let child_key = "lifecycle child";
                let owner = Widget::with_mounted_value_lifecycle(
                    move || reparent,
                    move |_, _| child.clone().with_key(child_key),
                    |reparent| {
                        if !*reparent {
                            panic!("deactivation failed");
                        }
                    },
                    |reparent| {
                        if *reparent {
                            panic!("activation failed");
                        }
                    },
                );
                let owner = if reparent {
                    owner.with_key(state_key)
                } else {
                    owner
                };
                let mut tree = WidgetTree::new();
                let root = tree.mount(host(owner.clone())).unwrap();
                frame(&mut tree);
                let original = tree.element_with_key(&child_key.into()).unwrap();
                if reparent {
                    update(&mut tree, root, Center::new(owner).into());
                    assert_eq!(tree.element_with_key(&child_key.into()), Some(original));
                    assert!(tree.element_bounds(original).is_some());
                    assert_eq!(&*errors.borrow(), &["activation failed"]);
                } else {
                    update(&mut tree, root, gap());
                    assert!(!tree.element_exists(original));
                    assert_eq!(&*errors.borrow(), &["deactivation failed"]);
                }
                frame(&mut tree);
                assert_eq!(errors.borrow().len(), 1);
            },
        );
    }
}

#[test]
fn detach_notifies_the_moving_subtree_once_per_attachment() {
    use incular_widgets::UniqueKey;

    let log = Rc::new(RefCell::new(Vec::new()));
    let keyed_root = GlobalKey::new();
    let logger = |label, child: Widget| {
        let log = log.clone();
        Widget::with_mounted_value_and_deactivate(
            move || (label, log.clone()),
            move |_, _| child.clone(),
            |(label, log)| log.borrow_mut().push(*label),
        )
    };
    let child = logger("inner", gap());
    let subtree = logger("outer", child).with_key(keyed_root);
    let parent =
        || Widget::from(ColoredBox::new(Color::BLACK, subtree.clone())).with_key(UniqueKey::new());
    let mut tree = WidgetTree::new();
    let root = tree.mount(host(parent())).unwrap();
    frame(&mut tree);
    let original = tree.element_with_key(&keyed_root.into()).unwrap();
    assert!(log.borrow().is_empty());

    for _ in 0..2 {
        update(&mut tree, root, parent());
        assert_eq!(&*log.borrow(), &["outer", "inner"]);
        assert_eq!(tree.element_with_key(&keyed_root.into()), Some(original));
        log.borrow_mut().clear();
    }
    // The abandoned key is first parked, then unmounted when layout
    // finishes. Those two steps must not repeat the same detachment.
    update(&mut tree, root, gap());
    assert_eq!(&*log.borrow(), &["outer", "inner"]);
    assert!(tree.element_with_key(&keyed_root.into()).is_none());
}

/// Flutter moves A and B during build, then moves C across the late layout
/// callback that used to own D. Keep the real generated-subtree boundary.
#[test]
fn keyed_state_survives_reparenting_between_build_and_a_late_layout_builder() {
    use incular_core::ValueNotifier;
    use incular_widgets::{Builder, KeyedSubtree, LayoutBuilder, Text, UniqueWidget};

    let [a, b, c, d] = std::array::from_fn(|_| GlobalKey::new());
    let first = ValueNotifier::new(true);
    let a_child = ValueNotifier::new(Some(c));
    let b_child = ValueNotifier::new(Some(d));
    let c_widget = UniqueWidget::new(
        c,
        || Cell::new(0_u32),
        |_, _| Widget::from(Text::new("LEAF")).with_key("C leaf"),
    );
    let d_widget = UniqueWidget::new(
        d,
        || Cell::new(0_u32),
        |_, _| Widget::from(Text::new("LEAF")).with_key("D leaf"),
    );
    let leaf: Rc<dyn Fn(Option<GlobalKey>) -> Widget> = Rc::new({
        let (c_widget, d_widget) = (c_widget.clone(), d_widget.clone());
        move |key| match key {
            Some(key) if key == c => c_widget.clone().into(),
            Some(key) if key == d => d_widget.clone().into(),
            None => Widget::with_mounted_value(
                || Cell::new(0_u32),
                |_, _| Widget::from(Text::new("LEAF")).with_key("unkeyed leaf"),
            ),
            _ => unreachable!(),
        }
    });
    let a_branch: Widget = KeyedSubtree::new(
        a,
        Builder::new({
            let (a_child, leaf) = (a_child.clone(), leaf.clone());
            move |_| leaf(a_child.value())
        }),
    )
    .into();
    let mut late: Widget = LayoutBuilder::new({
        let (b_child, leaf) = (b_child.clone(), leaf.clone());
        move |_, _| leaf(b_child.value())
    })
    .into();
    for _ in 0..3 {
        let nested = late;
        late = Builder::new(move |_| nested.clone()).into();
    }
    let b_branch: Widget = KeyedSubtree::new(b, late).into();
    let switcher: Widget = Builder::new({
        let first = first.clone();
        move |_| {
            let wrapped = |child: Widget| -> Widget { Builder::new(move |_| child.clone()).into() };
            let branches = if first.value() {
                [wrapped(a_branch.clone()), b_branch.clone()]
            } else {
                [wrapped(b_branch.clone()), a_branch.clone()]
            };
            Stack::new(branches).into()
        }
    })
    .into();
    let mut tree = WidgetTree::new();
    tree.mount(host(switcher)).unwrap();
    frame(&mut tree);
    let state = c_widget.current_state(&tree).unwrap();
    state.value().set(23);
    assert!(d_widget.current_state(&tree).is_some());
    let ids = [a, b, c, d].map(|key| tree.element_with_key(&key.into()).unwrap());
    let beneath = |tree: &WidgetTree, element, ancestor| {
        let mut next = tree.parent(element);
        while let Some(parent) = next {
            if parent == ancestor {
                return true;
            }
            next = tree.parent(parent);
        }
        false
    };
    assert!(beneath(&tree, ids[2], ids[0]));
    assert!(beneath(&tree, ids[3], ids[1]));

    assert!(first.set_value(false));
    assert!(a_child.set_value(None));
    assert!(b_child.set_value(Some(c)));
    frame(&mut tree);

    for (key, element) in [a, b, c].into_iter().zip(ids) {
        assert_eq!(tree.element_with_key(&key.into()), Some(element));
    }
    assert!(tree.element_with_key(&d.into()).is_none());
    assert!(d_widget.current_state(&tree).is_none());
    assert!(c_widget.current_state(&tree).unwrap().same_state(&state));
    assert_eq!(state.value().get(), 23);
    assert!(beneath(&tree, ids[2], ids[1]));
    assert!(!beneath(&tree, ids[2], ids[0]));
    let unkeyed = tree.element_with_key(&"unkeyed leaf".into()).unwrap();
    assert!(beneath(&tree, unkeyed, ids[0]));
    assert!(tree.element_with_key(&"D leaf".into()).is_none());
}

#[test]
fn a_list_gives_keys_only_to_the_items_without_one() {
    let items = [
        Widget::from(SizedBox::shrink()),
        Widget::from(SizedBox::shrink()).with_key("named"),
        Widget::from(SizedBox::shrink()),
    ];
    let keyed = KeyedSubtree::ensure_unique_keys(items, 10);
    let expected = [
        Widget::from(SizedBox::shrink()).with_key(10),
        Widget::from(SizedBox::shrink()).with_key("named"),
        Widget::from(SizedBox::shrink()).with_key(12),
    ];
    assert!(
        keyed
            .iter()
            .map(Widget::key)
            .eq(expected.iter().map(Widget::key))
    );
}
