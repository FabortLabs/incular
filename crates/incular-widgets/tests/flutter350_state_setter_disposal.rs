//! Retained state setters reject late callbacks before running user code.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    SizedBox, Stack, StateSetter, StateSetterError, StatefulBuilder, Widget,
    internal::WidgetTree,
};

type SavedSetter = Rc<RefCell<Option<StateSetter>>>;

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

fn child(setter: &SavedSetter, builds: &Rc<Cell<usize>>) -> Widget {
    StatefulBuilder::new({
        let saved = setter.clone();
        let builds = builds.clone();
        move |_, setter| {
            saved.replace(Some(setter));
            builds.set(builds.get() + 1);
            SizedBox::square(10.).into()
        }
    })
    .into()
}

#[test]
fn a_defunct_setter_cannot_run_a_callback_or_invalidate_a_replacement_owner() {
    let saved = SavedSetter::default();
    let old_builds = Rc::new(Cell::new(0));
    let update_count = Cell::new(0);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Stack::new([child(&saved, &old_builds)]).into())
        .unwrap();
    layout(&mut tree);
    let original = saved.borrow().clone().unwrap();
    assert!(original.is_mounted());
    assert_eq!(original.try_set_state(|| update_count.set(1)), Ok(()));
    layout(&mut tree);
    assert_eq!((update_count.get(), old_builds.get()), (1, 2));

    tree.update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    layout(&mut tree);
    assert!(!original.is_mounted());
    assert_eq!(
        original.try_set_state(|| update_count.set(2)),
        Err(StateSetterError::Unmounted)
    );
    assert!(!original.set_state(|| update_count.set(3)));
    assert_eq!(update_count.get(), 1);

    let replacement = SavedSetter::default();
    let new_builds = Rc::new(Cell::new(0));
    tree.update(root, Stack::new([child(&replacement, &new_builds)]).into())
        .unwrap();
    layout(&mut tree);
    assert!(replacement.borrow().as_ref().unwrap().is_mounted());
    assert_eq!(
        original.try_set_state(|| update_count.set(4)),
        Err(StateSetterError::Unmounted)
    );
    layout(&mut tree);
    assert_eq!((update_count.get(), new_builds.get()), (1, 1));
}

#[test]
fn a_delayed_callback_gets_the_async_mounted_guidance_after_disposal() {
    let saved = SavedSetter::default();
    let builds = Rc::new(Cell::new(0));
    let mut tree = WidgetTree::new();
    tree.mount(child(&saved, &builds)).unwrap();
    layout(&mut tree);
    let live = saved.take().unwrap();
    let delayed = move || live.try_set_state(|| panic!("a dead callback must not run"));
    drop(tree);

    let message = delayed().unwrap_err().to_string();
    for item in ["disposed", "asynchronous", "await", "is_mounted()"] {
        assert!(message.contains(item), "{message}");
    }
}
