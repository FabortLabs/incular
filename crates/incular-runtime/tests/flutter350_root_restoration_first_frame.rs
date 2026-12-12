//! Pending embedded restoration roots participate in native frame delivery.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_accessibility::MobileAccessibilityProjection;
use incular_config::Constraints;
use incular_core::{
    RestorationBackend, RestorationKey, RestorationScope, Size, ValueNotifier, time::Instant,
};
use incular_runtime::Application;
use incular_widgets::{
    Builder, RootRestorationScope, RootRestorationState, Semantics, SizedBox, Stack, Widget,
    current_restoration_scope,
};
use serde_json::{Value, json};

struct ReadOnlyStore;

impl RestorationBackend for ReadOnlyStore {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        (path
            .iter()
            .map(RestorationKey::as_str)
            .eq(["screen", "foo"]))
        .then(|| json!(42))
    }
    fn write_value(&self, _: &[RestorationKey], _: Value) {}
    fn remove_value(&self, _: &[RestorationKey]) {}
}

fn bounds() -> Constraints {
    Constraints::tight(Size::new(300., 200.))
}

fn child(label: &'static str) -> Widget {
    Semantics::new(SizedBox::new().width(40.).height(20.))
        .container(true)
        .label(label)
        .into()
}

#[test]
fn waits_for_both_pending_roots_and_submits_restored_semantics_in_the_first_frame() {
    let first = ValueNotifier::new(RootRestorationState::Pending);
    let second = ValueNotifier::new(RootRestorationState::Pending);
    let used = Rc::new(RefCell::new(Vec::new()));
    let gate = Rc::new(RefCell::new(None));
    let mut app = Application::new({
        let first = first.clone();
        let second = second.clone();
        let used = used.clone();
        let gate = gate.clone();
        move |context| {
            gate.replace(Some(context.first_frame_controller()));
            let stateful_child = Builder::new({
                let used = used.clone();
                move |context| {
                    let key = RestorationKey::new("foo").unwrap();
                    let value = current_restoration_scope(context).and_then(|s| s.get_json(&key));
                    used.borrow_mut().push(value.clone());
                    child(if value == Some(json!(42)) {
                        "Restored"
                    } else {
                        "Empty"
                    })
                }
            });
            Stack::new([
                RootRestorationScope::new("screen", stateful_child).root_state(first.clone()),
                RootRestorationScope::new("secondary", child("No saved data"))
                    .root_state(second.clone()),
            ])
            .into()
        }
    })
    .unwrap();

    let gate = gate.borrow().clone().unwrap();
    let now = Instant::now();
    let window = app.primary_window();
    let mut projection = MobileAccessibilityProjection::new();
    assert!(
        app.run_window_frame_at(window, bounds(), now)
            .unwrap()
            .is_none()
    );
    assert!(!gate.send_frames_to_engine());
    assert!(used.borrow().is_empty());
    assert!(
        app.sync_semantics_projection(window, &mut projection)
            .is_none()
    );

    assert!(
        first.set_value(RootRestorationState::Ready(Some(RestorationScope::root(
            Rc::new(ReadOnlyStore)
        ))))
    );
    assert!(
        app.run_window_frame_at(window, bounds(), now + Duration::from_millis(16))
            .unwrap()
            .is_none()
    );
    assert!(!gate.send_frames_to_engine());
    assert_eq!(*used.borrow(), [Some(json!(42))]);
    assert!(
        app.sync_semantics_projection(window, &mut projection)
            .is_none()
    );

    assert!(second.set_value(RootRestorationState::Ready(None)));
    assert!(
        app.run_window_frame_at(window, bounds(), now + Duration::from_millis(32))
            .unwrap()
            .is_some()
    );
    assert!(gate.send_frames_to_engine());
    let contents = app.debug_dump_semantics();
    assert!(contents.contains("Restored"), "{contents}");
    assert!(contents.contains("No saved data"), "{contents}");
    assert!(!contents.contains("Empty"), "{contents}");
    assert!(
        app.sync_semantics_projection(window, &mut projection)
            .is_some()
    );
}

#[test]
fn removing_a_pending_widget_releases_only_its_startup_hold() {
    use incular_runtime::Signal;

    let pending = ValueNotifier::new(RootRestorationState::Pending);
    let show = Signal::new(true);
    let mut app = Application::new({
        let pending = pending.clone();
        let show = show.clone();
        move |_| {
            let body: Widget = if show.get() {
                RootRestorationScope::new("screen", child("Pending"))
                    .root_state(pending.clone())
                    .into()
            } else {
                child("Replacement")
            };
            Stack::new([body]).into()
        }
    })
    .unwrap();
    let now = Instant::now();
    let window = app.primary_window();
    assert!(
        app.run_window_frame_at(window, bounds(), now)
            .unwrap()
            .is_none()
    );
    assert!(pending.has_listeners());

    show.set(false);
    assert!(
        app.run_window_frame_at(window, bounds(), now + Duration::from_millis(16))
            .unwrap()
            .is_some()
    );
    assert!(!pending.has_listeners());
    assert!(app.debug_dump_semantics().contains("Replacement"));
}
