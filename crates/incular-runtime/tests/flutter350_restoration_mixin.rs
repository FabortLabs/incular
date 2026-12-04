//! Mounted restorable-property initialization against Flutter's
//! widgets/restoration_mixin_test.dart.
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use incular_config::Constraints;
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, Restorable, RestorablePropertyDisposed,
    RestorationConfig, RestorationHandle, Runtime,
};
use incular_widgets::{Builder, SizedBox, UnmanagedRestorationScope, Widget, internal::Key};
use serde_json::{Value, json};

fn key(name: &str) -> RestorationKey {
    RestorationKey::new(name).unwrap()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BucketCall {
    Read(Vec<RestorationKey>),
    Write(Vec<RestorationKey>, Value),
    Remove(Vec<RestorationKey>),
}

#[derive(Default)]
struct Bucket {
    values: RefCell<HashMap<Vec<RestorationKey>, Value>>,
    calls: RefCell<Vec<BucketCall>>,
}

impl RestorationBackend for Bucket {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.calls
            .borrow_mut()
            .push(BucketCall::Read(path.to_vec()));
        self.values.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.calls
            .borrow_mut()
            .push(BucketCall::Write(path.to_vec(), value.clone()));
        self.values.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.calls
            .borrow_mut()
            .push(BucketCall::Remove(path.to_vec()));
        self.values.borrow_mut().remove(path);
    }
}

fn observing(value: Restorable<i32>, builds: Rc<RefCell<Vec<i32>>>) -> Widget {
    Builder::new(move |_| {
        let val = value.get();
        builds.borrow_mut().push(val);
        Widget::from(SizedBox::square(val as f32)).with_key("restored-output")
    })
    .into()
}

fn run_frame(runtime: &mut Runtime) -> Size {
    runtime
        .run_frame(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    let tree = runtime.tree();
    let output = tree
        .element_with_key(&Key::from("restored-output"))
        .unwrap();
    tree.render_size(tree.render_id(output).unwrap()).unwrap()
}

#[test]
fn mount_with_an_empty_scope_seeds_the_default_under_the_child_id_once() {
    let backing = Rc::new(Bucket::default());
    let root = RestorationScope::root(backing.clone());
    let id = key("hello world 1234");
    let path = vec![id.clone(), key("foo")];
    assert!(backing.values.borrow().is_empty());
    let property = Restorable::detached(key("foo"), 10);
    let builds = Rc::new(RefCell::new(Vec::new()));
    let child = observing(property.clone(), builds.clone());
    let mut runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(
            root.child(id),
            property.bind_to_ambient_scope(child),
        )
        .into(),
    )
    .unwrap();

    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(*builds.borrow(), [10]);
    assert_eq!(
        *backing.calls.borrow(),
        [
            BucketCall::Read(path.clone()),
            BucketCall::Write(path.clone(), json!(10))
        ]
    );
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(10)));
}

#[test]
fn mounting_a_preclaimed_scope_restores_existing_data_without_writing_again() {
    let backing = Rc::new(Bucket::default());
    let root = RestorationScope::root(backing.clone());
    let scope = root.child(key("child1"));
    let path = vec![key("child1"), key("foo")];
    backing.values.borrow_mut().insert(path.clone(), json!(22));

    let property = Restorable::from_scope(scope.clone(), key("foo"), 10);
    let builds = Rc::new(RefCell::new(Vec::new()));
    let child = observing(property.clone(), builds.clone());
    let mut runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(scope, property.bind_to_ambient_scope(child)).into(),
    )
    .unwrap();

    assert_eq!(run_frame(&mut runtime), Size::new(22., 22.));
    assert_eq!(run_frame(&mut runtime), Size::new(22., 22.));
    assert_eq!(*builds.borrow(), [22]);
    assert_eq!(*backing.calls.borrow(), [BucketCall::Read(path)]);
}

fn open_store(
    store: Arc<InMemoryRestorationStore>,
) -> (Application, RestorationHandle, RestorationScope) {
    let runtime_owner = Rc::new(RefCell::new(None));
    let app = Application::new_with_restoration(
        WindowOptions::default(),
        RestorationConfig::new("org.incular.flutter350.restoration-mixin", 1, store.clone()),
        {
            let runtime_owner = runtime_owner.clone();
            move |context| {
                runtime_owner.replace(Some((
                    context.restoration().unwrap(),
                    context.restoration_scope().unwrap(),
                )));
                SizedBox::shrink().into()
            }
        },
    )
    .unwrap();
    let (handle, root) = runtime_owner.borrow_mut().take().unwrap();
    (app, handle, root)
}

#[test]
fn a_live_mounted_scope_can_be_claimed_and_checkpoints_the_seeded_property() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let scope = root.child(key("hello world 1234"));
    let claim = handle.claim_scope(&scope).unwrap();
    assert!(handle.claim_scope(&scope).is_err());
    assert_eq!(scope.get_json(&key("foo")), None);

    let property = Restorable::detached(key("foo"), 10);
    let builds = Rc::new(RefCell::new(Vec::new()));
    let child = observing(property.clone(), builds);
    let mut runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(scope.clone(), property.bind_to_ambient_scope(child))
            .into(),
    )
    .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(scope.get_json(&key("foo")), Some(json!(10)));
    drop(runtime);
    drop(claim);
    app.shutdown();

    let checkpoint: Value = serde_json::from_slice(&store.bytes().unwrap()).unwrap();
    let complete_path = scope
        .path()
        .iter()
        .map(RestorationKey::as_str)
        .chain(["foo"])
        .collect::<Vec<_>>()
        .join("/");
    assert_eq!(checkpoint["state"][complete_path], json!(10));
}

fn mount_counter(scope: RestorationScope) -> (Runtime, Restorable<i32>) {
    let property = Restorable::detached(key("foo"), 10);
    let child = observing(property.clone(), Rc::new(RefCell::new(Vec::new())));
    let runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(scope, property.bind_to_ambient_scope(child)).into(),
    )
    .unwrap();
    (runtime, property)
}

#[test]
fn disabled_property_still_updates_the_mounted_child_but_not_the_saved_bucket() {
    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let path = vec![key("widget"), key("foo")];
    let (mut runtime, property) = mount_counter(scope.clone());
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    let clone = property.clone();
    assert!(property.set(30));
    assert_eq!(run_frame(&mut runtime), Size::new(30., 30.));
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(30)));
    backing.calls.borrow_mut().clear();

    assert!(property.set_enabled(false));
    assert!(!clone.is_enabled());
    assert!(!clone.set_enabled(false));
    assert_eq!(run_frame(&mut runtime), Size::new(30., 30.));
    assert!(clone.set(40));
    assert_eq!(run_frame(&mut runtime), Size::new(40., 40.));
    assert!(!backing.values.borrow().contains_key(&path));
    assert_eq!(*backing.calls.borrow(), [BucketCall::Remove(path.clone())]);

    drop(runtime);
    let (mut restarted, fresh) = mount_counter(scope);
    assert_eq!(run_frame(&mut restarted), Size::new(10., 10.));
    assert_eq!(fresh.get(), 10);
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(10)));
}

#[test]
fn reenabling_a_live_property_checkpoints_the_new_value_for_remount() {
    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let path = vec![key("widget"), key("foo")];
    let (mut runtime, property) = mount_counter(scope.clone());
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));

    assert!(property.set_enabled(false));
    assert!(property.set(40));
    assert_eq!(run_frame(&mut runtime), Size::new(40., 40.));
    assert!(!backing.values.borrow().contains_key(&path));
    backing.calls.borrow_mut().clear();

    assert!(property.set_enabled(true));
    assert!(property.is_enabled());
    assert!(!property.set_enabled(true));
    assert_eq!(run_frame(&mut runtime), Size::new(40., 40.));
    assert_eq!(
        *backing.calls.borrow(),
        [BucketCall::Write(path.clone(), json!(40))]
    );
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(40)));

    drop(runtime);
    let (mut restarted, fresh) = mount_counter(scope);
    run_frame(&mut restarted);
    assert_eq!(run_frame(&mut restarted), Size::new(40., 40.));
    assert_eq!(fresh.get(), 40);
}

#[test]
fn disabling_before_attachment_does_not_seed_an_empty_scope() {
    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("new"));
    let property = Restorable::detached(key("foo"), 10);
    assert!(property.set_enabled(false));
    assert!(property.rebind_scope(Some(scope)));
    assert!(property.set(40));
    assert!(backing.values.borrow().is_empty());
    assert!(property.set_enabled(true));
    assert_eq!(
        backing.values.borrow().get(&vec![key("new"), key("foo")]),
        Some(&json!(40))
    );
}

#[test]
fn disposing_the_property_leaves_data_for_its_replacement_and_stops_all_old_writers() {
    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let id = key("additional");
    let path = vec![key("widget"), id.clone()];
    let additional = Restorable::detached(id.clone(), 11);
    let child = observing(additional.clone(), Rc::new(RefCell::new(Vec::new())));
    let mut runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(
            scope.clone(),
            additional.bind_to_ambient_scope(child),
        )
        .into(),
    )
    .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(11)));
    backing.calls.borrow_mut().clear();

    additional.dispose().unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    assert!(backing.calls.borrow().is_empty());
    let replacement = Restorable::from_scope(scope.clone(), id, 22);
    assert_eq!(replacement.get(), 11);
    assert_eq!(*backing.calls.borrow(), [BucketCall::Read(path.clone())]);

    let old_clone = additional.clone();
    assert!(old_clone.set(40));
    assert!(!old_clone.rebind_scope(Some(scope)));
    old_clone.remove();
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(11)));
    assert_eq!(old_clone.dispose(), Err(RestorablePropertyDisposed));
}

#[test]
fn a_detached_property_reports_a_second_disposal_across_clones() {
    let detached = Restorable::detached(key("foo"), 10);
    let clone = detached.clone();
    assert_eq!(detached.dispose(), Ok(()));
    assert_eq!(clone.dispose(), Err(RestorablePropertyDisposed));
    clone.remove();
    assert_eq!(detached.dispose(), Err(RestorablePropertyDisposed));
}

#[test]
fn unregistering_an_additional_property_erases_the_checkpoint_but_leaves_local_state() {
    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let id = key("additional");
    let path = vec![key("widget"), id.clone()];
    let additional = Restorable::detached(id.clone(), 11);
    let child = observing(additional.clone(), Rc::new(RefCell::new(Vec::new())));
    let mut runtime = Runtime::new(
        UnmanagedRestorationScope::with_scope(
            scope.clone(),
            additional.bind_to_ambient_scope(child),
        )
        .into(),
    )
    .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(11)));

    additional.remove();
    assert!(!backing.values.borrow().contains_key(&path));
    // Unlike a Flutter property whose .value asserts while unregistered,
    // the mounted Rust control can continue to read its local value.
    assert_eq!(additional.get(), 11);
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    assert!(!additional.rebind_scope(Some(scope.clone())));
    assert!(additional.set(44));
    assert!(!backing.values.borrow().contains_key(&path));

    let fresh = Restorable::detached(id, 11);
    assert!(fresh.rebind_scope(Some(scope)));
    assert_eq!(fresh.get(), 11);
    assert_eq!(backing.values.borrow().get(&path), Some(&json!(11)));
}

#[test]
fn unmounting_a_claim_owner_deletes_only_its_own_saved_subtree() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let scope = root.child(key("child1"));
    let neighbor = root.child(key("child10"));
    scope.set_json(&key("foo"), json!(22));
    scope
        .child(key("nested"))
        .set_json(&key("value"), json!(12));
    neighbor.set_json(&key("foo"), json!(88));
    let namespaced = Restorable::from_scope(scope.clone(), key("foo"), 10);
    let painted = observing(namespaced.clone(), Rc::new(RefCell::new(Vec::new())));
    let lease = RefCell::new(None::<incular_runtime::ClaimedRestorationScope>);
    let child = Widget::from(UnmanagedRestorationScope::with_scope(
        scope.clone(),
        namespaced.bind_to_ambient_scope(painted),
    ))
    .observe_retained_mount({
        let handle = handle.clone();
        let scope = scope.clone();
        let namespaced = namespaced.clone();
        move |mounted| {
            if mounted {
                lease.replace(Some(handle.claim_scope(&scope).unwrap()));
            } else {
                namespaced.dispose().unwrap();
                assert_eq!(lease.borrow_mut().take().unwrap().dispose(), 2);
            }
        }
    });
    // Keep the descriptor alive after actual unmount. Drop of the
    // caller's Widget clone must not control persistence cleanup.
    let retained_descriptor = child.clone();
    let mut runtime =
        Runtime::new(UnmanagedRestorationScope::with_scope(root.clone(), child).into()).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(22., 22.));
    assert!(handle.claim_scope(&scope).is_err());
    let mounted = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            mounted,
            UnmanagedRestorationScope::with_scope(root, SizedBox::shrink()).into(),
        )
        .unwrap();
    runtime
        .run_frame(Constraints::loose(Size::new(100., 100.)))
        .unwrap();
    assert_eq!(scope.get_json(&key("foo")), None);
    assert_eq!(scope.child(key("nested")).get_json(&key("value")), None);
    assert_eq!(neighbor.get_json(&key("foo")), Some(json!(88)));
    assert!(namespaced.set(40));
    assert_eq!(scope.get_json(&key("foo")), None);
    drop(retained_descriptor);
    app.shutdown();
    let bytes = store.bytes().unwrap();
    let snapshot: Value = serde_json::from_slice(&bytes).unwrap();
    let state = snapshot["state"].as_object().unwrap();
    assert!(!state.keys().any(|path| path.contains("/child1/")));
    assert!(state.keys().any(|path| path.ends_with("/child10/foo")));
}

#[test]
fn application_restart_loads_the_edit_in_a_new_state_before_its_first_frame() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let scope = root.child(key("root-child")).child(key("widget"));
    let claim = handle.claim_scope(&scope).unwrap();
    let (mut runtime, old) = mount_counter(scope);
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert!(old.set(20));
    assert_eq!(run_frame(&mut runtime), Size::new(20., 20.));
    drop(runtime);
    drop(claim);
    app.shutdown();
    drop(app);

    let (_app, new_handle, root) = open_store(store.clone());
    let scope = root.child(key("root-child")).child(key("widget"));
    let _claim = new_handle.claim_scope(&scope).unwrap();
    let loaded = Restorable::from_scope(scope.clone(), key("foo"), 10);
    let child = observing(loaded.clone(), Rc::new(RefCell::new(Vec::new())));
    let mut restarted = Runtime::new(
        UnmanagedRestorationScope::with_scope(scope, loaded.bind_to_ambient_scope(child)).into(),
    )
    .unwrap();
    assert_eq!(run_frame(&mut restarted), Size::new(20., 20.));
    assert!(old.set(45));
    assert_eq!(loaded.get(), 20);
    assert_eq!(run_frame(&mut restarted), Size::new(20., 20.));
}

fn capture_checkpoint(
    app: &mut Application,
    handle: &RestorationHandle,
    store: &InMemoryRestorationStore,
) -> Vec<u8> {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    handle.flush();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.process_runtime_work();
        let diag = handle.diagnostics();
        assert_eq!(diag.last_save_error, None);
        if diag.persisted_generation == diag.dirty_generation {
            return store.bytes().unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "restoration checkpoint did not finish"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn restore_checkpoint(bytes: Vec<u8>) -> (Application, RestorationHandle, RestorationScope) {
    let store = Arc::new(InMemoryRestorationStore::new());
    store.set_bytes(Some(bytes));
    open_store(store)
}

fn mounted_output(runtime: &Runtime, name: &str) -> incular_widgets::internal::ElementId {
    runtime.tree().element_with_key(&Key::from(name)).unwrap()
}

#[test]
fn applying_a_saved_scope_while_running_updates_the_existing_mounted_control() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let scope = root.child(key("root-child")).child(key("widget"));
    let _claim = handle.claim_scope(&scope).unwrap();
    let property = Restorable::detached(key("foo"), 10);
    let child = property.bind_to_ambient_scope(observing(
        property.clone(),
        Rc::new(RefCell::new(Vec::new())),
    ));
    let scene = |scope| UnmanagedRestorationScope::with_scope(scope, child.clone()).into();
    let mut runtime = Runtime::new(scene(scope.clone())).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert!(property.set(20));
    assert_eq!(run_frame(&mut runtime), Size::new(20., 20.));
    let bytes = capture_checkpoint(&mut app, &handle, &store);
    assert!(property.set(30));
    assert_eq!(run_frame(&mut runtime), Size::new(30., 30.));
    let mounted = mounted_output(&runtime, "restored-output");

    let (_recovery, restored_handle, root) = restore_checkpoint(bytes);
    let restored = root.child(key("root-child")).child(key("widget"));
    let _claim = restored_handle.claim_scope(&restored).unwrap();
    let before = restored_handle.diagnostics().save_requests;
    assert!(property.rebind_scope(Some(restored.clone())));
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(restored.clone()))
        .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(20., 20.));
    assert_eq!(mounted_output(&runtime, "restored-output"), mounted);
    assert_eq!(restored_handle.diagnostics().save_requests, before);
    assert_eq!(scope.get_json(&key("foo")), Some(json!(30)));
    assert_eq!(restored.get_json(&key("foo")), Some(json!(20)));

    assert!(property.set(42));
    assert_eq!(run_frame(&mut runtime), Size::new(42., 42.));
    assert_eq!(scope.get_json(&key("foo")), Some(json!(30)));
    assert_eq!(restored.get_json(&key("foo")), Some(json!(42)));
}

#[test]
fn a_property_registered_after_first_build_joins_the_existing_states_checkpoint() {
    use incular_widgets::{Column, StateSetter, StatefulBuilder};

    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let scope = root.child(key("root-child")).child(key("widget"));
    let _claim = handle.claim_scope(&scope).unwrap();
    let main = Restorable::detached(key("foo"), 10);
    let additional = Restorable::detached(key("additional"), 11);
    let main_child =
        main.bind_to_ambient_scope(observing(main.clone(), Rc::new(RefCell::new(Vec::new()))));
    let extra_widget = additional.bind_to_ambient_scope(Builder::new({
        let additional = additional.clone();
        move |_| Widget::from(SizedBox::square(additional.get() as f32)).with_key("later-property")
    }));
    let extra = Rc::new(RefCell::new(None::<Widget>));
    let set = Rc::new(RefCell::new(None::<StateSetter>));
    let owner: Widget = StatefulBuilder::new({
        let extra = extra.clone();
        let set = set.clone();
        move |_, setter| {
            set.replace(Some(setter));
            Column::new(std::iter::once(main_child.clone()).chain(extra.borrow().clone())).into()
        }
    })
    .into();
    let scene = |scope| UnmanagedRestorationScope::with_scope(scope, owner.clone()).into();
    let mut runtime = Runtime::new(scene(scope.clone())).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    let mounted_main = mounted_output(&runtime, "restored-output");
    assert_eq!(scope.get_json(&key("additional")), None);
    assert!(set.borrow().as_ref().unwrap().set_state(|| {
        extra.replace(Some(extra_widget));
    }));
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    let mounted_extra = mounted_output(&runtime, "later-property");
    let extra_size = |runtime: &Runtime| {
        runtime
            .tree()
            .render_size(
                runtime
                    .tree()
                    .render_id(mounted_output(runtime, "later-property"))
                    .unwrap(),
            )
            .unwrap()
    };
    assert_eq!(extra_size(&runtime), Size::new(11., 11.));
    assert_eq!(scope.get_json(&key("additional")), Some(json!(11)));

    assert!(additional.set(33));
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(extra_size(&runtime), Size::new(33., 33.));
    let bytes = capture_checkpoint(&mut app, &handle, &store);
    assert!(additional.set(44));
    run_frame(&mut runtime);
    assert_eq!(extra_size(&runtime), Size::new(44., 44.));

    let (_restored, restored_handle, root) = restore_checkpoint(bytes);
    let restored = root.child(key("root-child")).child(key("widget"));
    let _claim = restored_handle.claim_scope(&restored).unwrap();
    let before = restored_handle.diagnostics().save_requests;
    assert!(main.rebind_scope(Some(restored.clone())));
    assert!(additional.rebind_scope(Some(restored.clone())));
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(restored.clone()))
        .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(mounted_output(&runtime, "restored-output"), mounted_main);
    assert_eq!(mounted_output(&runtime, "later-property"), mounted_extra);
    assert_eq!(extra_size(&runtime), Size::new(33., 33.));
    assert_eq!(restored.get_json(&key("additional")), Some(json!(33)));
    assert_eq!(restored_handle.diagnostics().save_requests, before);
}

fn verify_live_scope_toggle(physically_moves: bool) {
    use incular_config::EdgeInsets;
    use incular_widgets::{GlobalKey, Padding};

    let store = Arc::new(InMemoryRestorationStore::new());
    let (_app, handle, root) = open_store(store);
    let scope = root.child(key("child1"));
    scope.set_json(&key("foo"), json!(22));
    let property = Restorable::detached(key("foo"), 10);
    let child = property
        .bind_to_ambient_scope(observing(
            property.clone(),
            Rc::new(RefCell::new(Vec::new())),
        ))
        .with_key(GlobalKey::new());
    let scene = |value: Option<RestorationScope>| {
        let inner = if physically_moves && value.is_none() {
            child.clone()
        } else {
            UnmanagedRestorationScope::with_optional_scope(value, child.clone()).into()
        };
        Padding::new(EdgeInsets::ZERO, inner).into()
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(scope.get_json(&key("foo")), Some(json!(22)));
    let before = mounted_output(&runtime, "restored-output");

    let claim = handle.claim_scope(&scope).unwrap();
    assert!(property.rebind_live_scope(Some(scope.clone())));
    let retained_root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(retained_root, scene(Some(scope.clone())))
        .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(mounted_output(&runtime, "restored-output"), before);
    assert_eq!(scope.get_json(&key("foo")), Some(json!(10)));

    assert!(property.rebind_live_scope(None));
    assert_eq!(claim.dispose(), 1);
    runtime.schedule_update(retained_root, scene(None)).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    assert_eq!(mounted_output(&runtime, "restored-output"), before);
    assert_eq!(scope.get_json(&key("foo")), None);
    assert!(property.set(18));
    assert_eq!(run_frame(&mut runtime), Size::new(18., 18.));
    assert_eq!(scope.get_json(&key("foo")), None);
}

#[test]
fn enabling_then_disabling_an_id_preserves_the_live_value_without_restoring_the_stale_one() {
    verify_live_scope_toggle(false);
}

#[test]
fn moving_a_globally_keyed_property_beneath_a_scope_and_out_again_preserves_mounted_state() {
    verify_live_scope_toggle(true);
}

#[derive(Clone, Copy)]
enum Relocation {
    WidgetId,
    ManualId,
    Reparent,
}

fn verify_relocation(kind: Relocation) {
    use incular_config::EdgeInsets;
    use incular_runtime::RestorationRelocationError;
    use incular_widgets::{GlobalKey, Padding, Row, StateSetter, StatefulBuilder};

    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, handle, root) = open_store(store.clone());
    let reparent = matches!(kind, Relocation::Reparent);
    let fixed = root.child(key("fixed"));
    let (source, target) = match kind {
        Relocation::WidgetId => (root.child(key("child1")), root.child(key("something else"))),
        Relocation::ManualId => (root.child(key("child1")), root.child(key("newnewnew"))),
        Relocation::Reparent => (
            fixed.child(key("moving-child")),
            root.child(key("moving-child")),
        ),
    };
    let key_global = GlobalKey::new();
    let foo_key = key("foo");
    let value = key("value");
    source.set_json(&foo_key, json!(22));
    source.set_json(&value, json!(11));
    source.child(key("nested")).set_json(&value, json!(33));
    fixed.set_json(&key("local"), json!(70));
    let mut claim = handle.claim_scope(&source).unwrap();
    let property = Restorable::from_scope(source.clone(), foo_key.clone(), 10);
    let child = property
        .bind_to_ambient_scope(observing(
            property.clone(),
            Rc::new(RefCell::new(Vec::new())),
        ))
        .with_key(key_global);

    let scene = {
        let fixed = fixed.clone();
        let child = child.clone();
        move |scope: RestorationScope, moved| -> Widget {
            let scoped: Widget = UnmanagedRestorationScope::with_scope(scope, child.clone()).into();
            let empty = || -> Widget { SizedBox::shrink().into() };
            let body: Widget = if reparent {
                if moved {
                    Row::new([
                        UnmanagedRestorationScope::with_scope(fixed.clone(), empty()).into(),
                        scoped,
                    ])
                    .text_direction(incular_config::TextDirection::Ltr)
                    .into()
                } else {
                    Row::new([
                        UnmanagedRestorationScope::with_scope(fixed.clone(), scoped).into(),
                        empty(),
                    ])
                    .text_direction(incular_config::TextDirection::Ltr)
                    .into()
                }
            } else {
                scoped
            };
            Padding::new(EdgeInsets::ZERO, body).into()
        }
    };
    let manually_set = Rc::new(RefCell::new(source.clone()));
    let setter = Rc::new(RefCell::new(None::<StateSetter>));
    let widget = if matches!(kind, Relocation::ManualId) {
        StatefulBuilder::new({
            let scene = scene.clone();
            let manually_set = manually_set.clone();
            let setter = setter.clone();
            move |_, set| {
                setter.replace(Some(set));
                scene(manually_set.borrow().clone(), false)
            }
        })
        .into()
    } else {
        scene(source.clone(), false)
    };
    let mut runtime = Runtime::new(widget).unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(22., 22.));
    let before = mounted_output(&runtime, "restored-output");
    let before_owner = runtime.tree().element_with_key(&key_global.into()).unwrap();

    // The legacy API still refuses to move a live lease; the current
    // owner can use the atomic API and keeps that lease at the new address.
    assert_eq!(
        handle.relocate_scope(&source, &target),
        Err(RestorationRelocationError::ActiveScope)
    );
    let requests = handle.diagnostics().save_requests;
    assert_eq!(
        handle.relocate_claimed_scope(&mut claim, &source, &target),
        Ok(3)
    );
    assert!(property.follow_relocated_scope(target.clone()));
    if let Some(setter) = setter.borrow().clone() {
        assert!(setter.set_state(|| {
            manually_set.replace(target.clone());
        }));
    } else {
        runtime
            .schedule_update(runtime.tree().root().unwrap(), scene(target.clone(), true))
            .unwrap();
    }
    assert_eq!(run_frame(&mut runtime), Size::new(22., 22.));
    assert_eq!(mounted_output(&runtime, "restored-output"), before);
    assert_eq!(
        runtime.tree().element_with_key(&key_global.into()),
        Some(before_owner)
    );
    assert_eq!(handle.diagnostics().save_requests, requests + 1);
    assert!(handle.claim_scope(&target).is_err());
    assert!(handle.claim_scope(&source).is_ok());
    assert_eq!(source.get_json(&foo_key), None);
    assert_eq!(source.get_json(&value), None);
    assert_eq!(target.get_json(&foo_key), Some(json!(22)));
    assert_eq!(target.get_json(&value), Some(json!(11)));
    assert_eq!(
        target.child(key("nested")).get_json(&value),
        Some(json!(33))
    );
    assert_eq!(fixed.get_json(&key("local")), Some(json!(70)));

    assert!(property.set(23));
    assert_eq!(run_frame(&mut runtime), Size::new(23., 23.));
    assert_eq!(source.get_json(&foo_key), None);
    assert_eq!(target.get_json(&foo_key), Some(json!(23)));
    let checkpoint = capture_checkpoint(&mut app, &handle, &store);
    let bytes: Value = serde_json::from_slice(&checkpoint).unwrap();
    let old_prefix = source
        .path()
        .iter()
        .map(RestorationKey::as_str)
        .collect::<Vec<_>>()
        .join("/")
        + "/";
    assert!(
        !bytes["state"]
            .as_object()
            .unwrap()
            .keys()
            .any(|path| path.starts_with(&old_prefix))
    );
    drop(claim);
    assert!(handle.claim_scope(&target).is_ok());
}

#[test]
fn changing_the_mounted_widgets_id_moves_its_existing_claim_and_data() {
    verify_relocation(Relocation::WidgetId);
}

#[test]
fn an_explicit_id_update_relocates_the_same_mounted_owner() {
    verify_relocation(Relocation::ManualId);
}

#[test]
fn relocating_and_reparenting_a_keyed_owner_moves_its_subtree_without_restoring() {
    verify_relocation(Relocation::Reparent);
}

#[test]
fn a_claimed_relocation_rejects_the_wrong_owner_and_live_descendants_atomically() {
    use incular_runtime::RestorationRelocationError as Error;

    let store = Arc::new(InMemoryRestorationStore::new());
    let (_app, handle, root) = open_store(store);
    let old = root.child(key("old"));
    let other = root.child(key("other"));
    let new = root.child(key("new"));
    old.set_json(&key("count"), json!(8));
    let mut other_claim = handle.claim_scope(&other).unwrap();
    assert_eq!(
        handle.relocate_claimed_scope(&mut other_claim, &old, &new),
        Err(Error::NotSourceOwner)
    );
    let mut claim = handle.claim_scope(&old).unwrap();
    let child = old.child(key("live"));
    let child_claim = handle.claim_scope(&child).unwrap();
    let before = handle.diagnostics().save_requests;
    assert_eq!(
        handle.relocate_claimed_scope(&mut claim, &old, &new),
        Err(Error::ActiveScope)
    );
    assert_eq!(old.get_json(&key("count")), Some(json!(8)));
    assert_eq!(new.get_json(&key("count")), None);
    assert_eq!(handle.diagnostics().save_requests, before);
    drop(child_claim);
    assert_eq!(handle.relocate_claimed_scope(&mut claim, &old, &new), Ok(1));
    assert_eq!(
        handle.relocate_claimed_scope(&mut claim, &old, &new),
        Err(Error::NotSourceOwner)
    );
    assert_eq!(new.get_json(&key("count")), Some(json!(8)));
}

#[test]
fn a_mounted_state_cannot_register_the_same_property_twice_under_any_id() {
    use incular_runtime::{RestorationPropertyRegistry, RestorationRegistrationError as Error};

    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let registry = RestorationPropertyRegistry::new(scope.clone());
    let property = Restorable::detached(key("additional"), 11);
    let mut runtime = Runtime::new(observing(
        property.clone(),
        Rc::new(RefCell::new(Vec::new())),
    ))
    .unwrap();
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    let retained = mounted_output(&runtime, "restored-output");
    assert_eq!(registry.register(&property, key("additional"), 11), Ok(()));
    let clone = property.clone();
    assert!(clone.set(33));
    assert_eq!(run_frame(&mut runtime), Size::new(33., 33.));
    backing.calls.borrow_mut().clear();

    assert_eq!(
        registry.register(&clone, key("additional"), 44),
        Err(Error::PropertyAlreadyRegistered)
    );
    assert_eq!(
        registry.register(&clone, key("other"), 44),
        Err(Error::PropertyAlreadyRegistered)
    );
    assert!(backing.calls.borrow().is_empty());
    assert_eq!(scope.get_json(&key("other")), None);
    assert_eq!(scope.get_json(&key("additional")), Some(json!(33)));
    assert_eq!(run_frame(&mut runtime), Size::new(33., 33.));
    assert_eq!(mounted_output(&runtime, "restored-output"), retained);

    property.remove();
    assert_eq!(scope.get_json(&key("additional")), None);
    assert_eq!(clone.get(), 33); // The unregistered Rust value remains local.
    assert_eq!(registry.register(&property, key("additional"), 11), Ok(()));
    assert_eq!(run_frame(&mut runtime), Size::new(11., 11.));
    assert_eq!(mounted_output(&runtime, "restored-output"), retained);
    assert_eq!(scope.get_json(&key("additional")), Some(json!(11)));
}

#[test]
fn a_second_property_cannot_take_a_live_id_or_change_its_value() {
    use incular_runtime::{RestorationPropertyRegistry, RestorationRegistrationError as Error};

    let backing = Rc::new(Bucket::default());
    let scope = RestorationScope::root(backing.clone()).child(key("widget"));
    let registry = RestorationPropertyRegistry::new(scope.clone());
    let primary = Restorable::detached(key("foo"), 10);
    let additional = Restorable::detached(key("foo"), 22_u32);
    let mut runtime = Runtime::new(observing(
        primary.clone(),
        Rc::new(RefCell::new(Vec::new())),
    ))
    .unwrap();
    assert_eq!(registry.register(&primary, key("foo"), 10), Ok(()));
    assert_eq!(run_frame(&mut runtime), Size::new(10., 10.));
    let retained = mounted_output(&runtime, "restored-output");
    backing.calls.borrow_mut().clear();

    assert_eq!(
        registry.register(&additional, key("foo"), 22),
        Err(Error::IdAlreadyRegistered(key("foo")))
    );
    assert!(backing.calls.borrow().is_empty());
    assert_eq!(additional.get(), 22);
    assert_eq!(scope.get_json(&key("foo")), Some(json!(10)));
    assert_eq!(mounted_output(&runtime, "restored-output"), retained);

    primary.dispose().unwrap();
    assert_eq!(
        registry.register(&primary, key("foo"), 10),
        Err(Error::Disposed)
    );
    assert_eq!(registry.register(&additional, key("foo"), 22), Ok(()));
    assert_eq!(
        additional.get(),
        10,
        "disposal preserved the persisted value"
    );
    assert!(primary.set(40));
    assert_eq!(scope.get_json(&key("foo")), Some(json!(10)));
    drop(registry);
    assert!(additional.set(55));
    assert_eq!(scope.get_json(&key("foo")), Some(json!(10)));
}
