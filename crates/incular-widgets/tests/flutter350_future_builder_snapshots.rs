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
