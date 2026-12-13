//! Mount, update and restart the complete property set.
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{RestorationKey, RestorationScope, Size};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, Restorable, RestorableDateTime, RestorableDateTimeN,
    RestorableEnum, RestorableEnumError, RestorableEnumN, RestorableTextEditingController,
    RestorationConfig, RestorationDateTime, RestorationHandle, RestorationPropertyRegistry,
    Runtime,
};
use incular_text::TextEditingValue;
use incular_widgets::{
    Builder, Column, EditableText, SizedBox, Text, UnmanagedRestorationScope, Widget,
    current_restoration_scope, internal::Key,
};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct UserScore(i64);

struct Properties {
    number: Restorable<Number>,
    double: Restorable<f64>,
    integer: Restorable<i64>,
    string: Restorable<String>,
    boolean: Restorable<bool>,
    date: RestorableDateTime,
    choice: RestorableEnum<u8>,
    nullable_number: Restorable<Option<Number>>,
    nullable_double: Restorable<Option<f64>>,
    nullable_integer: Restorable<Option<i64>>,
    nullable_string: Restorable<Option<String>>,
    nullable_boolean: Restorable<Option<bool>>,
    nullable_date: RestorableDateTimeN,
    nullable_choice: RestorableEnumN<u8>,
    editor: RestorableTextEditingController,
    score: Restorable<UserScore>,
}

const START_DATE: i64 = 1_615_852_800_000;
const UPDATED_DATE: i64 = 1_593_820_800_000;
const NULLABLE_DATE: i64 = 1_585_958_400_000;

fn date(millis: i64) -> RestorationDateTime {
    RestorationDateTime::from_unix_millis(millis).unwrap()
}

fn key(value: &str) -> RestorationKey {
    RestorationKey::new(value).unwrap()
}

fn value_binding<T: Clone + PartialEq + Serialize + serde::de::DeserializeOwned + 'static>(
    scope: Option<&RestorationScope>,
    name: &str,
    value: T,
) -> Restorable<T> {
    match scope {
        Some(scope) => Restorable::from_scope(scope.clone(), key(name), value),
        None => Restorable::detached(key(name), value),
    }
}

impl Properties {
    fn new(scope: Option<&RestorationScope>) -> Self {
        let choices = [(1_u8, "one"), (2, "two"), (3, "three"), (4, "four")];
        let (ordinary_date, nullable_date, choice, nullable_choice, editor) = match scope {
            Some(scope) => (
                RestorableDateTime::from_scope(scope.clone(), key("date"), date(START_DATE)),
                RestorableDateTimeN::from_scope(scope.clone(), key("date-n"), None),
                RestorableEnum::from_scope(scope.clone(), key("choice"), 1, choices).unwrap(),
                RestorableEnumN::from_scope(scope.clone(), key("choice-n"), None, choices).unwrap(),
                RestorableTextEditingController::from_scope(
                    scope.clone(),
                    key("editor"),
                    TextEditingValue::new("FooBar"),
                ),
            ),
            None => (
                RestorableDateTime::detached(key("date"), date(START_DATE)),
                RestorableDateTimeN::detached(key("date-n"), None),
                RestorableEnum::detached(key("choice"), 1, choices).unwrap(),
                RestorableEnumN::detached(key("choice-n"), None, choices).unwrap(),
                RestorableTextEditingController::detached(
                    key("editor"),
                    TextEditingValue::new("FooBar"),
                ),
            ),
        };
        Self {
            number: value_binding(scope, "num", Number::from(99)),
            double: value_binding(scope, "double", 123.2),
            integer: value_binding(scope, "int", 42),
            string: value_binding(scope, "string", "hello world".into()),
            boolean: value_binding(scope, "bool", false),
            date: ordinary_date,
            choice,
            nullable_number: value_binding(scope, "num-n", None),
            nullable_double: value_binding(scope, "double-n", None),
            nullable_integer: value_binding(scope, "int-n", None),
            nullable_string: value_binding(scope, "string-n", None),
            nullable_boolean: value_binding(scope, "bool-n", None),
            nullable_date,
            nullable_choice,
            editor,
            score: value_binding(scope, "custom", UserScore(55)),
        }
    }

    fn read(&self) -> Value {
        json!([
            self.number.get(),
            self.double.get(),
            self.integer.get(),
            self.string.get(),
            self.boolean.get(),
            self.date.get().unix_millis(),
            self.choice.get(),
            self.nullable_number.get(),
            self.nullable_double.get(),
            self.nullable_integer.get(),
            self.nullable_string.get(),
            self.nullable_boolean.get(),
            self.nullable_date.get().map(|value| value.unix_millis()),
            self.nullable_choice.get(),
            self.editor
                .controller()
                .with_value(|value| value.text.clone()),
            self.score.get(),
        ])
    }

    fn edit(&self) {
        self.number.set(Number::from_f64(42.2).unwrap());
        self.double.set(441.3);
        self.integer.set(10);
        self.string.set("guten tag".into());
        self.boolean.set(true);
        self.date.set(date(UPDATED_DATE));
        self.choice.set(2).unwrap();
        self.nullable_number.set(Number::from_f64(5.0));
        self.nullable_double.set(Some(2.0));
        self.nullable_integer.set(Some(1));
        self.nullable_string.set(Some("hullo".into()));
        self.nullable_boolean.set(Some(false));
        self.nullable_date.set(Some(date(NULLABLE_DATE)));
        self.nullable_choice.set(Some(3)).unwrap();
        self.editor.controller().set_text("blabla");
        self.score.set(UserScore(53));
    }

    fn edit_again(&self) {
        self.number.set(Number::from(20));
        self.double.set(20.);
        self.integer.set(20);
        self.string.set("ciao".into());
        self.boolean.set(false);
        self.date.set(date(1_583_107_200_000));
        self.choice.set(4).unwrap();
        self.nullable_number.set(Number::from_f64(20.));
        self.nullable_double.set(Some(20.));
        self.nullable_integer.set(Some(20));
        self.nullable_string.set(Some("ni hao".into()));
        self.nullable_boolean.set(None);
        self.nullable_date.set(Some(date(1_588_636_800_000)));
        self.nullable_choice.set(Some(2)).unwrap();
        self.editor.controller().set_text("blub");
        self.score.set(UserScore(20));
    }

    fn restore(&self, scope: &RestorationScope) {
        macro_rules! restore {
            ($field:ident, $default:expr) => {
                assert!(self.$field.restore_checkpoint(scope.clone(), $default))
            };
        }
        restore!(number, Number::from(99));
        restore!(double, 123.2);
        restore!(integer, 42);
        restore!(string, "hello world".into());
        restore!(boolean, false);
        restore!(date, date(START_DATE));
        assert!(self.choice.restore_checkpoint(scope.clone(), 1).unwrap());
        restore!(nullable_number, None);
        restore!(nullable_double, None);
        restore!(nullable_integer, None);
        restore!(nullable_string, None);
        restore!(nullable_boolean, None);
        restore!(nullable_date, None);
        assert!(
            self.nullable_choice
                .restore_checkpoint(scope.clone(), None)
                .unwrap()
        );
        assert!(self.editor.restore_checkpoint(scope.clone()));
        restore!(score, UserScore(55));
    }
}

fn initial_values() -> Value {
    json!([
        99,
        123.2,
        42,
        "hello world",
        false,
        START_DATE,
        1,
        null,
        null,
        null,
        null,
        null,
        null,
        null,
        "FooBar",
        55
    ])
}

fn edited_values() -> Value {
    json!([
        42.2,
        441.3,
        10,
        "guten tag",
        true,
        UPDATED_DATE,
        2,
        5.0,
        2.0,
        1,
        "hullo",
        false,
        NULLABLE_DATE,
        3,
        "blabla",
        53
    ])
}

fn view_contents(state: &Properties) -> Widget {
    let message: Widget = Text::new(state.string.get())
        .text_direction(TextDirection::Ltr)
        .into();
    let editor: Widget = EditableText::new(state.editor.controller())
        .text_direction(TextDirection::Ltr)
        .size(Size::new(160., 24.))
        .into();
    Column::new([message.with_key("message"), editor.with_key("editor")]).into()
}

#[test]
fn all_local_values_and_the_mounted_editor_work_without_a_restoration_scope() {
    let state = Rc::new(Properties::new(None));
    let mut runtime = Runtime::new(
        Builder::new({
            let state = state.clone();
            move |context| {
                assert!(current_restoration_scope(context).is_none());
                view_contents(&state)
            }
        })
        .into(),
    )
    .unwrap();
    let frame = |runtime: &mut Runtime| {
        runtime
            .run_frame(Constraints::tight(Size::new(200., 120.)))
            .unwrap();
    };
    frame(&mut runtime);
    let message_key = Key::from("message");
    let editor_key = Key::from("editor");
    let message = runtime.tree().element_with_key(&message_key).unwrap();
    let editor = runtime.tree().element_with_key(&editor_key).unwrap();
    assert_eq!(state.read(), initial_values());
    let exposed_text = |runtime: &Runtime| {
        runtime
            .tree()
            .element_widget(message)
            .unwrap()
            .text_if_any()
    };
    assert_eq!(exposed_text(&runtime).as_deref(), Some("hello world"));

    state.edit();
    frame(&mut runtime);
    assert_eq!(state.read(), edited_values());
    assert_eq!(runtime.tree().element_with_key(&message_key), Some(message));
    assert_eq!(runtime.tree().element_with_key(&editor_key), Some(editor));
    assert_eq!(exposed_text(&runtime).as_deref(), Some("guten tag"));
    let mounted = runtime.tree().text_controller(editor).unwrap();
    assert_eq!(mounted.with_value(|value| value.text.clone()), "blabla");
}

fn launch_from_store(
    store: Arc<InMemoryRestorationStore>,
) -> (Application, Rc<Properties>, Rc<RefCell<Option<String>>>) {
    let created = Rc::new(RefCell::new(None::<Rc<Properties>>));
    let rendered = Rc::new(RefCell::new(None));
    let app = Application::new_with_restoration(
        WindowOptions::default(),
        RestorationConfig::new("org.incular.flutter350.all-local-property-types", 1, store),
        {
            let (created, rendered) = (created.clone(), rendered.clone());
            move |context| {
                let scope = context
                    .restoration_scope()
                    .expect("the main view has a saved root");
                let state = Rc::new(Properties::new(Some(&scope)));
                created.replace(Some(state.clone()));
                let contents = Builder::new({
                    let rendered = rendered.clone();
                    let expected_scope = scope.clone();
                    move |context| {
                        assert!(
                            current_restoration_scope(context)
                                .is_some_and(|actual| actual.same_location(&expected_scope))
                        );
                        rendered.replace(Some(state.string.get()));
                        view_contents(&state)
                    }
                });
                UnmanagedRestorationScope::with_optional_scope(Some(scope), contents).into()
            }
        },
    )
    .unwrap();
    (app, created.take().unwrap(), rendered)
}

fn paint_app(app: &mut Application) {
    let (display, _) = app
        .run_window_frame_at(
            app.primary_window(),
            Constraints::tight(Size::new(200., 120.)),
            Instant::now(),
        )
        .unwrap()
        .expect("paint the retained application");
    assert!(
        display
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, incular_rendering::PaintCommand::GlyphRun { .. }))
    );
}

#[test]
fn a_fresh_application_restores_the_complete_property_set_before_first_paint() {
    let store = Arc::new(InMemoryRestorationStore::default());
    let (mut app, first, displayed) = launch_from_store(store.clone());
    assert_eq!(first.read(), initial_values());
    paint_app(&mut app);
    assert_eq!(displayed.borrow().as_deref(), Some("hello world"));

    first.edit();
    paint_app(&mut app);
    assert_eq!(first.read(), edited_values());
    assert_eq!(displayed.borrow().as_deref(), Some("guten tag"));
    app.shutdown();
    drop(app);

    let (mut app, restored, next_display) = launch_from_store(store);
    assert!(
        !Rc::ptr_eq(&first, &restored),
        "the fresh app creates new property state"
    );
    assert_eq!(restored.read(), edited_values());
    paint_app(&mut app);
    assert_eq!(next_display.borrow().as_deref(), Some("guten tag"));
}

fn open_scope(
    store: Arc<InMemoryRestorationStore>,
) -> (Application, RestorationScope, RestorationHandle) {
    let root = Rc::new(RefCell::new(None));
    let app = Application::new_with_restoration(
        WindowOptions::default(),
        RestorationConfig::new("org.incular.flutter350.all-local-property-types", 1, store),
        {
            let root = root.clone();
            move |context| {
                root.replace(Some((
                    context
                        .restoration_scope()
                        .unwrap()
                        .child(key("restorable-widget")),
                    context.restoration().unwrap(),
                )));
                SizedBox::shrink().into()
            }
        },
    )
    .unwrap();
    let (scope, handle) = root.take().unwrap();
    (app, scope, handle)
}

#[test]
fn a_mounted_owner_restores_an_older_snapshot_then_loads_defaults_from_an_empty_one() {
    use std::{thread, time::Duration};

    let active_store = Arc::new(InMemoryRestorationStore::new());
    let (mut active_app, active, handle) = open_scope(active_store.clone());
    let state = Rc::new(Properties::new(Some(&active)));
    let child: Widget = Builder::new({
        let state = state.clone();
        move |_| view_contents(&state)
    })
    .into();
    let scene = |scope| UnmanagedRestorationScope::with_scope(scope, child.clone()).into();
    let mut runtime = Runtime::new(scene(active.clone())).unwrap();
    let frame = |runtime: &mut Runtime| {
        runtime
            .run_frame(Constraints::tight(Size::new(200., 120.)))
            .unwrap();
    };
    let message = Key::from("message");
    let editor = Key::from("editor");
    frame(&mut runtime);
    let message_id = runtime.tree().element_with_key(&message).unwrap();
    let editor_id = runtime.tree().element_with_key(&editor).unwrap();
    let check_view = |runtime: &Runtime, label: &str, text: &str| {
        assert_eq!(runtime.tree().element_with_key(&message), Some(message_id));
        assert_eq!(runtime.tree().element_with_key(&editor), Some(editor_id));
        assert_eq!(
            runtime
                .tree()
                .element_widget(message_id)
                .unwrap()
                .text_if_any()
                .as_deref(),
            Some(label)
        );
        assert_eq!(
            runtime.tree().text_controller(editor_id).unwrap().text(),
            text
        );
    };
    check_view(&runtime, "hello world", "FooBar");
    state.edit();
    frame(&mut runtime);
    check_view(&runtime, "guten tag", "blabla");
    handle.flush();
    let deadline = Instant::now() + Duration::from_secs(5);
    let bytes = loop {
        active_app.process_runtime_work();
        let diag = handle.diagnostics();
        assert_eq!(diag.last_save_error, None);
        if diag.persisted_generation == diag.dirty_generation {
            break active_store.bytes().unwrap();
        }
        assert!(Instant::now() < deadline, "checkpoint did not finish");
        thread::sleep(Duration::from_millis(1));
    };

    state.edit_again();
    frame(&mut runtime);
    check_view(&runtime, "ciao", "blub");
    let old_editor = state.editor.controller();
    let historical_store = Arc::new(InMemoryRestorationStore::new());
    historical_store.set_bytes(Some(bytes));
    let (_history_app, historical, history_handle) = open_scope(historical_store);
    let saved_requests = history_handle.diagnostics().save_requests;
    state.restore(&historical);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(historical.clone()))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(state.read(), edited_values());
    check_view(&runtime, "guten tag", "blabla");
    assert_ne!(old_editor, state.editor.controller());
    assert_eq!(history_handle.diagnostics().save_requests, saved_requests);
    old_editor.set_text("stale writer");
    assert_eq!(active.get_json(&key("editor")), Some(json!("blub")));
    assert_eq!(historical.get_json(&key("editor")), Some(json!("blabla")));

    let (_empty_app, empty, _) = open_scope(Arc::new(InMemoryRestorationStore::new()));
    state.restore(&empty);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(empty.clone()))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(state.read(), initial_values());
    check_view(&runtime, "hello world", "FooBar");
    state.string.set("from the restored owner".into());
    assert_eq!(
        empty.get_json(&key("string")),
        Some(json!("from the restored owner"))
    );
    assert_eq!(
        historical.get_json(&key("string")),
        Some(json!("guten tag"))
    );
}

#[test]
fn a_checkpoint_at_the_same_address_validates_names_and_preserves_registry_ownership() {
    let (_app, active, handle) = open_scope(Arc::new(InMemoryRestorationStore::new()));
    let (_other_app, other, _) = open_scope(Arc::new(InMemoryRestorationStore::new()));
    let id = key("owned");
    let registry = RestorationPropertyRegistry::new(active.clone());
    let owned = Restorable::detached(id.clone(), 10);
    registry.register(&owned, id.clone(), 10).unwrap();
    assert!(owned.set(30));
    active.set_json(&id, json!(20));
    let writes = handle.diagnostics().save_requests;
    assert!(owned.restore_checkpoint(active.clone(), 10));
    assert_eq!(owned.get_registered().unwrap(), 20);
    assert_eq!(handle.diagnostics().save_requests, writes);
    assert!(!owned.restore_checkpoint(other.clone(), 10));
    assert_eq!(owned.get(), 20);
    assert_eq!(other.get_json(&id), None);
    drop(registry);
    assert!(!owned.restore_checkpoint(active.clone(), 10));

    let damaged = key("damaged");
    let fallback = Restorable::from_scope(active.clone(), damaged.clone(), 10);
    other.set_json(&damaged, json!("not an integer"));
    assert!(fallback.restore_checkpoint(other.clone(), 42));
    assert_eq!(fallback.get(), 42);
    assert_eq!(other.get_json(&damaged), Some(json!("not an integer")));

    let nullable = key("nullable-date");
    let some_date = Some(date(START_DATE));
    let date = RestorableDateTimeN::from_scope(active.clone(), nullable.clone(), some_date);
    other.set_json(&nullable, Value::Null);
    assert!(date.restore_checkpoint(other.clone(), some_date));
    assert_eq!(date.get(), None);
    assert_eq!(other.get_json(&nullable), Some(Value::Null));

    let id = key("choice");
    let choice =
        RestorableEnum::from_scope(active.clone(), id.clone(), 1, [(1, "one"), (2, "two")])
            .unwrap();
    other.set_json(&id, json!("unknown"));
    assert_eq!(
        choice.restore_checkpoint(other.clone(), 1),
        Err(RestorableEnumError::SavedValueNotAllowed)
    );
    assert!(choice.set(2).unwrap());
    assert_eq!(active.get_json(&id), Some(json!("two")));
    assert_eq!(other.get_json(&id), Some(json!("unknown")));
    assert_eq!(
        choice.restore_checkpoint(other.clone(), 4),
        Err(RestorableEnumError::DefaultNotAllowed)
    );
    assert_eq!(choice.get(), 2);

    let id = key("disabled");
    let local = Restorable::from_scope(active.clone(), id.clone(), 10);
    assert!(local.set_enabled(false));
    assert!(local.set(99));
    assert!(local.restore_checkpoint(active.clone(), 10));
    assert_eq!(local.get(), 10);
    assert_eq!(active.get_json(&id), None);
    local.dispose().unwrap();
    assert!(!local.restore_checkpoint(other.clone(), 50));
    assert_eq!(other.get_json(&id), None);
}

#[test]
fn all_sixteen_property_assignments_notify_in_order_and_equal_values_are_silent() {
    let (_app, scope, _) = open_scope(Arc::new(InMemoryRestorationStore::new()));
    let state = Rc::new(Properties::new(Some(&scope)));
    let mut runtime = Runtime::new(
        Builder::new({
            let state = state.clone();
            move |_| view_contents(&state)
        })
        .into(),
    )
    .unwrap();
    let frame = |runtime: &mut Runtime| {
        runtime
            .run_frame(Constraints::tight(Size::new(200., 120.)))
            .unwrap();
    };
    frame(&mut runtime);
    let label_id = runtime
        .tree()
        .element_with_key(&Key::from("message"))
        .unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    macro_rules! observe {
        ($field:ident) => {{
            let log = log.clone();
            state
                .$field
                .observe(move || log.borrow_mut().push(stringify!($field)))
        }};
    }
    let subscriptions = [
        observe!(number),
        observe!(double),
        observe!(integer),
        observe!(string),
        observe!(boolean),
        observe!(date),
        observe!(choice),
        observe!(nullable_number),
        observe!(nullable_double),
        observe!(nullable_integer),
        observe!(nullable_string),
        observe!(nullable_boolean),
        observe!(nullable_date),
        observe!(nullable_choice),
        observe!(editor),
        observe!(score),
    ];
    let assign = |check_each| {
        macro_rules! write {
            ($field:ident, $expression:expr) => {{
                $expression;
                if check_each {
                    assert_eq!(&*log.borrow(), &[stringify!($field)]);
                    log.borrow_mut().clear();
                }
            }};
        }
        write!(number, state.number.set(Number::from_f64(42.2).unwrap()));
        write!(double, state.double.set(42.2));
        write!(integer, state.integer.set(45));
        write!(string, state.string.set("bar".to_owned()));
        write!(boolean, state.boolean.set(true));
        write!(date, state.date.set(date(UPDATED_DATE)));
        write!(choice, state.choice.set(2).unwrap());
        write!(
            nullable_number,
            state.nullable_number.set(Number::from_f64(42.2))
        );
        write!(nullable_double, state.nullable_double.set(Some(42.2)));
        write!(nullable_integer, state.nullable_integer.set(Some(45)));
        write!(
            nullable_string,
            state.nullable_string.set(Some("bar".into()))
        );
        write!(nullable_boolean, state.nullable_boolean.set(Some(true)));
        write!(
            nullable_date,
            state.nullable_date.set(Some(date(NULLABLE_DATE)))
        );
        write!(nullable_choice, state.nullable_choice.set(Some(3)).unwrap());
        write!(editor, state.editor.controller().set_text("foo"));
        write!(score, state.score.set(UserScore(42)));
    };
    assign(true);
    frame(&mut runtime);
    assert_eq!(
        runtime
            .tree()
            .element_widget(label_id)
            .unwrap()
            .text_if_any()
            .as_deref(),
        Some("bar")
    );
    assign(false);
    assert!(log.borrow().is_empty());

    let old = state.editor.controller();
    old.set_selection(incular_text::TextSelection::new(0, 2));
    assert_eq!(scope.get_json(&key("editor")), Some(json!("foo")));
    assert_eq!(&*log.borrow(), &["editor"]);
    log.borrow_mut().clear();
    assert!(state.editor.restore_checkpoint(scope.clone()));
    assert!(log.borrow().is_empty());
    old.set_text("not the active editor");
    assert!(log.borrow().is_empty());
    state.editor.controller().set_text("new edit");
    assert_eq!(&*log.borrow(), &["editor"]);
    log.borrow_mut().clear();
    state.editor.dispose().unwrap();
    state.editor.controller().set_text("detached");
    assert!(log.borrow().is_empty());
    drop(subscriptions);
    assert!(state.string.set("detached".into()));
    assert!(log.borrow().is_empty());
}

#[test]
fn the_custom_property_hook_receives_the_previous_value_only_for_a_real_assignment() {
    use std::cell::Cell;

    let (_app, scope, _) = open_scope(Arc::new(InMemoryRestorationStore::new()));
    let state = Rc::new(Properties::new(Some(&scope)));
    let mut runtime = Runtime::new(
        Builder::new({
            let state = state.clone();
            move |_| view_contents(&state)
        })
        .into(),
    )
    .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(200., 120.)))
        .unwrap();
    let calls = Rc::new(Cell::new(0));
    let _listener = state.score.observe({
        let calls = calls.clone();
        let score = state.score.clone();
        move || {
            assert_eq!(
                calls.get(),
                1,
                "custom update runs before published notification"
            );
            assert_eq!(score.get(), UserScore(44));
        }
    });
    assert_eq!(calls.get(), 0);
    assert!(state.score.set_with_previous(UserScore(44), |previous| {
        assert_eq!(previous, UserScore(55));
        assert_eq!(state.score.get(), UserScore(44));
        calls.set(calls.get() + 1);
    }));
    assert!(
        !state
            .score
            .set_with_previous(UserScore(44), |_| panic!("equal update"))
    );
    assert_eq!(calls.get(), 1);
}
