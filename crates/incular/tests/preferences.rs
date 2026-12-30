//! `Preferences`: settings that load before the first frame and save
//! themselves when they change.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use incular::{
    prelude::*,
    reactive::{Effect, PreferencesError},
    widgets::Builder,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ID: &str = "org.incular.preferences-test";

#[derive(Store, Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Settings {
    name: String,
    volume: f32,
    recent: Vec<String>,
    font: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: "Ada".into(),
            volume: 0.5,
            recent: Vec::new(),
            font: Some("Inter".into()),
        }
    }
}

type Memory = Arc<InMemoryRestorationStore>;

fn stored(value: &Value) -> Memory {
    let memory = Memory::default();
    memory.set_bytes(Some(value.to_string().into_bytes()));
    memory
}

fn open(memory: &Memory) -> Preferences<Settings> {
    Preferences::with_storage(memory.clone())
}

fn saved(memory: &Memory) -> Value {
    memory.bytes().map_or(Value::Null, |bytes| {
        serde_json::from_slice(&bytes).expect("saved JSON")
    })
}

fn file(path: &Path) -> Preferences<Settings> {
    Preferences::with_storage(Arc::new(FileRestorationStore::new(path)))
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn app(root: impl Fn() -> Widget + 'static) -> Application {
    let mut app = Application::new(move |_| root()).expect("application");
    frame(&mut app);
    app
}

fn frame(app: &mut Application) {
    let window = app.primary_window();
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(100., 100.)),
        Instant::now(),
    )
    .expect("frame");
}

#[test]
fn a_first_start_has_the_defaults_and_writes_nothing() {
    let memory = Memory::default();
    let settings = open(&memory);
    assert_eq!(settings.get(), Settings::default());
    assert_eq!(settings.error(), None);
    settings.flush().expect("nothing to save");
    assert_eq!(memory.bytes(), None);
}

#[test]
fn a_change_saves_itself_and_is_back_on_the_next_start() {
    let directory = tempfile::tempdir().expect("directory");
    let path = directory.path().join("app/preferences.json");
    let settings = file(&path);
    settings.volume.set(0.8);
    settings.recent.update(|recent| recent.push("a.txt".into()));
    // Neither flushed nor dropped.
    wait_until(|| path.exists());

    let next = file(&path);
    assert_eq!(next.volume.get(), 0.8);
    assert_eq!(next.recent.get(), ["a.txt"]);
    assert_eq!(next.name.get(), "Ada");
}

#[test]
fn only_changed_fields_are_written() {
    let memory = stored(&json!({"from_a_newer_version": 7}));
    let settings = open(&memory);
    settings.name.set("Grace".into());
    settings.name.set("Alan".into());
    settings.flush().expect("saved");
    assert_eq!(
        saved(&memory),
        json!({"from_a_newer_version": 7, "name": "Alan"})
    );
}

#[test]
fn two_owners_of_one_storage_keep_each_others_changes() {
    let memory = Memory::default();
    let (first, second) = (open(&memory), open(&memory));
    first.name.set("Grace".into());
    first.flush().expect("saved");
    second.volume.set(1.);
    second.flush().expect("saved");
    assert_eq!(saved(&memory), json!({"name": "Grace", "volume": 1.0}));
}

#[test]
fn an_unusable_field_keeps_its_default_and_is_named() {
    let memory = stored(&json!({"name": "Grace", "volume": "loud", "font": null}));
    let settings = open(&memory);
    assert_eq!(
        settings.get(),
        Settings {
            name: "Grace".into(),
            font: None,
            ..Settings::default()
        }
    );
    let Some(PreferencesError::Load(message)) = settings.error() else {
        panic!("a load error");
    };
    assert!(message.contains("`volume`"), "{message}");
    assert!(!message.contains("`name`"), "{message}");
}

#[test]
fn a_damaged_file_gives_the_defaults_and_is_replaced_by_the_next_change() {
    let memory = Memory::default();
    memory.set_bytes(Some(b"{\"name\": ".to_vec()));
    let settings = open(&memory);
    assert_eq!(settings.get(), Settings::default());
    assert!(matches!(settings.error(), Some(PreferencesError::Load(_))));

    settings.volume.set(1.);
    settings.flush().expect("saved");
    assert_eq!(settings.error(), None);
    assert_eq!(saved(&memory), json!({"volume": 1.0}));
}

#[derive(Store, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Renamed {
    #[serde(alias = "name")]
    full_name: String,
    added: u32,
}

#[test]
fn a_renamed_field_is_found_under_its_old_name() {
    let memory = stored(&json!({"name": "Grace", "volume": 1.0}));
    let settings = Preferences::<Renamed>::with_storage(memory.clone());
    assert_eq!(settings.full_name.get(), "Grace");
    assert_eq!(settings.error(), None);

    settings.full_name.set("Grace Hopper".into());
    settings.flush().expect("saved");
    let next = Preferences::<Renamed>::with_storage(memory);
    assert_eq!(next.full_name.get(), "Grace Hopper");
    assert_eq!(next.error(), None);
}

#[test]
fn a_failed_save_is_reported_and_kept_for_the_next_one() {
    let memory = Memory::default();
    let settings = open(&memory);
    settings.name.set("Grace".into());
    memory.fail_next_save("disk full");
    let error = settings.flush().expect_err("disk full");
    assert_eq!(error, PreferencesError::Save("disk full".into()));
    assert_eq!(settings.error(), Some(error));

    settings.volume.set(1.);
    settings.flush().expect("saved");
    assert_eq!(settings.error(), None);
    assert_eq!(saved(&memory), json!({"name": "Grace", "volume": 1.0}));
}

#[test]
fn an_unusable_id_leaves_working_settings_that_are_not_saved() {
    let settings = Preferences::<Settings>::open("../elsewhere");
    assert!(matches!(settings.error(), Some(PreferencesError::Load(_))));
    settings.volume.set(1.);
    assert_eq!(settings.volume.get(), 1.);
    assert!(matches!(settings.flush(), Err(PreferencesError::Save(_))));
    assert!(
        Preferences::<Settings>::open_named(ID, "a/b")
            .error()
            .is_some()
    );
}

#[test]
fn dropping_the_last_clone_saves() {
    let memory = Memory::default();
    let settings = open(&memory);
    let clone = settings.clone();
    clone.name.set("Grace".into());
    drop(settings);
    drop(clone);
    assert_eq!(saved(&memory), json!({"name": "Grace"}));
}

#[test]
fn suspending_and_closing_the_app_save() {
    let memory = Memory::default();
    let settings = open(&memory);
    let mut app = app(|| SizedBox::new().into());
    settings.name.set("Grace".into());
    app.handle_application_lifecycle(incular_platform::PlatformLifecycle::Suspended);
    assert_eq!(saved(&memory), json!({"name": "Grace"}));

    settings.name.set("Alan".into());
    app.shutdown();
    assert_eq!(saved(&memory), json!({"name": "Alan"}));
}

#[test]
fn a_change_rebuilds_only_the_readers_of_its_field() {
    let settings = open(&stored(&json!({"name": "Grace"})));
    let builds = Rc::new((Cell::new(0), Cell::new(0)));
    let seen = Rc::new(RefCell::new(String::new()));
    let mut app = app({
        let (settings, builds, seen) = (settings.clone(), builds.clone(), seen.clone());
        move || {
            let (names, volumes, seen) = (builds.clone(), builds.clone(), seen.clone());
            settings.provide(Column::new([
                Builder::new(move |context| {
                    names.0.set(names.0.get() + 1);
                    seen.replace(Preferences::<Settings>::of(context).name.get());
                    SizedBox::new().into()
                }),
                Builder::new(move |context| {
                    volumes.1.set(volumes.1.get() + 1);
                    let _ = Preferences::<Settings>::of(context).volume.get();
                    SizedBox::new().into()
                }),
            ]))
        }
    });
    // The first frame has the saved value.
    assert_eq!(*seen.borrow(), "Grace");
    settings.name.set("Alan".into());
    frame(&mut app);
    assert_eq!(*seen.borrow(), "Alan");
    assert_eq!((builds.0.get(), builds.1.get()), (2, 1));
}

#[test]
fn an_effect_that_writes_a_setting_does_not_depend_on_the_others() {
    let settings = open(&Memory::default());
    let source = Signal::new(0.1_f32);
    let runs = Rc::new(Cell::new(0));
    let effect = Effect::new({
        let (settings, source, runs) = (settings.clone(), source.clone(), runs.clone());
        move || {
            runs.set(runs.get() + 1);
            settings.volume.set(source.get());
        }
    });
    let mut app = app(move || {
        effect.mount();
        SizedBox::new().into()
    });
    source.set(0.2);
    frame(&mut app);
    let before = runs.get();
    assert_eq!(settings.volume.get(), 0.2);

    settings.name.set("Grace".into());
    frame(&mut app);
    frame(&mut app);
    assert_eq!(runs.get(), before);
}

#[test]
fn settings_opened_inside_a_builder_do_not_subscribe_it() {
    let builds = Rc::new(Cell::new(0));
    let opened = Rc::new(RefCell::new(None));
    let mut app = app({
        let (builds, opened) = (builds.clone(), opened.clone());
        move || {
            builds.set(builds.get() + 1);
            opened
                .borrow_mut()
                .get_or_insert_with(|| open(&Memory::default()));
            SizedBox::new().into()
        }
    });
    let settings = opened.borrow().clone().expect("opened");
    settings.name.set("Grace".into());
    frame(&mut app);
    assert_eq!(builds.get(), 1);
}

#[derive(TypedForm, Default)]
struct SignIn {
    user: String,
}

#[test]
fn settings_that_open_when_a_form_is_sent_are_saved() {
    let (memory, opened) = (Memory::default(), Rc::new(RefCell::new(None)));
    TypedForm::<SignIn>::default().submit({
        let (memory, opened) = (memory.clone(), opened.clone());
        move |_| *opened.borrow_mut() = Some(open(&memory))
    });
    let settings = opened.take().expect("the form was sent");
    settings.volume.set(0.75);
    settings.flush().expect("saved");
    assert_eq!(saved(&memory)["volume"], json!(0.75));
}
