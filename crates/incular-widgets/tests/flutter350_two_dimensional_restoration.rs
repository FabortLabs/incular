use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_config::{Axis, Constraints};
use incular_core::{
    Color, Offset, RestorationBackend, RestorationKey, RestorationScope, Size, time::Instant,
};
use incular_widgets::{
    ChildVicinity, GlobalKey, ScrollController, TwoDimensionalChildDelegate,
    TwoDimensionalScrollView, UnmanagedRestorationScope, Widget, internal::WidgetTree,
};
use serde_json::Value;

const GRID_ID: &str = "review grid";
const HORIZONTAL: &str = "InnerHorizontalTwoDimensionalScrollable";
const VERTICAL: &str = "OuterVerticalTwoDimensionalScrollable";

#[derive(Default)]
struct Store(RefCell<HashMap<Vec<RestorationKey>, Value>>);

impl Store {
    fn checkpoint(&self) -> Rc<Self> {
        Rc::new(Self(RefCell::new(self.0.borrow().clone())))
    }
}

impl RestorationBackend for Store {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

fn key(value: &str) -> RestorationKey {
    RestorationKey::new(value).unwrap()
}

struct Grid {
    widget: Widget,
    cell: GlobalKey,
    h: ScrollController,
    v: ScrollController,
}

fn grid(id: Option<&str>) -> Grid {
    let cell = GlobalKey::new();
    let delegate = TwoDimensionalChildDelegate::new(6, 6, move |vicinity| {
        let leaf = Widget::box_(Size::new(200.0, 200.0), Color::WHITE);
        Some(if vicinity == ChildVicinity::new(2, 2) {
            leaf.with_key(cell)
        } else {
            leaf
        })
    });
    let view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
    assert_eq!(view.configured_restoration_id(), None);
    let view = if let Some(id) = id {
        view.restoration_id(id)
    } else {
        view
    };
    assert_eq!(view.configured_restoration_id(), id);
    Grid {
        h: view.scrollable().horizontal_controller(),
        v: view.scrollable().vertical_controller(),
        cell,
        widget: view.into(),
    }
}

fn scene(store: Rc<Store>, widget: Widget) -> Widget {
    UnmanagedRestorationScope::with_scope(RestorationScope::root(store), widget).into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
}

fn check(tree: &WidgetTree, grid: &Grid, offset: (f32, f32), origin: Offset) {
    assert_eq!((grid.h.offset(), grid.v.offset()), offset);
    let cell = tree.element_with_key(&grid.cell.into()).unwrap();
    assert_eq!(tree.element_bounds(cell).unwrap().origin, origin);
}

#[test]
fn restores_different_axis_offsets_with_fresh_and_already_mounted_controllers() {
    assert_eq!(
        TwoDimensionalScrollView::<Widget>::restoration_axis_id(Axis::Horizontal),
        HORIZONTAL
    );
    assert_eq!(
        TwoDimensionalScrollView::<Widget>::restoration_axis_id(Axis::Vertical),
        VERTICAL
    );
    let storage = Rc::new(Store::default());
    let initial = grid(Some(GRID_ID));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(storage.clone(), initial.widget.clone()))
        .unwrap();
    frame(&mut tree);
    check(&tree, &initial, (0.0, 0.0), Offset::new(400.0, 400.0));
    assert!(storage.0.borrow().is_empty());
    assert!(initial.h.jump_to(137.0));
    assert!(initial.v.jump_to(263.0));
    frame(&mut tree);
    check(&tree, &initial, (137.0, 263.0), Offset::new(263.0, 137.0));
    let mounted_cell = tree.element_with_key(&initial.cell.into()).unwrap();

    for (axis, expected) in [(HORIZONTAL, 137.0), (VERTICAL, 263.0)] {
        let stored = storage
            .read_value(&[key(GRID_ID), key(axis), key("offset")])
            .unwrap();
        assert_eq!(stored.get("offset").unwrap().as_f64(), Some(expected));
    }

    let checkpoint = storage.checkpoint();
    {
        let fresh = grid(Some(GRID_ID));
        let mut reopened = WidgetTree::new();
        reopened
            .mount(scene(checkpoint.clone(), fresh.widget.clone()))
            .unwrap();
        frame(&mut reopened);
        check(&reopened, &fresh, (137.0, 263.0), Offset::new(263.0, 137.0));
    }

    assert!(initial.h.jump_to(0.0));
    assert!(initial.v.jump_to(0.0));
    frame(&mut tree);
    check(&tree, &initial, (0.0, 0.0), Offset::new(400.0, 400.0));

    tree.update(root, scene(checkpoint, initial.widget.clone()))
        .unwrap();
    frame(&mut tree);
    check(&tree, &initial, (137.0, 263.0), Offset::new(263.0, 137.0));
    assert_eq!(
        tree.element_with_key(&initial.cell.into()),
        Some(mounted_cell)
    );
}

#[test]
fn only_explicit_scopes_save_and_distinct_grid_identifiers_cannot_cross_restore() {
    let storage = Rc::new(Store::default());
    for (name, offset) in [
        (None, (89.0, 131.0)),
        (Some("first"), (21.0, 32.0)),
        (Some("second"), (53.0, 64.0)),
    ] {
        let configured = grid(name);
        let mut mounted = WidgetTree::new();
        mounted
            .mount(scene(storage.clone(), configured.widget))
            .unwrap();
        frame(&mut mounted);
        assert!(configured.h.jump_to(offset.0));
        assert!(configured.v.jump_to(offset.1));
        if name.is_none() {
            assert!(storage.0.borrow().is_empty());
        }
    }
    for (name, expected) in [("first", (21.0, 32.0)), ("second", (53.0, 64.0))] {
        let fresh = grid(Some(name));
        let mut mounted = WidgetTree::new();
        mounted
            .mount(scene(storage.clone(), fresh.widget.clone()))
            .unwrap();
        frame(&mut mounted);
        check(
            &mounted,
            &fresh,
            expected,
            Offset::new(400.0 - expected.0, 400.0 - expected.1),
        );
    }
}

#[test]
fn cells_observe_the_grid_scope_and_a_default_grid_shadows_ambient_restoration() {
    use incular_widgets::current_restoration_scope;

    for identifier in [Some(GRID_ID), None] {
        let observed: Rc<RefCell<Option<Option<RestorationScope>>>> = Rc::default();
        let delegate = TwoDimensionalChildDelegate::new(1, 1, {
            let observed = observed.clone();
            move |_| {
                let observed = observed.clone();
                Some(Widget::from(incular_widgets::LayoutBuilder::new(
                    move |context, _| {
                        *observed.borrow_mut() = Some(current_restoration_scope(context));
                        Widget::box_(Size::new(200.0, 200.0), Color::WHITE)
                    },
                )))
            }
        });
        let view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
        let view: Widget = if let Some(id) = identifier {
            view.restoration_id(id).into()
        } else {
            view.into()
        };
        let old_root = RestorationScope::root(Rc::new(Store::default()));
        let new_root = RestorationScope::root(Rc::new(Store::default()));
        let wrap = |scope: RestorationScope| {
            Widget::from(UnmanagedRestorationScope::with_scope(scope, view.clone()))
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(wrap(old_root.clone())).unwrap();
        frame(&mut tree);
        for current in [old_root, new_root.clone()] {
            let reported = observed.borrow();
            let actual = reported
                .as_ref()
                .expect("mounted descendant read the scope");
            match identifier {
                Some(id) => assert!(
                    actual
                        .as_ref()
                        .is_some_and(|value| { value.same_location(&current.child(key(id))) })
                ),
                None => assert!(actual.is_none()),
            }
            drop(reported);
            if !current.same_location(&new_root) {
                tree.update(root, wrap(new_root.clone())).unwrap();
                frame(&mut tree);
                frame(&mut tree);
            }
        }
    }
}
