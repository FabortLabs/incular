//! Flutter services/restoration_test.dart:238 and :279 with real frame callbacks.

use std::{
    cell::RefCell,
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular_animation::scheduler::{add_post_frame_callback, has_scheduled_frame, schedule_frame};
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{
    FlutterRestorationBucketError, FlutterRestorationBucketHandle, FlutterRestorationGet,
    FlutterRestorationWritableRoot,
    message_codecs::{MessageValue as V, MethodCall, StandardMessageCodec, StandardMethodCodec},
};
use incular_runtime::{FlutterRestorationBinding, Runtime};
use incular_widgets::Widget;

fn map(pairs: impl IntoIterator<Item = (&'static str, V)>) -> V {
    V::Map(
        pairs
            .into_iter()
            .map(|(key, value)| (V::String(key.into()), value))
            .collect(),
    )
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

fn initial_data(foo_value: Option<i64>) -> V {
    let mut values = vec![
        ("value1", V::Int(10)),
        ("value2", V::String("Hello".into())),
    ];
    if let Some(foo_value) = foo_value {
        values.insert(0, ("foo", V::Int(foo_value)));
    }
    map([
        ("v", map(values)),
        (
            "c",
            map([("child1", map([("v", map([("another value", V::Int(22))]))]))]),
        ),
    ])
}

fn complete_get(binding: &FlutterRestorationBinding, request: FlutterRestorationGet) {
    let reply =
        StandardMethodCodec::encode_success_envelope(&update(true, Some(initial_data(None))))
            .unwrap();
    assert!(
        binding
            .channel()
            .complete_get(&request, Some(&reply))
            .unwrap()
    );
}

fn poll_root(
    root: &mut FlutterRestorationWritableRoot,
) -> Poll<Option<FlutterRestorationBucketHandle>> {
    pin!(root).poll(&mut Context::from_waker(Waker::noop()))
}

fn ready(binding: &FlutterRestorationBinding) -> Option<FlutterRestorationBucketHandle> {
    let (mut root, get) = binding.channel().writable_root_bucket().unwrap();
    assert!(get.is_none());
    match poll_root(&mut root) {
        Poll::Ready(root) => root,
        Poll::Pending => panic!("known generation must complete synchronously"),
    }
}

fn push(binding: &FlutterRestorationBinding, enabled: bool) {
    let payload = StandardMethodCodec::encode_method_call(&MethodCall {
        method: "push".into(),
        arguments: update(enabled, None),
    })
    .unwrap();
    let reply = binding
        .channel()
        .handle_platform_message(&payload)
        .unwrap()
        .unwrap();
    assert_eq!(
        StandardMethodCodec::decode_envelope(&reply).unwrap(),
        V::Null
    );
}

fn start() -> (Runtime, Constraints, Instant) {
    let size = Size::new(100., 100.);
    let bounds = Constraints::tight(size);
    let mut runtime = Runtime::new(Widget::box_(size, Color::WHITE)).unwrap();
    let base = Instant::now();
    runtime.run_frame_at(bounds, base).unwrap();
    (runtime, bounds, base)
}

fn decode_put(packet: &[u8]) -> V {
    let call = StandardMethodCodec::decode_method_call(packet).unwrap();
    assert_eq!(call.method, "put");
    let V::Bytes(bytes) = call.arguments else {
        panic!("Flutter's put takes one Uint8List");
    };
    StandardMessageCodec::decode_message(Some(&bytes)).unwrap()
}

#[test]
fn scheduled_frames_defer_put_but_an_idle_flush_sends_immediately() {
    let (mut runtime, bounds, base) = start();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let binding = FlutterRestorationBinding::new({
        let calls = calls.clone();
        move |result| calls.borrow_mut().push(decode_put(&result.unwrap()))
    });
    let (mut waiting, get) = binding.channel().writable_root_bucket().unwrap();
    let request = get.unwrap();
    assert_eq!(
        StandardMethodCodec::decode_method_call(request.payload())
            .unwrap()
            .method,
        "get"
    );
    assert!(poll_root(&mut waiting).is_pending());
    complete_get(&binding, request);
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(16))
        .unwrap();
    let root = ready(&binding).unwrap();
    assert!(calls.borrow().is_empty());

    schedule_frame();
    root.write("foo", V::Int(1)).unwrap();
    binding.flush_data();
    assert!(calls.borrow().is_empty());
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(32))
        .unwrap();
    assert_eq!(*calls.borrow(), vec![initial_data(Some(1))]);
    calls.borrow_mut().clear();

    root.write("foo", V::Int(2)).unwrap();
    assert!(!has_scheduled_frame(), "writes must not request a frame");
    binding.flush_data();
    assert_eq!(*calls.borrow(), vec![initial_data(Some(2))]);
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(48))
        .unwrap();
    assert_eq!(
        calls.borrow().len(),
        1,
        "the old callback must not send twice"
    );
}

#[test]
fn replacement_is_visible_on_the_channel_and_buckets_until_the_real_post_frame() {
    let (mut runtime, bounds, base) = start();
    let binding = FlutterRestorationBinding::new(|_| panic!("read-only lifecycle must not put"));
    assert!(!binding.channel().is_replacing());
    let (mut waiting, get) = binding.channel().writable_root_bucket().unwrap();
    complete_get(&binding, get.unwrap());
    let Poll::Ready(Some(first)) = poll_root(&mut waiting) else {
        panic!("first generation");
    };
    assert!(!first.is_replacing().unwrap());
    assert!(!binding.channel().is_replacing());
    schedule_frame();
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(16))
        .unwrap();
    assert!(!first.is_replacing().unwrap());

    push(&binding, true);
    let second = ready(&binding).unwrap();
    assert!(!second.is_same_bucket(&first));
    assert!(binding.channel().is_replacing());
    assert!(second.is_replacing().unwrap());
    assert!(
        !has_scheduled_frame(),
        "reset callback does not request a frame"
    );
    assert!(
        binding.channel().is_replacing(),
        "remaining idle does not clear the flag"
    );
    schedule_frame();
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(32))
        .unwrap();
    assert!(!binding.channel().is_replacing());
    assert!(!second.is_replacing().unwrap());

    push(&binding, false);
    assert!(ready(&binding).is_none());
    assert!(!binding.channel().is_replacing());
    schedule_frame();
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(48))
        .unwrap();
    assert!(!binding.channel().is_replacing());
}

#[test]
fn a_stale_post_frame_save_cannot_preempt_a_new_write() {
    let (mut runtime, bounds, base) = start();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let binding = FlutterRestorationBinding::new({
        let calls = calls.clone();
        move |result| calls.borrow_mut().push(decode_put(&result.unwrap()))
    });
    push(&binding, true);
    let root = ready(&binding).unwrap();
    root.write("value", V::Int(1)).unwrap();
    binding.flush_data();
    assert_eq!(
        *calls.borrow(),
        vec![map([("v", map([("value", V::Int(1))]))])]
    );

    add_post_frame_callback({
        let root = root.clone();
        move |_| {
            root.write("value", V::Int(3)).unwrap();
        }
    });
    root.write("value", V::Int(2)).unwrap();
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(16))
        .unwrap();
    assert_eq!(
        *calls.borrow(),
        vec![
            map([("v", map([("value", V::Int(1))]))]),
            map([("v", map([("value", V::Int(3))]))]),
        ]
    );
}

#[test]
fn invalid_ownership_is_reported_without_sending_partial_data() {
    let (mut runtime, bounds, base) = start();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let binding = FlutterRestorationBinding::new({
        let calls = calls.clone();
        move |result| calls.borrow_mut().push(result)
    });
    push(&binding, true);
    let root = ready(&binding).unwrap();
    let first = root.claim_child("child", None).unwrap();
    let second = root.claim_child("child", None).unwrap();
    second.write("meaning", V::Int(42)).unwrap();
    schedule_frame();
    runtime
        .run_frame_at(bounds, base + Duration::from_millis(16))
        .unwrap();
    assert!(matches!(
        calls.borrow().as_slice(),
        [Err(incular_platform::FlutterRestorationError::Bucket(
            FlutterRestorationBucketError::DuplicateClaim { .. }
        ))]
    ));
    first.dispose().unwrap();
    binding.flush_data();
    assert_eq!(
        decode_put(calls.borrow()[1].as_ref().unwrap()),
        map([(
            "c",
            map([("child", map([("v", map([("meaning", V::Int(42))]))]))])
        )])
    );
}
