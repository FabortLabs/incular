//! Live store ownership and mounted observer controls for manual overlay entries.

use incular_core::{Color, Size};
use incular_navigation::{Overlay, OverlayEntry, OverlayInsertError};
use incular_widgets::Widget;
use std::rc::Rc;

fn page() -> Widget {
    Widget::box_(Size::new(1., 1.), Color::WHITE)
}

#[test]
fn an_overlay_entry_cannot_be_owned_twice_and_rejection_does_not_notify() {
    use incular_widgets::{Builder, internal::WidgetTree};
    use std::cell::Cell;

    let target = Overlay::new();
    let other = Overlay::new();
    let target_alias = target.clone();
    let entry = OverlayEntry::new(page());
    let id = target.try_insert(entry.clone()).unwrap();
    let anchor = other.insert(OverlayEntry::new(page()));
    let builds = Rc::new(Cell::new(0));
    let mut tree = WidgetTree::new();
    tree.mount(
        Builder::new({
            let (target, other, builds) = (target.clone(), other.clone(), builds.clone());
            move |_| {
                builds.set(builds.get() + 1);
                let width = (target.entries().len() + other.entries().len()) as f32;
                Widget::box_(Size::new(width, 1.), Color::WHITE)
            }
        })
        .into(),
    )
    .unwrap();
    tree.layout(Default::default()).unwrap();
    assert_eq!(builds.get(), 1);

    assert_eq!(
        target_alias.try_insert(entry.clone()),
        Err(OverlayInsertError::AlreadyInTarget)
    );
    assert_eq!(
        other.try_insert(entry.clone()),
        Err(OverlayInsertError::AlreadyInDifferentOverlay)
    );
    assert_eq!(
        other.try_insert_below(anchor, entry.clone()),
        Err(OverlayInsertError::AlreadyInDifferentOverlay)
    );
    assert_eq!(
        target.try_insert_above(id, entry.clone()),
        Err(OverlayInsertError::AlreadyInTarget)
    );
    assert_eq!(other.try_insert_above(id, entry.clone()), Ok(None));
    tree.layout(Default::default()).unwrap();
    assert_eq!(builds.get(), 1);
    assert_eq!(
        target
            .entries()
            .iter()
            .map(OverlayEntry::id)
            .collect::<Vec<_>>(),
        [id]
    );
    assert_eq!(
        other
            .entries()
            .iter()
            .map(OverlayEntry::id)
            .collect::<Vec<_>>(),
        [anchor]
    );

    assert_eq!(target.remove(id).unwrap().id(), id);
    assert_eq!(other.try_insert_above(anchor, entry.clone()), Ok(Some(id)));
    assert_eq!(other.remove_top().unwrap().id(), id);
    assert_eq!(target.try_insert(entry), Ok(id));
    tree.layout(Default::default()).unwrap();
    assert_eq!(
        builds.get(),
        2,
        "valid mutations still notify and can coalesce"
    );
}

#[test]
fn the_last_overlay_handle_releases_its_entry_without_an_ownership_cycle() {
    let entry = OverlayEntry::new(page());
    let original = Overlay::new();
    let alias = original.clone();
    let target = Overlay::new();
    original.insert(entry.clone());
    drop(original);
    assert_eq!(
        target.try_insert(entry.clone()),
        Err(OverlayInsertError::AlreadyInDifferentOverlay)
    );
    drop(alias);
    assert_eq!(target.try_insert(entry.clone()), Ok(entry.id()));
}
