use std::{
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    FlutterRestorationBucketError, FlutterRestorationChannel, FlutterRestorationDebugOwner,
    FlutterRestorationSession,
    message_codecs::{MessageValue as V, MethodCall, StandardMessageCodec, StandardMethodCodec},
};

fn map(entries: impl IntoIterator<Item = (&'static str, V)>) -> V {
    V::Map(
        entries
            .into_iter()
            .map(|(key, value)| (V::String(key.into()), value))
            .collect(),
    )
}

fn field<'a>(node: &'a V, key: &str) -> Option<&'a V> {
    let V::Map(entries) = node else {
        panic!("a raw bucket or field map")
    };
    entries.iter().find_map(|(name, value)| match name {
        V::String(name) if name == key => Some(value),
        _ => None,
    })
}

fn saved_session() -> (FlutterRestorationSession, FlutterRestorationDebugOwner) {
    let raw = map([
        (
            "v",
            map([
                ("value1", V::Int(10)),
                ("value2", V::String("Hello".into())),
            ]),
        ),
        (
            "c",
            map([("child1", map([("v", map([("foo", V::Int(22))]))]))]),
        ),
    ]);
    let encoded = StandardMessageCodec::encode_message(&raw).unwrap().unwrap();
    let packet = StandardMethodCodec::encode_method_call(&MethodCall {
        method: "push".into(),
        arguments: map([("enabled", V::Bool(true)), ("data", V::Bytes(encoded))]),
    })
    .unwrap();
    let channel = FlutterRestorationChannel::default();
    assert!(channel.handle_platform_message(&packet).unwrap().is_some());
    let (snapshot, request) = channel.root_bucket().unwrap();
    assert!(request.is_none());
    let mut snapshot = pin!(snapshot);
    let Poll::Ready(Some(snapshot)) = snapshot
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("pushed root");
    };
    let owner: FlutterRestorationDebugOwner = Rc::new(String::from("manager"));
    (
        FlutterRestorationSession::new(Some(&snapshot), Some(owner.clone())),
        owner,
    )
}

fn flush(session: &FlutterRestorationSession) -> V {
    assert!(session.is_dirty());
    let bytes = session.flush().unwrap().unwrap();
    assert!(!session.is_dirty());
    assert!(session.flush().unwrap().is_none());
    StandardMessageCodec::decode_message(Some(&bytes)).unwrap()
}

#[test]
fn root_bucket_writes_removals_and_explicit_null_publish_the_raw_values() {
    let (session, owner) = saved_session();
    let root = session.root();
    assert_eq!(root.restoration_id().unwrap(), "root");
    assert!(Rc::ptr_eq(&root.debug_owner().unwrap().unwrap(), &owner));
    assert_eq!(root.read("value1").unwrap(), Some(V::Int(10)));
    assert_eq!(
        root.read("value2").unwrap(),
        Some(V::String("Hello".into()))
    );
    assert_eq!(root.read("value3").unwrap(), None);
    assert!(!session.is_dirty());

    assert!(root.write("value1", V::Int(22)).unwrap());
    assert_eq!(root.read("value1").unwrap(), Some(V::Int(22)));
    assert_eq!(
        field(field(&flush(&session), "v").unwrap(), "value1"),
        Some(&V::Int(22))
    );

    assert!(root.write("value3", V::Bool(true)).unwrap());
    assert_eq!(root.read("value3").unwrap(), Some(V::Bool(true)));
    assert_eq!(
        field(field(&flush(&session), "v").unwrap(), "value3"),
        Some(&V::Bool(true))
    );

    assert_eq!(root.remove("value1").unwrap(), Some(V::Int(22)));
    assert_eq!(root.read("value1").unwrap(), None);
    assert_eq!(field(field(&flush(&session), "v").unwrap(), "value1"), None);
    assert_eq!(root.remove("value4").unwrap(), None);
    assert!(!session.is_dirty());

    assert!(root.write("value4", V::Null).unwrap());
    assert!(root.contains("value4").unwrap());
    assert_eq!(root.read("value4").unwrap(), Some(V::Null));
    assert_eq!(
        field(field(&flush(&session), "v").unwrap(), "value4"),
        Some(&V::Null)
    );
    assert!(!root.write("value4", V::Null).unwrap());
    assert!(!session.is_dirty());
}

#[test]
fn claiming_saved_children_preserves_data_and_uses_the_callers_owner() {
    let (session, _) = saved_session();
    let root = session.root();
    let owner: FlutterRestorationDebugOwner = Rc::new(42u32);
    let child = root.claim_child("child1", Some(owner.clone())).unwrap();
    assert!(!session.is_dirty());
    assert_eq!(child.restoration_id().unwrap(), "child1");
    assert!(Rc::ptr_eq(&child.debug_owner().unwrap().unwrap(), &owner));
    assert_eq!(child.read("foo").unwrap(), Some(V::Int(22)));
    child.write("bar", V::Int(44)).unwrap();
    let snapshot = flush(&session);
    let child_values = field(
        field(field(&snapshot, "c").unwrap(), "child1").unwrap(),
        "v",
    )
    .unwrap();
    assert_eq!(field(child_values, "foo"), Some(&V::Int(22)));
    assert_eq!(field(child_values, "bar"), Some(&V::Int(44)));
}

#[test]
fn a_new_claim_has_no_old_values_and_is_serialized_under_its_id() {
    let (session, _) = saved_session();
    let root = session.root();
    let before = session.raw_data().unwrap();
    assert!(field(field(&before, "c").unwrap(), "child2").is_none());
    let owner: FlutterRestorationDebugOwner = Rc::new(String::from("another owner"));
    let child = root.claim_child("child2", Some(owner.clone())).unwrap();
    assert!(session.is_dirty());
    assert_eq!(child.restoration_id().unwrap(), "child2");
    assert!(Rc::ptr_eq(&child.debug_owner().unwrap().unwrap(), &owner));
    assert_eq!(child.read("foo").unwrap(), None);
    child.write("foo", V::Int(55)).unwrap();
    assert_eq!(child.read("foo").unwrap(), Some(V::Int(55)));
    let snapshot = flush(&session);
    let data = field(
        field(field(&snapshot, "c").unwrap(), "child2").unwrap(),
        "v",
    )
    .unwrap();
    assert_eq!(field(data, "foo"), Some(&V::Int(55)));
}

#[test]
fn serializing_after_last_removal_omits_both_empty_raw_maps() {
    let (session, _) = saved_session();
    let root = session.root();
    let child = root.claim_child("child1", None).unwrap();
    assert!(field(&session.raw_data().unwrap(), "c").is_some());
    child.dispose().unwrap();
    assert!(field(&flush(&session), "c").is_none());
    assert!(field(&session.raw_data().unwrap(), "v").is_some());
    assert_eq!(root.remove("value1").unwrap(), Some(V::Int(10)));
    assert_eq!(
        root.remove("value2").unwrap(),
        Some(V::String("Hello".into()))
    );
    assert_eq!(flush(&session), map([]));
}

#[test]
fn a_competing_claim_is_private_until_the_incumbent_disposes() {
    let (session, _) = saved_session();
    let root = session.root();
    let original = root.claim_child("child1", None).unwrap();
    let replacement = root.claim_child("child1", None).unwrap();
    assert_eq!(replacement.read("foo").unwrap(), None);
    replacement.write("replacement", V::Bool(true)).unwrap();
    assert!(
        matches!(session.flush(), Err(FlutterRestorationBucketError::DuplicateClaim { ref parent, ref child })
        if parent == "root" && child == "child1")
    );
    assert!(session.is_dirty());
    assert_eq!(original.read("foo").unwrap(), Some(V::Int(22)));
    original.dispose().unwrap();
    let snapshot = flush(&session);
    let data = field(
        field(field(&snapshot, "c").unwrap(), "child1").unwrap(),
        "v",
    )
    .unwrap();
    assert_eq!(field(data, "replacement"), Some(&V::Bool(true)));
    assert_eq!(field(data, "foo"), None);
    assert!(matches!(
        original.read("foo"),
        Err(FlutterRestorationBucketError::Disposed(_))
    ));
    assert_eq!(
        replacement.read("replacement").unwrap(),
        Some(V::Bool(true))
    );
}

#[test]
fn child_values_write_remove_and_retain_exactly_their_own_raw_data() {
    let (session, _) = saved_session();
    let root = session.root();
    let owner: FlutterRestorationDebugOwner = Rc::new(42u32);
    let child = root.claim_child("child1", Some(owner.clone())).unwrap();
    assert_eq!(child.restoration_id().unwrap(), "child1");
    assert!(Rc::ptr_eq(&child.debug_owner().unwrap().unwrap(), &owner));
    assert_eq!(child.read("foo").unwrap(), Some(V::Int(22)));
    assert_eq!(child.read("bar").unwrap(), None);
    assert!(!session.is_dirty());

    let check = |snapshot: V, key: &str, expected: Option<V>| {
        let child = field(field(&snapshot, "c").unwrap(), "child1").unwrap();
        assert_eq!(field(field(child, "v").unwrap(), key), expected.as_ref());
        assert_eq!(
            field(field(&snapshot, "v").unwrap(), "value1"),
            Some(&V::Int(10))
        );
    };
    child.write("foo", V::Int(44)).unwrap();
    assert_eq!(child.read("foo").unwrap(), Some(V::Int(44)));
    check(flush(&session), "foo", Some(V::Int(44)));
    child.write("value3", V::Bool(true)).unwrap();
    assert_eq!(child.read("value3").unwrap(), Some(V::Bool(true)));
    check(flush(&session), "value3", Some(V::Bool(true)));
    assert_eq!(child.remove("foo").unwrap(), Some(V::Int(44)));
    assert_eq!(child.read("foo").unwrap(), None);
    check(flush(&session), "foo", None);
    assert_eq!(child.remove("value4").unwrap(), None);
    assert!(!session.is_dirty());
    child.write("value4", V::Null).unwrap();
    assert!(child.contains("value4").unwrap());
    check(flush(&session), "value4", Some(V::Null));
}

#[test]
fn an_unencodable_bucket_depth_is_rejected_without_acknowledging_a_save() {
    let session = FlutterRestorationSession::new(None, None);
    let mut parent = session.root();
    for _ in 0..64 {
        parent = parent.claim_child("deep", None).unwrap();
    }
    assert!(matches!(
        session.flush(),
        Err(FlutterRestorationBucketError::Codec(_))
    ));
    assert!(session.is_dirty());
}
