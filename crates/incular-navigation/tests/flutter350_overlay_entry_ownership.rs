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

#[test]
fn invalid_batch_never_claims_the_detached_entry() {
    use incular_navigation::OverlayInsertPosition;

    let target = Overlay::new();
    let other = Overlay::new();
    let candidate = OverlayEntry::new(page());
    let candidate_id = candidate.id();
    assert_eq!(
        target.try_insert_all(
            OverlayInsertPosition::Top,
            [candidate.clone(), candidate.clone()]
        ),
        Err(OverlayInsertError::DuplicateInBatch),
    );
    assert!(target.entries().is_empty());

    let other_id = other.insert(OverlayEntry::new(page()));
    assert_eq!(
        target.try_insert_all(OverlayInsertPosition::Below(other_id), [candidate.clone()]),
        Err(OverlayInsertError::MissingAnchor),
    );
    assert!(target.entries().is_empty());
    assert_eq!(other.try_insert(candidate.clone()), Ok(candidate_id));
    assert_eq!(
        target.try_insert_all(OverlayInsertPosition::Top, []),
        Ok(())
    );
}

#[test]
fn rearranging_drops_redundant_declarations_after_releasing_the_store() {
    struct ReadOnDrop {
        overlay: Overlay,
        lengths: Rc<std::cell::RefCell<Vec<usize>>>,
    }
    impl Drop for ReadOnDrop {
        fn drop(&mut self) {
            self.lengths.borrow_mut().push(self.overlay.entries().len());
        }
    }
    use incular_navigation::OverlayInsertPosition;

    let overlay = Overlay::new();
    let lengths = Rc::new(std::cell::RefCell::new(Vec::new()));
    let base = OverlayEntry::new(page());
    overlay.insert(base.clone());
    let mut alternate = base.clone();
    alternate.child = Widget::environment_scope(
        ReadOnDrop {
            overlay: overlay.clone(),
            lengths: lengths.clone(),
        },
        page(),
    );
    let addition = OverlayEntry::new(page());
    let expected = [addition.id(), base.id()];
    assert_eq!(
        overlay.try_rearrange([addition, alternate], OverlayInsertPosition::Top),
        Ok(true)
    );
    assert_eq!(&*lengths.borrow(), &[2]);
    assert_eq!(
        overlay
            .entries()
            .iter()
            .map(OverlayEntry::id)
            .collect::<Vec<_>>(),
        expected
    );
}
