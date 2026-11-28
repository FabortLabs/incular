use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    AsyncSnapshot, BuildContext, ConnectionState, SizedBox, StreamBuilder, StreamBuilderBase,
    UiStream, UiStreamController, Widget,
    internal::{ElementId, WidgetTree},
};

type Stream = UiStream<&'static str, &'static str>;
type Snapshot = AsyncSnapshot<&'static str, &'static str>;
type Latest = Rc<RefCell<Option<Snapshot>>>;
type Controller = UiStreamController<&'static str, &'static str>;

struct Builder {
    tree: WidgetTree,
    root: ElementId,
    latest: Latest,
}

impl Builder {
    fn description(
        latest: &Latest,
        stream: Option<Stream>,
        initial: Option<&'static str>,
    ) -> Widget {
        let observed = latest.clone();
        let builder = StreamBuilder::new(stream, move |_, snapshot| {
            observed.replace(Some(snapshot.clone()));
            SizedBox::shrink()
        });
        if let Some(initial) = initial {
            builder.initial_data(initial).into()
        } else {
            builder.into()
        }
    }

    fn mount(stream: Option<Stream>, initial: Option<&'static str>) -> Self {
        let latest = Latest::default();
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(Self::description(&latest, stream, initial))
            .unwrap();
        let mut fixture = Self { tree, root, latest };
        fixture.frame();
        fixture
    }

    fn update(&mut self, stream: Option<Stream>, initial: Option<&'static str>) {
        self.tree
            .update(self.root, Self::description(&self.latest, stream, initial))
            .unwrap();
        self.frame();
    }

    fn frame(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
    }

    fn last(&self) -> Snapshot {
        self.latest.borrow().as_ref().unwrap().clone()
    }
}

#[test]
fn connecting_a_stream_changes_none_to_waiting() {
    let source = Controller::new();
    let mut builder = Builder::mount(None, None);
    assert_eq!(builder.last(), Snapshot::nothing());
    builder.update(Some(source.stream()), None);
    assert_eq!(builder.last(), Snapshot::waiting());
}

#[test]
fn disconnecting_a_waiting_stream_leaves_no_subscription_or_data() {
    let source = Controller::new();
    let mut builder = Builder::mount(Some(source.stream()), None);
    assert_eq!(builder.last(), Snapshot::waiting());
    builder.update(None, None);
    assert_eq!(builder.last(), Snapshot::nothing());
    source.add("late");
    assert!(!builder.tree.has_dirty_dependencies());
    builder.frame();
    assert_eq!(builder.last(), Snapshot::nothing());
}

#[test]
fn replacing_a_stream_ignores_events_from_the_old_controller() {
    let a = Controller::new();
    let b = Controller::new();
    let mut builder = Builder::mount(Some(a.stream()), None);
    assert_eq!(builder.last(), Snapshot::waiting());
    builder.update(Some(b.stream()), None);
    b.add("B");
    a.add("A");
    builder.frame();
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::Active, "B")
    );
}

#[test]
fn each_data_error_and_done_snapshot_reflects_the_last_ordered_event() {
    let source = Controller::new();
    let mut builder = Builder::mount(Some(source.stream()), None);
    assert_eq!(builder.last(), Snapshot::waiting());
    source.add("1");
    source.add("2");
    builder.frame();
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::Active, "2")
    );

    source.add("3");
    let trace: Rc<str> = Rc::from("trace");
    source.add_error_with_stack_trace("bad", trace.clone());
    builder.frame();
    let failure = builder.last();
    assert_eq!(failure.connection_state, ConnectionState::Active);
    assert_eq!(failure.error, Some("bad"));
    assert_eq!(failure.data, None);
    assert!(std::ptr::eq(failure.stack_trace().unwrap(), trace.as_ref()));

    source.add("4");
    source.close();
    builder.frame();
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::Done, "4")
    );
    source.add_error_with_stack_trace("closed", "unexpected");
    assert!(!builder.tree.has_dirty_dependencies());
}

#[test]
fn initial_data_is_visible_during_the_first_waiting_build() {
    let source = Controller::new();
    let builder = Builder::mount(Some(source.stream()), Some("I"));
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::Waiting, "I")
    );
}

#[test]
fn reconfiguring_a_stream_builder_does_not_replace_its_original_initial_data() {
    let source = Controller::new();
    let mut builder = Builder::mount(None, Some("I"));
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::None, "I")
    );
    builder.update(Some(source.stream()), Some("Ignored"));
    assert_eq!(
        builder.last(),
        Snapshot::with_data(ConnectionState::Waiting, "I")
    );
}

struct Collector {
    stream: Option<Stream>,
    observed: Rc<RefCell<String>>,
}

impl StreamBuilderBase for Collector {
    type Data = &'static str;
    type Error = &'static str;
    type Summary = Vec<String>;

    fn stream(&self) -> Option<Stream> {
        self.stream.clone()
    }

    fn initial(&self) -> Self::Summary {
        Vec::new()
    }

    fn after_connected(&self, mut current: Self::Summary) -> Self::Summary {
        current.push("conn".into());
        current
    }

    fn after_data(&self, mut current: Self::Summary, data: Self::Data) -> Self::Summary {
        current.push(format!("data:{data}"));
        current
    }

    fn after_error_with_stack_trace(
        &self,
        mut current: Self::Summary,
        error: Self::Error,
        stack_trace: Rc<str>,
    ) -> Self::Summary {
        current.push(format!("error:{error} stackTrace:{stack_trace}"));
        current
    }

    fn after_done(&self, mut current: Self::Summary) -> Self::Summary {
        current.push("done".into());
        current
    }

    fn after_disconnected(&self, mut current: Self::Summary) -> Self::Summary {
        current.push("disc".into());
        current
    }

    fn build(&self, _: &BuildContext<'_>, summary: &Self::Summary) -> Widget {
        self.observed.replace(summary.join(", "));
        SizedBox::shrink().into()
    }
}

#[test]
fn custom_stream_folds_keep_connection_order_reject_stale_events_and_receive_traces() {
    let view = Constraints::tight(Size::new(100., 100.));
    let observed = Rc::new(RefCell::new(String::new()));
    let collector = |stream| {
        Collector {
            stream,
            observed: observed.clone(),
        }
        .into_widget()
    };
    let mut tree = WidgetTree::new();
    let a = Controller::new();
    let b = Controller::new();

    // No stream, then a first subscription.
    let root = tree.mount(collector(None)).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(&*observed.borrow(), "");
    tree.update(root, collector(Some(a.stream()))).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(&*observed.borrow(), "conn");
    tree.update(root, collector(None)).unwrap();
    tree.layout(view).unwrap();
    assert_eq!(&*observed.borrow(), "conn, disc");

    // Replacement is disconnect then connect; only B contributes its data.
    let root = tree.mount(collector(Some(a.stream()))).unwrap();
    tree.layout(view).unwrap();
    tree.update(root, collector(Some(b.stream()))).unwrap();
    tree.layout(view).unwrap();
    a.add("A");
    b.add("B");
    tree.layout(view).unwrap();
    assert_eq!(&*observed.borrow(), "conn, disc, conn, data:B");

    let c = Controller::new();
    tree.mount(collector(Some(c.stream()))).unwrap();
    tree.layout(view).unwrap();
    c.add("1");
    c.add_error_with_stack_trace("bad", "trace");
    c.add("2");
    c.close();
    tree.layout(view).unwrap();
    assert_eq!(
        &*observed.borrow(),
        "conn, data:1, error:bad stackTrace:trace, data:2, done"
    );
}
