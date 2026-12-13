//! Flutter's editor property checkpoints text without saving transient ranges.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{RestorationKey, RestorationScope, Size, time::Instant};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, RestorablePropertyDisposed,
    RestorableTextEditingController, RestorationConfig, RestorationHandle, Runtime,
};
use incular_text::{ComposingRange, TextEditingValue, TextSelection};
use incular_widgets::{Builder, EditableText, SizedBox, Widget, internal::Key};
use serde_json::json;

const FIELD: Key = Key::Value(350_991);
const VIEW: Size = Size {
    width: 240.,
    height: 40.,
};

fn key(id: &str) -> RestorationKey {
    RestorationKey::new(id).unwrap()
}

fn config(
    store: Arc<InMemoryRestorationStore>,
) -> (Application, RestorationScope, RestorationHandle) {
    let services = Rc::new(RefCell::new(None));
    let app = Application::new_with_restoration(
        WindowOptions::default(),
        RestorationConfig::new("org.incular.flutter350.restorable-text", 1, store),
        {
            let services = services.clone();
            move |context| {
                services.replace(Some((
                    context.restoration_scope().unwrap().child(key("field")),
                    context.restoration().unwrap(),
                )));
                SizedBox::shrink().into()
            }
        },
    )
    .unwrap();
    let (scope, handle) = services.take().unwrap();
    (app, scope, handle)
}

fn initial() -> TextEditingValue {
    TextEditingValue::new("hello")
        .with_selection(TextSelection::new(1, 3))
        .with_composing(Some(ComposingRange::new(1, 3)))
}

#[test]
fn a_relaunch_restores_only_committed_text_even_when_the_default_matches() {
    let store = Arc::new(InMemoryRestorationStore::new());
    let (mut app, scope, handle) = config(store.clone());
    let text = key("text");
    let property =
        RestorableTextEditingController::from_scope(scope.clone(), text.clone(), initial());
    let editor = property.controller();
    assert_eq!(editor.value(), initial());

    editor.set_text("café 🌲");
    assert_eq!(scope.get_json(&text), Some(json!("café 🌲")));
    let writes = handle.diagnostics().save_requests;
    editor.set_selection(TextSelection::new(1, 5));
    editor.set_composing(Some(ComposingRange::new(1, 5)));
    assert_eq!(handle.diagnostics().save_requests, writes);
    assert_eq!(editor.selection_if_set(), Some(TextSelection::new(1, 5)));
    assert_eq!(editor.composing(), Some(ComposingRange::new(1, 5)));
    app.shutdown();

    let (_reopened, scope, _) = config(store);
    let default = TextEditingValue::new("café 🌲")
        .with_selection(TextSelection::new(1, 5))
        .with_composing(Some(ComposingRange::new(1, 5)));
    let restored = RestorableTextEditingController::from_scope(scope, text, default).controller();
    assert_eq!(restored.text(), "café 🌲");
    assert_eq!(restored.selection_if_set(), None);
    assert_eq!(restored.composing(), None);
}

#[test]
fn a_checkpoint_replacement_rebinds_the_mounted_field_and_retires_the_old_writer() {
    let (_app, active, _) = config(Arc::new(InMemoryRestorationStore::new()));
    let (_checkpoint, saved, _) = config(Arc::new(InMemoryRestorationStore::new()));
    let text = key("text");
    saved.set_json(&text, json!("café 🌲"));
    let property =
        RestorableTextEditingController::from_scope(active.clone(), text.clone(), initial());
    let old = property.controller();
    old.set_text("an unsaved later edit");

    let child: Widget = Builder::new({
        let property = property.clone();
        move |_| {
            Widget::from(
                EditableText::new(property.controller())
                    .size(VIEW)
                    .text_direction(TextDirection::Ltr),
            )
            .with_key(FIELD.clone())
        }
    })
    .into();
    let mut runtime = Runtime::new(child).unwrap();
    let now = Instant::now();
    let bounds = Constraints::tight(VIEW);
    runtime.run_frame_at(bounds, now).unwrap();
    let mounted = runtime.tree().element_with_key(&FIELD).unwrap();
    assert!(property.restore_checkpoint(saved.clone()));
    runtime
        .run_frame_at(bounds, now + Duration::from_millis(16))
        .unwrap();
    assert_eq!(runtime.tree().element_with_key(&FIELD), Some(mounted));
    let new = property.controller();
    assert_eq!(new.text(), "café 🌲");
    assert_eq!(new.selection_if_set(), None);
    assert_eq!(new.composing(), None);

    old.set_text("stale controller edit");
    assert_eq!(saved.get_json(&text), Some(json!("café 🌲")));
    new.set_text("fresh edit");
    assert_eq!(saved.get_json(&text), Some(json!("fresh edit")));
    assert_eq!(active.get_json(&text), Some(json!("an unsaved later edit")));

    let alias = property.clone();
    assert_eq!(alias.dispose(), Ok(()));
    assert_eq!(property.dispose(), Err(RestorablePropertyDisposed));
    new.set_text("local after disposal");
    assert_eq!(saved.get_json(&text), Some(json!("fresh edit")));
}

#[test]
fn entering_an_empty_scope_preserves_local_value_and_composition() {
    let (_app, scope, _) = config(Arc::new(InMemoryRestorationStore::new()));
    let text = key("text");
    let property = RestorableTextEditingController::detached(text.clone(), initial());
    let old = property.controller();
    assert!(property.rebind_scope(Some(scope.clone())));
    assert_eq!(property.controller().value(), initial());
    assert_eq!(scope.get_json(&text), Some(json!("hello")));

    old.set_text("still connected");
    assert_eq!(scope.get_json(&text), Some(json!("still connected")));
    assert!(property.rebind_scope(None));
    old.set_text("disabled");
    assert_eq!(scope.get_json(&text), Some(json!("still connected")));
}

#[test]
fn nullable_property_values_keep_their_exact_integer_and_double_types() {
    use incular_runtime::{RestorableDoubleN, RestorableIntN};

    fn takes_int(value: Option<i64>) -> Option<i64> {
        value
    }
    fn takes_double(value: Option<f64>) -> Option<f64> {
        value
    }

    let (_app, scope, _) = config(Arc::new(InMemoryRestorationStore::new()));
    let integer = RestorableIntN::from_scope(scope.clone(), key("nullable_int"), None);
    let double = RestorableDoubleN::from_scope(scope.clone(), key("nullable_double"), None);
    assert_eq!(takes_int(integer.get()), None);
    assert_eq!(takes_double(double.get()), None);

    integer.set(Some(24));
    double.set(Some(1.5));
    assert_eq!(takes_int(integer.get()), Some(24));
    assert_eq!(takes_double(double.get()), Some(1.5));
    assert_eq!(scope.get_json(&key("nullable_int")), Some(json!(24)));
    assert_eq!(scope.get_json(&key("nullable_double")), Some(json!(1.5)));

    assert!(integer.set(None));
    assert!(double.set(None));
    assert_eq!(
        scope.get_json(&key("nullable_int")),
        Some(serde_json::Value::Null)
    );
    assert_eq!(
        scope.get_json(&key("nullable_double")),
        Some(serde_json::Value::Null)
    );
}

#[test]
fn restoring_an_empty_checkpoint_reuses_the_initial_editing_value_not_the_live_edit() {
    let (_app, scope, _) = config(Arc::new(InMemoryRestorationStore::new()));
    let text = key("text");
    let property =
        RestorableTextEditingController::from_scope(scope.clone(), text.clone(), initial());
    let old = property.controller();
    assert_eq!(scope.get_json(&text), Some(json!("hello")));
    old.set_text("different live text");
    scope.remove(&text);

    assert!(property.restore_checkpoint(scope.clone()));
    assert_eq!(property.controller().value(), initial());
    assert_eq!(scope.get_json(&text), Some(json!("hello")));
    old.set_text("stale mutation");
    assert_eq!(scope.get_json(&text), Some(json!("hello")));
    assert_eq!(property.dispose(), Ok(()));
    assert!(!property.restore_checkpoint(scope));
}
