use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    AsyncSnapshot, ConnectionState, FutureBuilder, SizedBox, UiFuture, Widget,
    internal::{ElementId, WidgetTree},
};

type Future = UiFuture<&'static str, &'static str>;
type Snapshot = AsyncSnapshot<&'static str, &'static str>;
type Snapshots = Rc<RefCell<Vec<Snapshot>>>;

struct RetainedBuilder {
    tree: WidgetTree,
    root: ElementId,
    observed: Snapshots,
}

impl RetainedBuilder {
    fn description(
        observed: &Snapshots,
        future: Option<Future>,
        initial: Option<&'static str>,
    ) -> Widget {
        let snapshots = observed.clone();
        let builder = FutureBuilder::new(future, move |_, snapshot| {
            snapshots.borrow_mut().push(snapshot.clone());
            SizedBox::shrink()
        });
        if let Some(initial) = initial {
            builder.initial_data(initial).into()
        } else {
            builder.into()
        }
    }

    fn mount(future: Option<Future>, initial: Option<&'static str>) -> Self {
        let observed = Snapshots::default();
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(Self::description(&observed, future, initial))
            .unwrap();
        let mut fixture = Self {
            tree,
            root,
            observed,
        };
        fixture.frame();
        fixture
    }

    fn update(&mut self, future: Option<Future>, initial: Option<&'static str>) {
        self.tree
            .update(
                self.root,
                Self::description(&self.observed, future, initial),
            )
            .unwrap();
        self.frame();
    }

    fn frame(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
    }

    fn last(&self) -> Snapshot {
        self.observed.borrow().last().unwrap().clone()
    }
}

#[test]
fn a_synchronously_completed_future_builds_done_without_waiting() {
    let fixture = RetainedBuilder::mount(Some(Future::value("flutter")), None);
    assert!(fixture.observed.borrow().iter().all(|snapshot| {
        snapshot == &Snapshot::with_data(ConnectionState::Done, "flutter")
            && snapshot.stack_trace().is_none()
    }));
    assert_eq!(fixture.last().data, Some("flutter"));
}

#[test]
fn replacing_a_missing_future_starts_its_waiting_snapshot() {
    let mut fixture = RetainedBuilder::mount(None, None);
    assert_eq!(fixture.last(), Snapshot::nothing());
    fixture.update(Some(Future::pending().0), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
}

#[test]
fn removing_a_pending_future_ignores_its_late_completion() {
    let (future, completer) = Future::pending();
    let mut fixture = RetainedBuilder::mount(Some(future), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
    fixture.update(None, None);
    assert_eq!(fixture.last(), Snapshot::nothing());
    assert!(completer.complete("hello"));
    assert!(!fixture.tree.has_dirty_dependencies());
    fixture.frame();
    assert_eq!(fixture.last(), Snapshot::nothing());
}

#[test]
fn replacing_a_pending_future_uses_only_the_current_completer() {
    let (a, finish_a) = Future::pending();
    let (b, finish_b) = Future::pending();
    let mut fixture = RetainedBuilder::mount(Some(a), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
    fixture.update(Some(b), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
    assert!(finish_b.complete("B"));
    assert!(finish_a.complete("A"));
    fixture.frame();
    assert_eq!(
        fixture.last(),
        Snapshot::with_data(ConnectionState::Done, "B")
    );
}

#[test]
fn completing_a_future_delivers_its_snapshot_on_the_next_build() {
    let (future, complete) = Future::pending();
    let mut fixture = RetainedBuilder::mount(Some(future), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
    assert!(complete.complete("hello"));
    fixture.frame();
    assert_eq!(
        fixture.last(),
        Snapshot::with_data(ConnectionState::Done, "hello")
    );
}

#[test]
fn a_future_failure_delivers_the_exact_error_and_trace_to_the_builder() {
    let (future, complete) = Future::pending();
    let mut fixture = RetainedBuilder::mount(Some(future), None);
    assert_eq!(fixture.last(), Snapshot::waiting());
    let trace: Rc<str> = Rc::from("trace");
    assert!(complete.complete_error_with_stack_trace("bad", trace.clone()));
    assert!(!complete.complete_error_with_stack_trace("ignored", "replacement"));
    fixture.frame();
    let snapshot = fixture.last();
    assert_eq!(snapshot.connection_state, ConnectionState::Done);
    assert_eq!(snapshot.error, Some("bad"));
    assert_eq!(snapshot.data, None);
    assert!(std::ptr::eq(
        snapshot.stack_trace().unwrap(),
        trace.as_ref()
    ));
}

#[test]
fn initial_data_is_visible_even_without_a_future() {
    let fixture = RetainedBuilder::mount(None, Some("I"));
    assert_eq!(
        fixture.last(),
        Snapshot::with_data(ConnectionState::None, "I")
    );
}

#[test]
fn reconfiguration_keeps_the_initial_data_of_the_existing_builder() {
    let mut fixture = RetainedBuilder::mount(None, Some("I"));
    assert_eq!(
        fixture.last(),
        Snapshot::with_data(ConnectionState::None, "I")
    );
    fixture.update(Some(Future::pending().0), Some("Ignored"));
    assert_eq!(
        fixture.last(),
        Snapshot::with_data(ConnectionState::Waiting, "I")
    );
}

type DebugErrors = Rc<RefCell<Vec<(&'static str, String)>>>;

fn observed_future(future: Future, snapshots: &Snapshots, errors: &DebugErrors) -> Widget {
    let snapshots = snapshots.clone();
    let errors = errors.clone();
    FutureBuilder::new(Some(future), move |_, snapshot| {
        snapshots.borrow_mut().push(snapshot.clone());
        SizedBox::shrink()
    })
    .on_debug_error(move |error, trace| errors.borrow_mut().push((*error, trace.to_owned())))
    .into()
}

#[test]
fn failed_future_reports_the_original_error_without_consuming_its_snapshot() {
    let (future, finish) = Future::pending();
    let mut tree = WidgetTree::new();
    let snapshots = Snapshots::default();
    let errors = DebugErrors::default();
    let replacement_errors = DebugErrors::default();
    let bounds = Constraints::tight(Size::new(100., 100.));
    let id = tree
        .mount(observed_future(future.clone(), &snapshots, &errors))
        .unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(snapshots.borrow().last(), Some(&Snapshot::waiting()));
    tree.update(
        id,
        observed_future(future.clone(), &snapshots, &replacement_errors),
    )
    .unwrap();
    tree.layout(bounds).unwrap();
    assert!(finish.complete_error_with_stack_trace("bad", "original stack"));
    assert_eq!(snapshots.borrow().last(), Some(&Snapshot::waiting()));
    assert!(errors.borrow().is_empty());
    let expected = if cfg!(debug_assertions) {
        vec![("bad", "original stack".to_owned())]
    } else {
        vec![]
    };
    assert_eq!(*replacement_errors.borrow(), expected);

    tree.layout(bounds).unwrap();
    assert_eq!(
        snapshots.borrow().last(),
        Some(&Snapshot::with_error_and_stack_trace(
            ConnectionState::Done,
            "bad",
            "original stack"
        ))
    );
    tree.update(id, observed_future(future, &snapshots, &replacement_errors))
        .unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(
        *replacement_errors.borrow(),
        expected,
        "rebinding does not replay the error"
    );
}

#[test]
fn debug_observation_is_scoped_to_the_mounted_future() {
    use incular_widgets::Center;

    let (old, finish_old) = Future::pending();
    let (current, finish_current) = Future::pending();
    let mut tree = WidgetTree::new();
    let snapshots = Snapshots::default();
    let errors = DebugErrors::default();
    let bounds = Constraints::tight(Size::new(100., 100.));
    let old_child = observed_future(old, &snapshots, &errors);
    let current_child = observed_future(current, &snapshots, &errors);
    let root = tree.mount(Center::new(old_child.clone()).into()).unwrap();
    tree.layout(bounds).unwrap();

    tree.update(root, Center::new(current_child.clone()).into())
        .unwrap();
    tree.layout(bounds).unwrap();
    assert!(finish_old.complete_error("superseded"));
    assert!(errors.borrow().is_empty());

    tree.update(root, Center::new(SizedBox::shrink()).into())
        .unwrap();
    tree.layout(bounds).unwrap();
    assert!(finish_current.complete_error("unmounted"));
    assert!(errors.borrow().is_empty());

    let ready = Future::error("ready");
    tree.update(
        root,
        Center::new(observed_future(ready, &snapshots, &errors)).into(),
    )
    .unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(
        snapshots.borrow().last(),
        Some(&Snapshot::with_error(ConnectionState::Done, "ready"))
    );
    let expected = if cfg!(debug_assertions) {
        vec![("ready", String::new())]
    } else {
        vec![]
    };
    assert_eq!(*errors.borrow(), expected);
}

#[cfg(debug_assertions)]
#[test]
fn a_panicking_debug_observer_does_not_block_the_other_builders() {
    use incular_core::FlutterError;
    use incular_widgets::Stack;

    let (future, finish) = Future::pending();
    let snapshots = Snapshots::default();
    let errors = DebugErrors::default();
    let panicking = FutureBuilder::new(Some(future.clone()), |_, _| SizedBox::shrink())
        .on_debug_error(|_, _| panic!("debug observer failed"));
    let mut tree = WidgetTree::new();
    tree.mount(
        Stack::new([
            Widget::from(panicking),
            observed_future(future, &snapshots, &errors),
        ])
        .into(),
    )
    .unwrap();
    let bounds = Constraints::tight(Size::new(100., 100.));
    tree.layout(bounds).unwrap();
    let reported = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reported = reported.clone();
            move |details| reported.borrow_mut().push(details.to_string())
        },
        || assert!(finish.complete_error("bad")),
    );
    assert_eq!(reported.borrow().len(), 1);
    assert!(reported.borrow()[0].contains("debug observer failed"));
    assert_eq!(*errors.borrow(), [("bad", String::new())]);
    tree.layout(bounds).unwrap();
    assert_eq!(
        snapshots.borrow().last(),
        Some(&Snapshot::with_error(ConnectionState::Done, "bad"))
    );
}

#[cfg(debug_assertions)]
#[test]
fn cloned_descriptors_observe_once_per_mount_and_unmount_independently() {
    use incular_widgets::Stack;

    for keep_both in [true, false] {
        let (future, finish) = Future::pending();
        let snapshots = Snapshots::default();
        let errors = DebugErrors::default();
        let descriptor = observed_future(future, &snapshots, &errors);
        let a = descriptor.clone().with_key("first");
        let b = descriptor.with_key("second");
        let mut tree = WidgetTree::new();
        let root = tree.mount(Stack::new([a, b.clone()]).into()).unwrap();
        let bounds = Constraints::tight(Size::new(100., 100.));
        tree.layout(bounds).unwrap();
        if !keep_both {
            tree.update(root, Stack::new([b]).into()).unwrap();
            tree.layout(bounds).unwrap();
        }

        assert!(finish.complete_error("bad"));
        assert_eq!(errors.borrow().len(), if keep_both { 2 } else { 1 });
        assert!(
            errors
                .borrow()
                .iter()
                .all(|(error, trace)| *error == "bad" && trace.is_empty())
        );
    }
}
