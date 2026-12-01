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
    Center, ColoredBox, Directionality, GlobalKey, ListView, SizedBox, Stack, Widget,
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
    let builds = Rc::new(Cell::new(0));
    let logger = Widget::with_mounted_value(|| (), {
        let builds = builds.clone();
        move |_, _| {
            builds.set(builds.get() + 1);
            gap()
        }
    })
    .with_key(key);
    let parent = || {
        Widget::from(ColoredBox::new(Color::rgba(0, 255, 0, 255), logger.clone()))
            .with_key(UniqueKey::new())
    };
    let mut tree = WidgetTree::new();
    tree.set_global_key_lifecycle_tracing(true);
    let root = tree.mount(host(parent())).unwrap();
    frame(&mut tree);
    assert_eq!(builds.get(), 1);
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
    assert_eq!(builds.get(), 2);
    frame(&mut tree);
    assert_eq!(builds.get(), 2);
    assert!(tree.take_global_key_lifecycle_trace().events.is_empty());
}
