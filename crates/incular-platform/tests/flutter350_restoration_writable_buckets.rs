use std::{
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

use incular_platform::{
    FlutterRestorationBucketError, FlutterRestorationChannel, FlutterRestorationDebugOwner,
    FlutterRestorationSession, debug_is_serializable_for_restoration,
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

fn child_data<'a>(parent: &'a V, id: &str) -> Option<&'a V> {
    field(parent, "c").and_then(|children| field(children, id))
}

fn value<'a>(bucket: &'a V, key: &str) -> Option<&'a V> {
    field(bucket, "v").and_then(|values| field(values, key))
}

#[test]
fn a_same_id_rename_and_same_parent_adoption_leave_saved_data_clean() {
    let (session, _) = saved_session();
    let root = session.root();
    let child = root.claim_child("child1", None).unwrap();
    let before = session.raw_data().unwrap();
    assert!(child_data(&before, "child1").is_some());
    assert!(!child.rename("child1").unwrap());
    assert_eq!(child.restoration_id().unwrap(), "child1");
    assert!(!root.adopt_child(&child).unwrap());
    assert!(!session.is_dirty());
    assert_eq!(session.raw_data().unwrap(), before);
}

#[test]
fn a_new_name_moves_the_original_data_and_keeps_the_handle() {
    let (session, _) = saved_session();
    let original = session.raw_data().unwrap();
    let root = session.root();
    let owner: FlutterRestorationDebugOwner = Rc::new("owner1");
    let child = root.claim_child("child1", Some(owner.clone())).unwrap();
    let alias = child.clone();
    assert!(!session.is_dirty());
    assert_eq!(child.restoration_id().unwrap(), "child1");
    assert!(child.rename("new-name").unwrap());
    assert_eq!(alias.restoration_id().unwrap(), "new-name");
    assert!(Rc::ptr_eq(&alias.debug_owner().unwrap().unwrap(), &owner));
    let after = flush(&session);
    assert_eq!(child_data(&after, "child1"), None);
    assert_eq!(
        child_data(&after, "new-name"),
        child_data(&original, "child1")
    );
}

#[test]
fn renaming_to_an_occupied_id_reports_the_conflict_only_at_flush() {
    let (session, _) = saved_session();
    let root = session.root();
    let incumbent = root.claim_child("child1", None).unwrap();
    let incoming = root.claim_child("child2", None).unwrap();
    let before = flush(&session);
    assert_eq!(incoming.restoration_id().unwrap(), "child2");
    assert!(incoming.rename("child1").unwrap());
    assert_eq!(incoming.restoration_id().unwrap(), "child1");
    assert_eq!(incumbent.restoration_id().unwrap(), "child1");
    let current = session.raw_data().unwrap();
    assert_eq!(
        child_data(&current, "child1"),
        child_data(&before, "child1")
    );
    assert_eq!(child_data(&current, "child2"), None);
    assert!(matches!(
        session.flush(),
        Err(FlutterRestorationBucketError::DuplicateClaim { parent, child })
            if parent == "root" && child == "child1"
    ));
    assert!(session.is_dirty());
}

#[test]
fn giving_up_a_name_in_the_same_frame_publishes_the_renamed_bucket() {
    let (session, _) = saved_session();
    let root = session.root();
    let incumbent = root.claim_child("child1", None).unwrap();
    let incoming = root.claim_child("child2", None).unwrap();
    let before = flush(&session);
    assert!(child_data(&before, "child1").is_some());
    assert!(child_data(&before, "child2").is_some());
    assert!(incoming.rename("child1").unwrap());
    assert_eq!(incumbent.restoration_id().unwrap(), "child1");
    assert_eq!(incoming.restoration_id().unwrap(), "child1");
    incumbent.dispose().unwrap();
    let after = flush(&session);
    assert_eq!(child_data(&after, "child1"), child_data(&before, "child2"));
    assert_eq!(child_data(&after, "child2"), None);
}

#[test]
fn renaming_a_staged_claim_does_not_replace_the_incumbent() {
    let (session, _) = saved_session();
    let before = session.raw_data().unwrap();
    let root = session.root();
    let incumbent = root.claim_child("child1", None).unwrap();
    let awaiting = root.claim_child("child1", None).unwrap();
    assert!(awaiting.rename("foo").unwrap());
    let after = flush(&session);
    assert_eq!(incumbent.restoration_id().unwrap(), "child1");
    assert_eq!(awaiting.restoration_id().unwrap(), "foo");
    assert_eq!(child_data(&after, "child1"), child_data(&before, "child1"));
    assert_eq!(child_data(&after, "foo"), Some(&map([])));
}

#[test]
fn a_fresh_detached_child_only_schedules_serialization_once_adopted() {
    let (session, _) = saved_session();
    let root = session.root();
    let child = session.empty_bucket("fresh-child", None);
    assert!(!session.is_dirty());
    assert_eq!(
        child_data(&session.raw_data().unwrap(), "fresh-child"),
        None
    );
    assert!(root.adopt_child(&child).unwrap());
    assert!(session.is_dirty());
    child.write("value", V::Int(22)).unwrap();
    let saved = flush(&session);
    assert_eq!(
        value(child_data(&saved, "fresh-child").unwrap(), "value"),
        Some(&V::Int(22))
    );
    child.write("bar", V::String("blabla".into())).unwrap();
    assert!(session.is_dirty());
}

#[test]
fn reparenting_transfers_the_subtree_and_prunes_the_old_child_map() {
    let (session, _) = saved_session();
    let root = session.root();
    let former_parent = root.claim_child("child1", None).unwrap();
    let moving = former_parent.claim_child("childOfChild", None).unwrap();
    moving.write("foo", V::String("bar".into())).unwrap();
    let before = flush(&session);
    let original = child_data(child_data(&before, "child1").unwrap(), "childOfChild").unwrap();
    assert_eq!(value(original, "foo"), Some(&V::String("bar".into())));
    assert!(root.adopt_child(&moving).unwrap());
    let after = flush(&session);
    assert_eq!(field(child_data(&after, "child1").unwrap(), "c"), None);
    assert_eq!(child_data(&after, "childOfChild"), Some(original));
}

#[test]
fn adoption_under_an_occupied_id_fails_only_if_the_incumbent_stays() {
    for release in [false, true] {
        let (session, _) = saved_session();
        let root = session.root();
        let incumbent = root.claim_child("child1", None).unwrap();
        let moving = incumbent.claim_child("child1", None).unwrap();
        moving.write("foo", V::String("bar".into())).unwrap();
        let before = flush(&session);
        let original = child_data(child_data(&before, "child1").unwrap(), "child1").unwrap();
        assert!(root.adopt_child(&moving).unwrap());
        assert!(session.is_dirty());
        if release {
            incumbent.dispose().unwrap();
            assert_eq!(child_data(&flush(&session), "child1"), Some(original));
        } else {
            assert!(matches!(
                session.flush(),
                Err(FlutterRestorationBucketError::DuplicateClaim { parent, child })
                    if parent == "root" && child == "child1"
            ));
        }
    }
}

#[test]
fn adopting_a_pending_child_removes_only_its_original_pending_claim() {
    let (session, _) = saved_session();
    let root = session.root();
    let parent = root.claim_child("child1", None).unwrap();
    let existing_at_root = root.claim_child("child2", None).unwrap();
    flush(&session);
    let existing_under_parent = parent.claim_child("child2", None).unwrap();
    existing_under_parent
        .write("hello", V::String("world".into()))
        .unwrap();
    let pending = parent.claim_child("child2", None).unwrap();
    pending.write("foo", V::String("bar".into())).unwrap();
    assert!(root.adopt_child(&pending).unwrap());
    existing_at_root.dispose().unwrap();
    let after = flush(&session);
    assert_eq!(
        value(child_data(&after, "child2").unwrap(), "foo"),
        Some(&V::String("bar".into()))
    );
    let kept = child_data(child_data(&after, "child1").unwrap(), "child2").unwrap();
    assert_eq!(value(kept, "hello"), Some(&V::String("world".into())));
    assert_eq!(value(kept, "foo"), None);
}

#[test]
fn every_bucket_operation_rejects_a_disposed_handle() {
    fn disposed<T>(result: Result<T, FlutterRestorationBucketError>) {
        assert!(matches!(result, Err(FlutterRestorationBucketError::Disposed(id)) if id == "foo"));
    }

    let session = FlutterRestorationSession::new(None, None);
    let bucket = session.empty_bucket("foo", None);
    let alias = bucket.clone();
    bucket.dispose().unwrap();
    disposed(alias.debug_owner());
    disposed(alias.restoration_id());
    disposed(alias.read("foo"));
    disposed(alias.write("foo", V::Int(10)));
    disposed(alias.remove("foo"));
    disposed(alias.contains("foo"));
    disposed(alias.claim_child("child", None));
    let child = session.empty_bucket("child", None);
    disposed(alias.adopt_child(&child));
    disposed(alias.rename("bar"));
    disposed(alias.dispose());
    assert!(!session.is_dirty());
}

#[test]
fn disposing_claims_removes_their_raw_subtrees_and_then_the_last_children_map() {
    let (session, _) = saved_session();
    let root = session.root();
    let first = root.claim_child("child1", None).unwrap();
    first.claim_child("child1OfChild1", None).unwrap();
    first.claim_child("child2OfChild1", None).unwrap();
    let second = root.claim_child("child2", None).unwrap();
    let before = flush(&session);
    assert!(child_data(&before, "child1").is_some());
    assert!(child_data(&before, "child2").is_some());
    first.dispose().unwrap();
    let after = flush(&session);
    assert_eq!(child_data(&after, "child1"), None);
    assert_eq!(child_data(&after, "child2"), child_data(&before, "child2"));
    second.dispose().unwrap();
    assert_eq!(field(&flush(&session), "c"), None);
}

#[test]
fn invalid_adoptions_are_atomic_and_keep_unclaimed_data_and_owner_identity() {
    let (session, _) = saved_session();
    let root = session.root();
    let moving = session.empty_bucket("child1", None);
    assert!(moving.write("other", V::Int(3)).unwrap());
    assert!(!session.is_dirty());
    let before = session.raw_data().unwrap();
    assert!(matches!(
        root.adopt_child(&moving),
        Err(FlutterRestorationBucketError::UnclaimedSavedChild { .. })
    ));
    let other = FlutterRestorationSession::new(None, None);
    assert!(matches!(
        other.root().adopt_child(&moving),
        Err(FlutterRestorationBucketError::DifferentSession)
    ));
    assert!(matches!(
        moving.adopt_child(&root),
        Err(FlutterRestorationBucketError::AdoptRoot)
    ));
    let nested = moving.claim_child("nested", None).unwrap();
    assert!(matches!(
        nested.adopt_child(&moving),
        Err(FlutterRestorationBucketError::AncestryCycle)
    ));
    assert_eq!(session.raw_data().unwrap(), before);
    assert!(!session.is_dirty());
    assert!(!other.is_dirty());
    assert!(moving.rename("available").unwrap());
    assert!(!session.is_dirty());
    assert!(root.adopt_child(&moving).unwrap());
    let after = flush(&session);
    assert_eq!(child_data(&after, "child1"), child_data(&before, "child1"));
    assert_eq!(
        value(child_data(&after, "available").unwrap(), "other"),
        Some(&V::Int(3))
    );
}

#[test]
fn scalar_write_equality_matches_the_flutter_vm_without_deep_comparing_compounds() {
    let session = FlutterRestorationSession::new(None, None);
    let root = session.root();
    assert!(root.write("number", V::Int(1)).unwrap());
    flush(&session);
    assert!(!root.write("number", V::Float(1.0)).unwrap());
    assert!(!session.is_dirty());
    assert_eq!(root.read("number").unwrap(), Some(V::Int(1)));

    let int = 9_007_199_254_740_993;
    let rounded = 9_007_199_254_740_992.0;
    root.write("number", V::Int(int)).unwrap();
    flush(&session);
    assert!(!root.write("number", V::Float(rounded)).unwrap());
    assert_eq!(root.read("number").unwrap(), Some(V::Int(int)));
    assert!(!session.is_dirty());

    root.remove("number").unwrap();
    root.write("number", V::Float(rounded)).unwrap();
    flush(&session);
    assert!(!root.write("number", V::Int(int)).unwrap());
    assert_eq!(root.read("number").unwrap(), Some(V::Float(rounded)));

    root.write("number", V::Float(-0.0)).unwrap();
    flush(&session);
    assert!(!root.write("number", V::Int(0)).unwrap());
    assert!(!session.is_dirty());
    assert!(matches!(root.read("number").unwrap(), Some(V::Float(v)) if v.is_sign_negative()));

    for _ in 0..2 {
        assert!(root.write("number", V::Float(f64::NAN)).unwrap());
        assert!(matches!(value(&flush(&session), "number"), Some(V::Float(v)) if v.is_nan()));
    }

    for compound in [
        V::List(vec![V::Int(1)]),
        map([("a", V::Int(1))]),
        V::Bytes(vec![22]),
        V::Int32List(vec![22]),
        V::Int64List(vec![22]),
        V::Float32List(vec![22.0]),
        V::Float64List(vec![22.0]),
    ] {
        for _ in 0..2 {
            assert!(root.write("collection", compound.clone()).unwrap());
            assert_eq!(value(&flush(&session), "collection"), Some(&compound));
        }
    }
}

#[test]
fn standard_restoration_values_keep_nested_non_string_keys_through_flush() {
    let session = FlutterRestorationSession::new(None, None);
    let root = session.root();
    let values = [
        ("null", V::Null),
        ("count", V::Int(147823)),
        ("fraction", V::Float(12.43)),
        ("label", V::String("Hello World".into())),
        ("numbers", V::List(vec![V::Int(12), V::Int(13), V::Int(14)])),
        ("keys", map([("v1", V::Int(10)), ("v2", V::Int(23))])),
        (
            "nested",
            map([
                ("hello", V::List(vec![V::Int(12), V::Int(12), V::Int(12)])),
                (
                    "world",
                    V::Map(vec![
                        (V::Int(1), V::Bool(true)),
                        (V::Int(2), V::Bool(false)),
                        (V::Int(4), V::Bool(true)),
                    ]),
                ),
            ]),
        ),
    ];
    for (key, value) in &values {
        assert_eq!(
            debug_is_serializable_for_restoration(value),
            cfg!(debug_assertions)
        );
        assert!(root.write(*key, value.clone()).unwrap());
    }
    let decoded = flush(&session);
    let fields = field(&decoded, "v").unwrap();
    for (key, value) in &values {
        assert_eq!(field(fields, key), Some(value));
    }
}

#[test]
fn debug_restoration_predicate_checks_the_actual_wire_depth_without_dirtying() {
    let session = FlutterRestorationSession::new(None, None);
    let root = session.root();
    root.write("kept", V::Int(5)).unwrap();
    let _ = flush(&session);
    // A typed wire value can still exceed the codec's nesting guard.
    let too_deep = (0..130).fold(V::Int(1), |value, _| V::List(vec![value]));
    assert!(StandardMessageCodec::encode_message(&too_deep).is_err());
    assert!(!debug_is_serializable_for_restoration(&too_deep));
    assert_eq!(root.read("kept").unwrap(), Some(V::Int(5)));
    assert!(!session.is_dirty());
}
