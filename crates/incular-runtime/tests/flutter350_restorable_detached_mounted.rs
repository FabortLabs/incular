//! Mount, update and restart the complete property set.
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{RestorationKey, RestorationScope, Size};
use incular_platform::WindowOptions;
use incular_runtime::{
    Application, InMemoryRestorationStore, Restorable, RestorableDateTime, RestorableDateTimeN,
    RestorableEnum, RestorableEnumN, RestorableTextEditingController, RestorationConfig,
    RestorationDateTime, Runtime,
};
use incular_text::TextEditingValue;
use incular_widgets::{
    Builder, Column, EditableText, Text, UnmanagedRestorationScope, Widget,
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
        let choices = [(1_u8, "one"), (2, "two"), (3, "three")];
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
