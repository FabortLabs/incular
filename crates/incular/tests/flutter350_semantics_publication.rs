//! Observable owner callback behavior on a mounted runtime.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::{Runtime, SemanticsPublicationError, SemanticsUpdate};
use incular_widgets::{Semantics, SizedBox, Widget};

fn label(value: &'static str) -> Widget {
    Semantics::new(SizedBox::expand())
        .container(true)
        .label(value)
        .into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
}

fn listener(runtime: &mut Runtime) -> Rc<RefCell<Vec<SemanticsUpdate>>> {
    let received = Rc::new(RefCell::new(Vec::new()));
    runtime.set_semantics_update_handler({
        let received = Rc::clone(&received);
        move |update| received.borrow_mut().push(update)
    });
    assert!(
        received.borrow().is_empty(),
        "registering a handler never publishes"
    );
    received
}

#[test]
fn flush_calls_the_installed_handler_once_with_the_live_semantics_update() {
    let mut runtime = Runtime::new(label("first")).unwrap();
    runtime.set_platform_semantics_enabled(false);
    let updates = listener(&mut runtime);
    let lease = runtime.ensure_semantics_publication().unwrap();
    assert!(
        updates.borrow().is_empty(),
        "acquiring the lease never publishes"
    );
    frame(&mut runtime);
    let semantic_id = {
        let updates = updates.borrow();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].nodes[0].semantic.label.as_deref(), Some("first"));
        updates[0].nodes[0].native_id
    };
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, label("second")).unwrap();
    assert_eq!(updates.borrow().len(), 1);
    frame(&mut runtime);
    assert_eq!(updates.borrow().len(), 2);
    assert_eq!(updates.borrow()[1].nodes[0].native_id, semantic_id);
    assert_eq!(
        updates.borrow()[1].nodes[0].semantic.label.as_deref(),
        Some("second")
    );
    frame(&mut runtime);
    assert_eq!(updates.borrow().len(), 2, "unchanged frames stay quiet");

    drop(lease);
    frame(&mut runtime);
    assert_eq!(updates.borrow().len(), 3);
    assert_eq!(updates.borrow()[2].removed, [semantic_id]);
    frame(&mut runtime);
    assert_eq!(updates.borrow().len(), 3);
}

#[test]
fn enabling_publication_without_a_handler_is_rejected_without_enabling_semantics() {
    let mut runtime = Runtime::new(label("inspection only")).unwrap();
    runtime.set_platform_semantics_enabled(false);
    frame(&mut runtime);
    assert!(matches!(
        runtime.ensure_semantics_publication(),
        Err(SemanticsPublicationError::MissingUpdateHandler)
    ));
    assert!(!runtime.semantics_enabled());
    assert!(!runtime.frame_requested());
    assert!(runtime.semantics_owner().is_none());

    // Incular's existing local-only lease still collects without publishing.
    let _inspection = runtime.ensure_semantics();
    frame(&mut runtime);
    assert!(runtime.semantics_owner().is_some());
    assert!(!runtime.send_semantics_update());
}

#[test]
fn explicit_send_calls_the_handler_for_the_current_graph_without_running_a_frame() {
    let mut runtime = Runtime::new(label("already collected")).unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);

    let updates = listener(&mut runtime);
    let before = runtime.tree().diagnostics();
    assert!(runtime.send_semantics_update());
    let published = updates.borrow();
    assert_eq!(published.len(), 1);
    assert_eq!(
        published[0].nodes[0].semantic.label.as_deref(),
        Some("already collected")
    );
    drop(published);
    assert!(
        !runtime.send_semantics_update(),
        "a graph revision sends once"
    );
    let after = runtime.tree().diagnostics();
    assert_eq!(
        (after.layouts, after.paints),
        (before.layouts, before.paints)
    );
    runtime.clear_semantics_update_handler();
    assert!(!runtime.send_semantics_update());
}
