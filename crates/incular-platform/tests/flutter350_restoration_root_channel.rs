use std::{
    cell::{Cell, RefCell},
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::message_codecs::{
    MessageValue as V, MethodCall, StandardMessageCodec, StandardMethodCodec,
};
use incular_platform::{
    FlutterRestorationBucket, FlutterRestorationBucketError, FlutterRestorationBucketHandle,
    FlutterRestorationChannel, FlutterRestorationRoot, FlutterRestorationWritableRoot,
};

fn map(pairs: impl IntoIterator<Item = (&'static str, V)>) -> V {
    V::Map(
        pairs
            .into_iter()
            .map(|(key, value)| (V::String(key.into()), value))
            .collect(),
    )
}

fn data_one() -> V {
    map([
        (
            "v",
            map([
                ("value1", V::Int(10)),
                ("value2", V::String("Hello".into())),
            ]),
        ),
        (
            "c",
            map([("child1", map([("v", map([("another value", V::Int(22))]))]))]),
        ),
    ])
}

fn data_two() -> V {
    map([
        ("v", map([("foo", V::Int(33))])),
        (
            "c",
            map([(
                "childFoo",
                map([("v", map([("bar", V::String("Hello".into()))]))]),
            )]),
        ),
    ])
}

fn update(enabled: bool, data: Option<V>) -> V {
    map([
        ("enabled", V::Bool(enabled)),
        (
            "data",
            data.and_then(|data| StandardMessageCodec::encode_message(&data).unwrap())
                .map_or(V::Null, V::Bytes),
        ),
    ])
}

fn push(channel: &FlutterRestorationChannel, value: V) {
    let packet = StandardMethodCodec::encode_method_call(&MethodCall {
        method: "push".into(),
        arguments: value,
    })
    .unwrap();
    let reply = channel.handle_platform_message(&packet).unwrap().unwrap();
    assert_eq!(
        StandardMethodCodec::decode_envelope(&reply).unwrap(),
        V::Null
    );
}

fn read(root: &mut FlutterRestorationRoot) -> Poll<Option<Rc<FlutterRestorationBucket>>> {
    pin!(root).poll(&mut Context::from_waker(Waker::noop()))
}

fn ready(channel: &FlutterRestorationChannel) -> Option<Rc<FlutterRestorationBucket>> {
    let (mut root, request) = channel.root_bucket().unwrap();
    assert!(request.is_none(), "a known root does not send get");
    match read(&mut root) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("known root must resolve without pumping a frame"),
    }
}

#[test]
fn an_unknown_root_sends_only_one_get_and_completed_reads_share_the_bucket() {
    let channel = FlutterRestorationChannel::default();
    let (mut root, request) = channel.root_bucket().unwrap();
    let request = request.unwrap();
    let call = StandardMethodCodec::decode_method_call(request.payload()).unwrap();
    assert_eq!(call.method, "get");
    assert_eq!(call.arguments, V::Null);
    assert!(read(&mut root).is_pending());
    let (mut later, no_get) = channel.root_bucket().unwrap();
    assert!(no_get.is_none());
    assert!(later.shares_completion_with(&root));
    assert!(read(&mut later).is_pending());

    let reply =
        StandardMethodCodec::encode_success_envelope(&update(true, Some(data_one()))).unwrap();
    assert!(channel.complete_get(&request, Some(&reply)).unwrap());
    let Poll::Ready(Some(root)) = read(&mut root) else {
        panic!("get should complete")
    };
    let Poll::Ready(Some(later)) = read(&mut later) else {
        panic!("shared get should complete")
    };
    assert!(Rc::ptr_eq(&root, &later));
    assert!(Rc::ptr_eq(&root, &ready(&channel).unwrap()));
    assert_eq!(root.read("value1"), Some(&V::Int(10)));
    assert_eq!(root.read("value2"), Some(&V::String("Hello".into())));
    assert_eq!(
        root.child("child1").unwrap().read("another value"),
        Some(&V::Int(22))
    );
}

#[test]
fn push_before_the_first_read_provides_a_synchronous_root_without_get() {
    let channel = FlutterRestorationChannel::default();
    push(&channel, update(true, Some(data_one())));
    assert_eq!(ready(&channel).unwrap().read("value1"), Some(&V::Int(10)));
}

#[test]
fn the_push_consumes_a_pending_get_and_the_delayed_reply_cannot_replace_it() {
    let channel = FlutterRestorationChannel::default();
    let (mut waiting, request) = channel.root_bucket().unwrap();
    let request = request.unwrap();
    assert!(read(&mut waiting).is_pending());
    push(&channel, update(true, Some(data_one())));
    let Poll::Ready(Some(pushed)) = read(&mut waiting) else {
        panic!("push should complete the waiter")
    };
    let stale =
        StandardMethodCodec::encode_success_envelope(&update(true, Some(data_two()))).unwrap();
    assert!(!channel.complete_get(&request, Some(&stale)).unwrap());
    let current = ready(&channel).unwrap();
    assert!(Rc::ptr_eq(&pushed, &current));
    assert_eq!(current.read("value1"), Some(&V::Int(10)));
    assert_eq!(current.read("foo"), None);
}

#[test]
fn the_replacement_listener_can_read_the_new_bucket_synchronously() {
    let channel = Rc::new(FlutterRestorationChannel::default());
    push(&channel, update(true, Some(data_one())));
    let old = ready(&channel).unwrap();
    let observed = Rc::new(RefCell::new(None));
    channel.on_root_changed({
        let channel = Rc::downgrade(&channel);
        let observed = observed.clone();
        move || *observed.borrow_mut() = ready(&channel.upgrade().unwrap())
    });
    push(&channel, update(true, Some(data_two())));
    let new = observed.borrow().clone().unwrap();
    assert!(!Rc::ptr_eq(&old, &new));
    assert_eq!(new.read("foo"), Some(&V::Int(33)));
    assert_eq!(new.read("value1"), None);
    assert_eq!(
        new.child("childFoo").unwrap().read("bar"),
        Some(&V::String("Hello".into()))
    );
    assert!(channel.is_replacing());
    channel.finish_frame();
    assert!(!channel.is_replacing());
}

#[test]
fn a_disabled_reply_is_a_known_absent_root_and_only_changes_notify() {
    let channel = FlutterRestorationChannel::default();
    let events = Rc::new(Cell::new(0));
    channel.on_root_changed({
        let events = events.clone();
        move || events.set(events.get() + 1)
    });
    let (mut root, request) = channel.root_bucket().unwrap();
    assert!(read(&mut root).is_pending());
    assert_eq!(events.get(), 0);
    let response = StandardMethodCodec::encode_success_envelope(&update(false, None)).unwrap();
    assert!(
        channel
            .complete_get(&request.unwrap(), Some(&response))
            .unwrap()
    );
    assert!(matches!(read(&mut root), Poll::Ready(None)));
    assert!(ready(&channel).is_none());
    assert_eq!(events.get(), 0);

    push(&channel, update(true, Some(data_one())));
    assert!(ready(&channel).is_some());
    assert_eq!(events.get(), 1);
    push(&channel, update(false, None));
    assert!(ready(&channel).is_none());
    assert_eq!(events.get(), 2);
}

#[test]
fn a_malformed_push_leaves_a_pending_get_and_does_not_duplicate_its_wake() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::task::Wake;

    struct Counter(AtomicUsize);
    impl Wake for Counter {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    let channel = FlutterRestorationChannel::default();
    let (mut future, request) = channel.root_bucket().unwrap();
    let request = request.unwrap();
    let count = Arc::new(Counter(AtomicUsize::new(0)));
    let waker = Waker::from(count.clone());
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(&mut future);
    assert!(future.as_mut().poll(&mut cx).is_pending());
    assert!(future.as_mut().poll(&mut cx).is_pending());
    let bad = StandardMethodCodec::encode_method_call(&MethodCall {
        method: "push".into(),
        arguments: update(true, Some(map([("c", V::Int(42))]))),
    })
    .unwrap();
    assert!(channel.handle_platform_message(&bad).is_err());
    assert!(future.as_mut().poll(&mut cx).is_pending());
    assert_eq!(count.0.load(Ordering::Relaxed), 0);
    push(&channel, update(true, Some(data_one())));
    assert_eq!(count.0.load(Ordering::Relaxed), 1);
    assert!(matches!(
        future.as_mut().poll(&mut cx),
        Poll::Ready(Some(_))
    ));
    assert!(!channel.complete_get(&request, Some(&[255])).unwrap());
}

#[test]
fn missing_optional_get_is_disabled_but_an_enabled_empty_snapshot_has_a_root() {
    let channel = FlutterRestorationChannel::default();
    let (mut root, request) = channel.root_bucket().unwrap();
    assert!(channel.complete_get(&request.unwrap(), None).unwrap());
    assert!(matches!(read(&mut root), Poll::Ready(None)));
    push(&channel, update(true, None));
    assert!(ready(&channel).unwrap().read("value1").is_none());
    push(
        &channel,
        map([("enabled", V::Bool(true)), ("data", V::Bytes(vec![0]))]),
    );
    assert!(ready(&channel).unwrap().child("child1").is_none());
}

fn poll_writable(
    root: &mut FlutterRestorationWritableRoot,
) -> Poll<Option<FlutterRestorationBucketHandle>> {
    pin!(root).poll(&mut Context::from_waker(Waker::noop()))
}

fn writable_ready(channel: &FlutterRestorationChannel) -> Option<FlutterRestorationBucketHandle> {
    let (mut root, request) = channel.writable_root_bucket().unwrap();
    assert!(request.is_none());
    match poll_writable(&mut root) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a known writable root resolves synchronously"),
    }
}

#[test]
fn a_shared_writable_get_claims_loaded_children_from_the_same_live_root() {
    let channel = FlutterRestorationChannel::default();
    let (mut first, request) = channel.writable_root_bucket().unwrap();
    let request = request.unwrap();
    let actual = StandardMethodCodec::decode_method_call(request.payload()).unwrap();
    assert_eq!(actual.method, "get");
    let (mut second, no_get) = channel.writable_root_bucket().unwrap();
    assert!(no_get.is_none());
    assert!(first.shares_completion_with(&second));
    assert!(poll_writable(&mut first).is_pending());
    assert!(poll_writable(&mut second).is_pending());
    let (mut snapshot, no_get) = channel.root_bucket().unwrap();
    assert!(no_get.is_none());
    assert!(read(&mut snapshot).is_pending());

    let encoded =
        StandardMethodCodec::encode_success_envelope(&update(true, Some(data_one()))).unwrap();
    assert!(channel.complete_get(&request, Some(&encoded)).unwrap());
    let Poll::Ready(Some(first)) = poll_writable(&mut first) else {
        panic!("writable completion did not resolve");
    };
    let Poll::Ready(Some(second)) = poll_writable(&mut second) else {
        panic!("shared completion did not resolve");
    };
    assert!(first.is_same_bucket(&second));
    assert!(first.is_same_bucket(&writable_ready(&channel).unwrap()));
    assert!(matches!(read(&mut snapshot), Poll::Ready(Some(_))));
    assert_eq!(first.read("value1").unwrap(), Some(V::Int(10)));
    assert_eq!(
        first.read("value2").unwrap(),
        Some(V::String("Hello".into()))
    );
    let child = first.claim_child("child1", None).unwrap();
    assert_eq!(child.read("another value").unwrap(), Some(V::Int(22)));
    child.dispose().unwrap();
}

#[test]
fn replacing_a_root_notifies_with_the_new_live_root_before_retiring_the_old_one() {
    let channel = Rc::new(FlutterRestorationChannel::default());
    let (mut waiting, request) = channel.writable_root_bucket().unwrap();
    let encoded =
        StandardMethodCodec::encode_success_envelope(&update(true, Some(data_one()))).unwrap();
    assert!(
        channel
            .complete_get(&request.unwrap(), Some(&encoded))
            .unwrap()
    );
    let Poll::Ready(Some(old)) = poll_writable(&mut waiting) else {
        panic!("first writable root");
    };
    assert_eq!(old.read("value1").unwrap(), Some(V::Int(10)));
    let old_child = old.claim_child("child1", None).unwrap();
    assert_eq!(old_child.read("another value").unwrap(), Some(V::Int(22)));

    let observed = Rc::new(RefCell::new(None));
    channel.on_root_changed({
        let channel = Rc::downgrade(&channel);
        let old = old.clone();
        let observed = observed.clone();
        move || {
            assert_eq!(old.read("value1").unwrap(), Some(V::Int(10)));
            *observed.borrow_mut() = writable_ready(&channel.upgrade().unwrap());
        }
    });
    push(&channel, update(true, Some(data_two())));
    let new = observed.borrow().clone().unwrap();
    assert!(!old.is_same_bucket(&new));
    assert!(new.is_same_bucket(&writable_ready(&channel).unwrap()));
    assert!(matches!(
        old.read("value1"),
        Err(FlutterRestorationBucketError::Disposed(id)) if id == "root"
    ));
    old_child.dispose().unwrap();

    assert_eq!(new.read("foo").unwrap(), Some(V::Int(33)));
    assert_eq!(new.read("value1").unwrap(), None);
    let new_child = new.claim_child("childFoo", None).unwrap();
    assert_eq!(
        new_child.read("bar").unwrap(),
        Some(V::String("Hello".into()))
    );
    new_child.dispose().unwrap();
}

#[test]
fn disabling_and_dropping_the_channel_retire_only_its_current_root() {
    let channel = FlutterRestorationChannel::default();
    push(&channel, update(true, Some(data_one())));
    let first = writable_ready(&channel).unwrap();
    let first_child = first.claim_child("child1", None).unwrap();
    let immutable = ready(&channel).unwrap();
    push(&channel, update(false, None));
    assert!(writable_ready(&channel).is_none());
    assert!(matches!(
        first.read("value1"),
        Err(FlutterRestorationBucketError::Disposed(_))
    ));
    assert_eq!(first_child.read("another value").unwrap(), Some(V::Int(22)));
    assert_eq!(immutable.read("value1"), Some(&V::Int(10)));

    push(&channel, update(true, Some(data_two())));
    let current = writable_ready(&channel).unwrap();
    drop(channel);
    assert!(matches!(
        current.read("foo"),
        Err(FlutterRestorationBucketError::Disposed(_))
    ));
    first_child.dispose().unwrap();
}
