use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    AsyncSnapshot, Column, ConnectionState, FutureBuilder, SizedBox, StreamAlreadyListened,
    StreamBuilder, StreamEvent, UiFuture, Widget, internal::WidgetTree,
};

type Future = UiFuture<&'static str, &'static str>;
type Snapshot = AsyncSnapshot<&'static str, &'static str>;
type Observation = Rc<RefCell<Option<Snapshot>>>;

struct Builders {
    tree: WidgetTree,
    future: Observation,
    stream: Observation,
}

impl Builders {
    fn mount(future: Option<Future>, initial: Option<&'static str>) -> Self {
        let recent_future = Observation::default();
        let recent_stream = Observation::default();
        let observe_future = recent_future.clone();
        let observe_stream = recent_stream.clone();
        let stream = future.as_ref().map(Future::as_stream);
        let mut one = FutureBuilder::new(future, move |_, snapshot| {
            observe_future.replace(Some(snapshot.clone()));
            SizedBox::shrink()
        });
        let mut two = StreamBuilder::new(stream, move |_, snapshot| {
            observe_stream.replace(Some(snapshot.clone()));
            SizedBox::shrink()
        });
        if let Some(initial) = initial {
            one = one.initial_data(initial);
            two = two.initial_data(initial);
        }
        let children: [Widget; 2] = [one.into(), two.into()];
        let mut tree = WidgetTree::new();
        tree.mount(Column::new(children).into()).unwrap();
        let mut fixture = Self {
            tree,
            stream: recent_stream,
            future: recent_future,
        };
        fixture.frame();
        fixture
    }

    fn frame(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
    }

    fn expect_both(&self, snapshot: &Snapshot) {
        assert_eq!(self.future.borrow().as_ref(), Some(snapshot));
        assert_eq!(self.stream.borrow().as_ref(), Some(snapshot));
    }
}

#[test]
fn both_builders_complete_to_the_same_data() {
    let (future, completion) = Future::pending();
    let mut builders = Builders::mount(Some(future), None);
    builders.expect_both(&Snapshot::waiting());
    assert!(completion.complete("hello"));
    builders.frame();
    builders.expect_both(&Snapshot::with_data(ConnectionState::Done, "hello"));
}

#[test]
fn both_builders_complete_to_the_same_error_and_default_empty_trace() {
    let (future, completion) = Future::pending();
    let mut builders = Builders::mount(Some(future), None);
    builders.expect_both(&Snapshot::waiting());
    assert!(completion.complete_error("bad"));
    builders.frame();
    builders.expect_both(&Snapshot::with_error(ConnectionState::Done, "bad"));
    assert_eq!(
        builders.stream.borrow().as_ref().unwrap().stack_trace(),
        Some("")
    );
}

#[test]
fn both_builders_receive_the_original_supplied_trace() {
    let (future, completion) = Future::pending();
    let trace: Rc<str> = Rc::from("trace");
    let mut builders = Builders::mount(Some(future), None);
    builders.expect_both(&Snapshot::waiting());
    assert!(completion.complete_error_with_stack_trace("bad", trace.clone()));
    builders.frame();
    builders.expect_both(&Snapshot::with_error_and_stack_trace(
        ConnectionState::Done,
        "bad",
        trace.clone(),
    ));
    for snapshot in [&builders.future, &builders.stream] {
        let snapshot = snapshot.borrow();
        assert!(std::ptr::eq(
            snapshot.as_ref().unwrap().stack_trace().unwrap(),
            trace.as_ref()
        ));
    }
}

#[test]
fn both_builders_are_disconnected_without_a_source() {
    Builders::mount(None, None).expect_both(&Snapshot::nothing());
}

#[test]
fn both_builders_have_initial_data_when_the_source_is_absent() {
    Builders::mount(None, Some("I")).expect_both(&Snapshot::with_data(ConnectionState::None, "I"));
}

#[test]
fn both_builders_keep_initial_data_while_waiting_then_replace_it() {
    let (future, completion) = Future::pending();
    let mut builders = Builders::mount(Some(future), Some("I"));
    builders.expect_both(&Snapshot::with_data(ConnectionState::Waiting, "I"));
    assert!(completion.complete("hello"));
    builders.frame();
    builders.expect_both(&Snapshot::with_data(ConnectionState::Done, "hello"));
}

#[test]
fn a_future_stream_buffers_the_only_result_until_the_first_subscription() {
    let (future, completion) = Future::pending();
    let stream = future.as_stream();
    assert!(completion.complete("hello"));
    assert!(stream.is_closed());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let observed = seen.clone();
    let lease = stream
        .try_listen(move |event| observed.borrow_mut().push(event.clone()))
        .unwrap();
    assert_eq!(
        &*seen.borrow(),
        &[StreamEvent::Data("hello"), StreamEvent::Done]
    );
    drop(lease);
    assert_eq!(
        stream.try_listen(|_| unreachable!()).err(),
        Some(StreamAlreadyListened)
    );
}

#[test]
fn canceling_a_future_stream_subscription_cannot_deliver_or_reopen() {
    let (future, completion) = Future::pending();
    let stream = future.as_stream();
    let delivered = Rc::new(RefCell::new(Vec::new()));
    let observed = delivered.clone();
    let subscription = stream.listen(move |event| observed.borrow_mut().push(event.clone()));
    drop(subscription);
    assert!(completion.complete("ignored"));
    assert!(stream.is_closed());
    assert!(delivered.borrow().is_empty());
    assert_eq!(
        stream.try_listen(|_| unreachable!()).err(),
        Some(StreamAlreadyListened)
    );
}

#[test]
fn a_subscription_keeps_the_temporary_future_stream_alive() {
    let (future, completion) = Future::pending();
    let delivered = Rc::new(RefCell::new(Vec::new()));
    let observed = delivered.clone();
    let _subscription = future
        .as_stream()
        .try_listen(move |event| observed.borrow_mut().push(event.clone()))
        .unwrap();
    assert!(completion.complete("hello"));
    assert_eq!(
        &*delivered.borrow(),
        &[StreamEvent::Data("hello"), StreamEvent::Done]
    );
}
