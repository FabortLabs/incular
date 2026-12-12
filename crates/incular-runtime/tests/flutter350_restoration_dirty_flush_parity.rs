//! Headless restoration data and dirty scheduling comparisons against pinned
//! Flutter 3.50.0. Incular's application store is not Flutter's engine wire.

use std::{cell::RefCell, rc::Rc, sync::Arc, thread, time::Duration};

use incular_animation::{add_post_frame_callback, schedule_frame};
use incular_config::Constraints;
use incular_core::{Color, RestorationKey, RestorationScope, Size, time::Instant};
use incular_platform::{PhysicalSize, PlatformEvent, WindowEvent, WindowMetrics, WindowOptions};
use incular_runtime::{
    Application, FRAMEWORK_RESTORATION_FORMAT_VERSION, InMemoryRestorationStore, RestorationConfig,
    RestorationHandle,
};
use incular_widgets::{LayoutBuilder, Widget};
use serde_json::{Value, json};

const APP_ID: &str = "org.incular.flutter350.restoration-dirty-flush";

fn key(id: &str) -> RestorationKey {
    RestorationKey::new(id).unwrap()
}

struct Fixture {
    app: Application,
    root: RestorationScope,
    handle: RestorationHandle,
    store: Arc<InMemoryRestorationStore>,
}

impl Fixture {
    fn new() -> Self {
        let store = Arc::new(InMemoryRestorationStore::new());
        store.set_bytes(Some(
            serde_json::to_vec(&json!({
                "framework_format_version": FRAMEWORK_RESTORATION_FORMAT_VERSION,
                "application_schema_version": 1,
                "snapshot_generation": 0,
                "application_id": APP_ID,
                "state": {"application/child1/foo": 22},
                "windows": [],
            }))
            .unwrap(),
        ));
        Self::open(store)
    }

    fn open(store: Arc<InMemoryRestorationStore>) -> Self {
        let captured = Rc::new(RefCell::new(None));
        let slot = captured.clone();
        let app = Application::new_with_restoration(
            WindowOptions::default(),
            RestorationConfig::new(APP_ID, 1, store.clone()).with_debounce(Duration::from_secs(60)),
            move |ctx| {
                *slot.borrow_mut() =
                    Some((ctx.restoration_scope().unwrap(), ctx.restoration().unwrap()));
                Widget::box_(Size::new(1., 1.), Color::WHITE)
            },
        )
        .unwrap();
        let (root, handle) = captured.borrow_mut().take().unwrap();
        Self {
            app,
            root,
            handle,
            store,
        }
    }

    fn frame(&mut self) {
        let id = self.app.primary_window();
        self.app
            .run_window_frame_at(
                id,
                Constraints::tight(Size::new(100., 100.)),
                Instant::now(),
            )
            .unwrap()
            .expect("headless frame");
    }

    fn drain_save(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.app.process_runtime_work();
            let diagnostics = self.handle.diagnostics();
            assert_eq!(diagnostics.last_save_error, None);
            if diagnostics.dirty_generation == diagnostics.persisted_generation {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "explicit store save did not finish"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn saved_state(&self, path: &str) -> Option<Value> {
        self.document()["state"].get(path).cloned()
    }

    fn document(&self) -> Value {
        serde_json::from_slice(&self.store.bytes().unwrap()).unwrap()
    }

    fn saved_scope(&self, path: &str) -> bool {
        self.document()["claimed_scopes"]
            .as_array()
            .is_some_and(|scopes| scopes.iter().any(|scope| scope.as_str() == Some(path)))
    }
}

// services/restoration_bucket_test.dart:147 state and dirty subset.
#[test]
fn claiming_an_existing_child_loads_values_without_requesting_a_save() {
    let mut fixture = Fixture::new();
    let requests = fixture.handle.diagnostics().save_requests;
    let child = fixture.root.child_unchecked(key("child1"));
    let _lease = fixture.handle.claim_scope(&child).unwrap();
    assert_eq!(fixture.handle.diagnostics().save_requests, requests);
    assert_eq!(child.get_json(&key("foo")), Some(json!(22)));

    child.set_json(&key("bar"), json!(44));
    assert_eq!(fixture.handle.diagnostics().save_requests, requests + 1);
    fixture.handle.flush();
    fixture.drain_save();
    assert_eq!(
        fixture.saved_state("application/child1/bar"),
        Some(json!(44))
    );
}

// services/restoration_bucket_test.dart:172. The local snapshot persists
// the shape of an empty bucket without inventing an application value.
#[test]
fn claiming_a_new_child_requests_a_save_before_its_first_value_write() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.saved_state("application/child2/foo"), None);
    let requests = fixture.handle.diagnostics().save_requests;
    let child = fixture.root.child_unchecked(key("child2"));
    let lease = fixture.handle.claim_scope(&child).unwrap();
    assert_eq!(fixture.handle.diagnostics().save_requests, requests + 1);
    fixture.handle.flush();
    fixture.drain_save();
    assert!(fixture.saved_scope("application/child2"));
    assert_eq!(fixture.saved_state("application/child2/foo"), None);

    let store = fixture.store.clone();
    drop(lease);
    fixture.app.shutdown();
    drop(fixture);

    let mut fixture = Fixture::open(store);
    let child = fixture.root.child_unchecked(key("child2"));
    let requests = fixture.handle.diagnostics().save_requests;
    let _lease = fixture.handle.claim_scope(&child).unwrap();
    assert_eq!(fixture.handle.diagnostics().save_requests, requests);
    child.set_json(&key("foo"), json!(55));
    assert_eq!(child.get_json(&key("foo")), Some(json!(55)));
    fixture.handle.flush();
    fixture.drain_save();
    assert_eq!(
        fixture.saved_state("application/child2/foo"),
        Some(json!(55))
    );
}

#[test]
fn removing_empty_bucket_metadata_keeps_neighboring_scope_paths() {
    let mut fixture = Fixture::new();
    let parent = fixture.root.child_unchecked(key("new"));
    let nested = parent.child_unchecked(key("empty"));
    let sibling = fixture.root.child_unchecked(key("new-sibling"));
    let _nested = fixture.handle.claim_scope(&nested).unwrap();
    let _sibling = fixture.handle.claim_scope(&sibling).unwrap();
    let requests = fixture.handle.diagnostics().save_requests;
    let _parent = fixture.handle.claim_scope(&parent).unwrap();
    assert_eq!(fixture.handle.diagnostics().save_requests, requests);
    fixture.handle.flush();
    fixture.drain_save();
    assert!(fixture.saved_scope("application/new/empty"));
    assert!(fixture.saved_scope("application/new-sibling"));
    assert_eq!(fixture.handle.remove_scope(&parent), 0);
    assert_eq!(fixture.handle.diagnostics().save_requests, requests + 1);
    fixture.handle.flush();
    fixture.drain_save();
    assert!(!fixture.saved_scope("application/new"));
    assert!(!fixture.saved_scope("application/new/empty"));
    assert!(fixture.saved_scope("application/new-sibling"));
}

// services/restoration_test.dart:238. Timing comparison uses save starts
// rather than completed writes, because the Incular store is asynchronous.
#[test]
fn explicit_flush_defers_until_scheduled_frame_but_starts_immediately_when_idle() {
    let mut fixture = Fixture::new();
    fixture.frame();
    let id = fixture.app.primary_window();
    let starts = fixture.handle.diagnostics().saves_started;

    schedule_frame();
    assert!(fixture.app.frame_requested(id));
    fixture.root.set_json(&key("foo"), json!(1));
    assert!(fixture.app.flush_restoration());
    let starts_before_frame = fixture.handle.diagnostics().saves_started;
    fixture.frame();
    fixture.drain_save();
    assert_eq!(fixture.handle.diagnostics().saves_started, starts + 1);
    assert_eq!(fixture.saved_state("application/foo"), Some(json!(1)));

    assert!(!fixture.app.frame_requested(id));
    fixture.root.set_json(&key("foo"), json!(2));
    assert!(fixture.app.flush_restoration());
    assert_eq!(fixture.handle.diagnostics().saves_started, starts + 2);
    fixture.drain_save();
    assert_eq!(fixture.saved_state("application/foo"), Some(json!(2)));
    assert_eq!(
        starts_before_frame, starts,
        "flush started before the frame"
    );
}

#[test]
fn pending_flush_captures_restoration_changes_made_by_the_frame() {
    let mut fixture = Fixture::new();
    fixture.frame();
    let starts = fixture.handle.diagnostics().saves_started;
    fixture.root.set_json(&key("foo"), json!(1));
    let scope = fixture.root.clone();
    let handle = fixture.handle.clone();
    add_post_frame_callback(move |_| {
        assert_eq!(handle.diagnostics().saves_started, starts);
        scope.set_json(&key("foo"), json!(11));
    });
    // A desktop/mobile host may already have requested a redraw without
    // an explicit scheduler callback asking for a frame.
    fixture
        .app
        .note_frame_requested(fixture.app.primary_window());
    assert!(fixture.app.flush_restoration());
    fixture.app.process_runtime_work();
    assert_eq!(fixture.handle.diagnostics().saves_started, starts);
    assert_eq!(fixture.saved_state("application/foo"), None);
    fixture.frame();
    fixture.drain_save();
    assert_eq!(fixture.handle.diagnostics().saves_started, starts + 1);
    assert_eq!(fixture.saved_state("application/foo"), Some(json!(11)));
}

#[test]
fn unrelated_redraw_cannot_flush_a_pending_secondary_window() {
    let mut fixture = Fixture::new();
    fixture.frame();
    let scope = fixture.root.clone();
    let secondary = fixture
        .app
        .open_window(
            WindowOptions::default(),
            LayoutBuilder::new(move |_, _| {
                scope.set_json(&key("foo"), json!(11));
                Widget::box_(Size::new(1., 1.), Color::WHITE)
            })
            .into(),
        )
        .unwrap()
        .id();
    let starts = fixture.handle.diagnostics().saves_started;
    fixture.root.set_json(&key("foo"), json!(1));
    fixture.app.note_frame_requested(secondary);
    assert!(fixture.app.flush_restoration());

    fixture
        .app
        .note_frame_requested(fixture.app.primary_window());
    fixture.frame();
    assert_eq!(fixture.root.get_json(&key("foo")), Some(json!(1)));
    assert_eq!(fixture.handle.diagnostics().saves_started, starts);

    fixture
        .app
        .note_frame_requested(fixture.app.primary_window());
    fixture
        .app
        .run_window_frame_at(
            secondary,
            Constraints::tight(Size::new(100., 100.)),
            Instant::now(),
        )
        .unwrap()
        .expect("secondary frame");
    fixture.drain_save();
    assert_eq!(fixture.handle.diagnostics().saves_started, starts + 1);
    assert_eq!(fixture.saved_state("application/foo"), Some(json!(11)));
}

#[test]
fn cancelling_the_awaited_redraw_releases_the_deferred_save() {
    for reason in ["closed", "hidden", "zero-size"] {
        let mut fixture = Fixture::new();
        fixture.frame();
        let secondary = fixture
            .app
            .open_window(
                WindowOptions::default(),
                Widget::box_(Size::new(1., 1.), Color::WHITE),
            )
            .unwrap();
        let starts = fixture.handle.diagnostics().saves_started;
        fixture.root.set_json(&key("foo"), json!(3));
        fixture.app.note_frame_requested(secondary.id());
        assert!(fixture.app.flush_restoration());
        assert_eq!(fixture.handle.diagnostics().saves_started, starts);

        match reason {
            "closed" => assert!(fixture.app.close_window(secondary.id())),
            "hidden" => secondary.set_visible(false).unwrap(),
            "zero-size" => fixture.app.handle_window_event(WindowEvent::platform(
                secondary.id(),
                PlatformEvent::Metrics(WindowMetrics::new(PhysicalSize::new(0, 0), 1.)),
            )),
            _ => unreachable!(),
        }
        fixture.drain_save();
        assert_eq!(
            fixture.handle.diagnostics().saves_started,
            starts + 1,
            "{reason}"
        );
        assert_eq!(
            fixture.saved_state("application/foo"),
            Some(json!(3)),
            "{reason}"
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn the_shared_restoration_manager_reports_one_owned_lifetime() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let events = Rc::new(RefCell::new(Vec::new()));
    let trace = events.clone();
    let _observer = MemoryAllocations::current().add_listener(move |event| {
        if event.class_name == "RestorationManager" {
            trace.borrow_mut().push(event);
        }
    });
    let fixture = Fixture::new();
    assert_eq!(events.borrow().len(), 1);
    let retained = fixture.handle.clone();
    drop(fixture);
    assert_eq!(
        events.borrow().len(),
        1,
        "a cloned handle holds the same manager"
    );
    drop(retained);

    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[0].id, events[1].id);
    assert!(events.iter().all(|event| event.library == "services"));
}

// services/restoration_bucket_test.dart:65.
#[test]
fn child_values_return_removed_data_and_serialize_null_without_affecting_the_root() {
    let mut fixture = Fixture::new();
    fixture.frame();
    let child = fixture.root.child(key("child1"));
    let foo = key("foo");
    let value3 = key("value3");
    let value4 = key("value4");
    let serialize = |fixture: &mut Fixture| {
        assert!(fixture.app.flush_restoration());
        fixture.frame();
        fixture.drain_save();
        let settled = fixture.handle.diagnostics();
        assert_eq!(settled.dirty_generation, settled.persisted_generation);
    };

    let before_claim = fixture.handle.diagnostics();
    let lease = fixture.handle.claim_scope(&child).unwrap();
    assert_eq!(lease.debug_owner(), None);
    let lease = lease.with_debug_owner("child-values-owner");
    assert_eq!(lease.debug_owner().as_deref(), Some("child-values-owner"));
    assert_eq!(
        fixture.handle.diagnostics().save_requests,
        before_claim.save_requests
    );
    assert_eq!(child.path().last(), Some(&key("child1")));
    assert_eq!(child.get_json(&foo), Some(json!(22)));
    assert_eq!(child.get_json(&key("bar")), None);
    assert_eq!(fixture.root.get_json(&foo), None);
    let baseline = fixture.handle.diagnostics();
    assert_eq!(baseline.dirty_generation, baseline.persisted_generation);

    child.set_json(&foo, json!(44));
    assert_eq!(child.get_json(&foo), Some(json!(44)));
    assert!(fixture.handle.diagnostics().dirty_generation > baseline.dirty_generation);
    serialize(&mut fixture);
    assert_eq!(
        fixture.saved_state("application/child1/foo"),
        Some(json!(44))
    );

    child.set_json(&value3, json!(true));
    assert_eq!(child.get_json(&value3), Some(json!(true)));
    serialize(&mut fixture);
    assert_eq!(
        fixture.saved_state("application/child1/value3"),
        Some(json!(true))
    );

    assert_eq!(child.take_json(&foo), Some(json!(44)));
    assert_eq!(child.get_json(&foo), None);
    serialize(&mut fixture);
    assert_eq!(fixture.saved_state("application/child1/foo"), None);
    let before_missing = fixture.handle.diagnostics().save_requests;
    assert_eq!(child.take_json(&value4), None);
    assert_eq!(fixture.handle.diagnostics().save_requests, before_missing);

    child.set_json(&value4, Value::Null);
    assert_eq!(child.get_json(&value4), Some(Value::Null));
    serialize(&mut fixture);
    assert_eq!(
        fixture.saved_state("application/child1/value4"),
        Some(Value::Null)
    );
    assert_eq!(fixture.saved_state("application/value4"), None);
    assert_eq!(lease.debug_owner().as_deref(), Some("child-values-owner"));
    assert!(
        !fixture
            .document()
            .to_string()
            .contains("child-values-owner")
    );

    let mut reopened = Fixture::open(fixture.store.clone());
    let restored = reopened.root.child(key("child1"));
    let reopened_lease = reopened.handle.claim_scope(&restored).unwrap();
    assert_eq!(reopened_lease.debug_owner(), None);
    assert_eq!(restored.take_json(&value4), Some(Value::Null));
    assert_eq!(restored.take_json(&value4), None);
    serialize(&mut reopened);
    assert_eq!(reopened.saved_state("application/child1/value4"), None);
    assert_eq!(
        reopened.saved_state("application/child1/value3"),
        Some(json!(true))
    );
}

#[test]
fn a_mounted_root_persists_its_empty_scope_only_after_choosing_a_backend() {
    use incular_core::ValueNotifier;
    use incular_widgets::{
        Builder, Directionality, RootRestorationScope, RootRestorationState, Text, TextDirection,
        UnmanagedRestorationScope, current_restoration_scope,
    };

    for (inside_parent, pending) in [(true, false), (false, false), (false, true)] {
        let mut parent = Fixture::new();
        let mut fallback = Fixture::new();
        let source = ValueNotifier::new(if pending {
            RootRestorationState::Pending
        } else {
            RootRestorationState::Ready(Some(fallback.root.clone()))
        });
        let locations = Rc::new(RefCell::new(Vec::new()));
        let mut view = Application::new({
            let ambient = parent.root.child(key("enclosing"));
            let source = source.clone();
            let locations = locations.clone();
            move |_| {
                let observed = locations.clone();
                let child = Builder::new(move |context| {
                    observed.borrow_mut().push(
                        current_restoration_scope(context)
                            .unwrap()
                            .path()
                            .iter()
                            .map(|key| key.as_str().to_owned())
                            .collect::<Vec<_>>(),
                    );
                    Text::new("Hello").into()
                });
                let root =
                    RootRestorationScope::new("root-child", child).root_state(source.clone());
                let root: Widget = if inside_parent {
                    UnmanagedRestorationScope::with_scope(ambient.clone(), root).into()
                } else {
                    root.into()
                };
                Directionality::new(TextDirection::Ltr, root).into()
            }
        })
        .unwrap();
        let constraints = Constraints::tight(Size::new(100., 100.));
        let window = view.primary_window();
        let initial = view
            .run_window_frame_at(window, constraints, Instant::now())
            .unwrap();
        assert_eq!(initial.is_none(), pending);
        assert_eq!(source.has_listeners(), !inside_parent);
        if pending {
            assert!(locations.borrow().is_empty());
            assert!(!fallback.saved_scope("application/root-child"));
            assert!(source.set_value(RootRestorationState::Ready(Some(fallback.root.clone()))));
            assert!(
                view.run_window_frame_at(window, constraints, Instant::now())
                    .unwrap()
                    .is_some()
            );
        }
        assert_eq!(
            locations
                .borrow()
                .first()
                .map(|path| path.join("/"))
                .as_deref(),
            Some(if inside_parent {
                "application/enclosing/root-child"
            } else {
                "application/root-child"
            })
        );

        for fixture in [&mut parent, &mut fallback] {
            fixture.handle.flush();
            fixture.drain_save();
        }
        assert_eq!(
            parent.saved_scope("application/enclosing/root-child"),
            inside_parent
        );
        assert_eq!(
            fallback.saved_scope("application/root-child"),
            !inside_parent
        );
        let store = if inside_parent { &parent } else { &fallback };
        assert_eq!(
            store.document()["state"],
            json!({"application/child1/foo": 22})
        );
        let saves = store.handle.diagnostics().save_requests;
        assert!(
            view.run_window_frame_at(window, constraints, Instant::now())
                .unwrap()
                .is_some()
        );
        assert_eq!(store.handle.diagnostics().save_requests, saves);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OldNamespace {
    Empty,
    NestedValue,
    ExplicitClaim,
    OtherMount,
}

#[test]
fn moving_a_live_root_retires_its_old_bucket_after_the_fallback_is_ready() {
    move_live_root(OldNamespace::Empty);
}

#[test]
fn moving_a_root_keeps_persisted_values_and_other_live_owners() {
    for protection in [
        OldNamespace::NestedValue,
        OldNamespace::ExplicitClaim,
        OldNamespace::OtherMount,
    ] {
        move_live_root(protection);
    }
}

fn move_live_root(protection: OldNamespace) {
    use incular_core::ValueNotifier;
    use incular_runtime::Runtime;
    use incular_widgets::{
        Directionality, GlobalKey, RootRestorationScope, RootRestorationState, SizedBox, Stack,
        Text, TextDirection, UnmanagedRestorationScope,
    };

    let mut ambient = Fixture::new();
    let mut fallback = Fixture::new();
    let ambient_parent = ambient.root.child(key("enclosing"));
    let old = ambient_parent.child(key("root-child"));
    if protection == OldNamespace::NestedValue {
        old.child(key("nested")).set_json(&key("value"), json!(27));
    }
    let _explicit = (protection == OldNamespace::ExplicitClaim)
        .then(|| ambient.handle.claim_scope(&old).unwrap());
    let _other_mount = (protection == OldNamespace::OtherMount).then(|| {
        let mut runtime = Runtime::new(
            RootRestorationScope::with_scope(
                ambient_parent.clone(),
                "root-child",
                SizedBox::shrink(),
            )
            .into(),
        )
        .unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
        runtime
    });
    let source = ValueNotifier::new(RootRestorationState::Pending);
    let root_key = GlobalKey::new();
    let child_key = GlobalKey::new();
    let build = |inside_scope| {
        let child = Widget::from(Text::new("Hello")).with_key(child_key);
        let root =
            Widget::from(RootRestorationScope::new("root-child", child).root_state(source.clone()))
                .with_key(root_key);
        let (enclosed, outside): (Widget, Widget) = if inside_scope {
            (root, SizedBox::shrink().into())
        } else {
            (SizedBox::shrink().into(), root)
        };
        Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                UnmanagedRestorationScope::with_scope(ambient_parent.clone(), enclosed).into(),
                outside,
            ]),
        )
        .into()
    };
    let bounds = Constraints::tight(Size::new(100., 100.));
    let mut runtime = Runtime::new(build(true)).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(!source.has_listeners());
    let original = runtime.tree().element_with_key(&child_key.into()).unwrap();
    ambient.handle.flush();
    ambient.drain_save();
    assert!(ambient.saved_scope("application/enclosing/root-child"));

    runtime.schedule_update(root, build(false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(source.has_listeners());
    assert_eq!(
        runtime.tree().element_with_key(&child_key.into()),
        Some(original)
    );
    assert!(!fallback.saved_scope("application/root-child"));

    source.set_value(RootRestorationState::Ready(Some(fallback.root.clone())));
    runtime.run_frame(bounds).unwrap();
    for fixture in [&mut ambient, &mut fallback] {
        fixture.handle.flush();
        fixture.drain_save();
    }
    assert!(fallback.saved_scope("application/root-child"));
    assert_eq!(
        runtime.tree().element_with_key(&child_key.into()),
        Some(original)
    );
    assert_eq!(
        ambient.saved_scope("application/enclosing/root-child"),
        protection != OldNamespace::Empty
    );
    if protection == OldNamespace::NestedValue {
        assert_eq!(
            ambient.saved_state("application/enclosing/root-child/nested/value"),
            Some(json!(27))
        );
    }

    runtime.schedule_update(root, build(true)).unwrap();
    runtime.run_frame(bounds).unwrap();
    for fixture in [&mut ambient, &mut fallback] {
        fixture.handle.flush();
        fixture.drain_save();
    }
    assert!(ambient.saved_scope("application/enclosing/root-child"));
    assert!(!fallback.saved_scope("application/root-child"));
    assert_eq!(
        runtime.tree().element_with_key(&child_key.into()),
        Some(original)
    );
}
