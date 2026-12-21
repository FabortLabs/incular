use super::*;
use incular_widgets::internal::ActionSurface;
use incular_widgets::{Column, SizedBox};

#[test]
fn pruning_releases_stale_and_prepared_but_discarded_callbacks() {
    let with_callbacks = |token: &Rc<()>| -> Widget {
        let capture = || {
            let token = token.clone();
            move || {
                std::hint::black_box(&token);
            }
        };
        ActionSurface::with_child(SizedBox::shrink())
            .on_press(capture())
            .on_hover(capture())
            .on_exit(capture())
            .into()
    };
    let token = Rc::new(());
    let sibling = Rc::new(());
    let mut runtime = Runtime::new(
        Column::new(vec![
            ActionSurface::with_child(SizedBox::shrink()).into(),
            with_callbacks(&sibling),
        ])
        .into(),
    )
    .unwrap();
    let root = runtime.tree.root().unwrap();
    let child = runtime.tree.children(root).unwrap()[0];
    let mut original = with_callbacks(&token);
    runtime.prepare_widget(&mut original);
    runtime.tree.update(child, original).unwrap();
    let before = runtime.tree.action_ids();

    let next = Rc::new(());
    let mut changed = with_callbacks(&next);
    runtime.prepare_widget(&mut changed);
    runtime.tree.update(child, changed).unwrap();
    let thrown_away = Rc::new(());
    let mut discarded = with_callbacks(&thrown_away);
    runtime.prepare_widget(&mut discarded);
    drop(discarded);

    runtime.prune_handlers();
    let active = runtime.tree.action_ids();
    assert_eq!(active.len(), 6);
    assert_eq!(before.intersection(&active).count(), 3);
    assert!(runtime.handlers.keys().all(|id| active.contains(id)));
    assert_eq!(runtime.handlers.len(), active.len());
    assert_eq!(Rc::strong_count(&token), 1);
    assert_eq!(Rc::strong_count(&thrown_away), 1);
    assert!(Rc::strong_count(&next) > 1);
    assert!(Rc::strong_count(&sibling) > 1);
}
