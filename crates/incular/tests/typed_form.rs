//! `TypedForm`: a form derived from a struct, driven as an application does.

use std::{
    cell::{Cell, RefCell},
    fmt,
    num::ParseIntError,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_channel::oneshot;
use incular::{
    controls_prelude::{Checkbox, TextField, field},
    platform::{PlatformEvent, WindowEvent},
    prelude::*,
    reactive::Effect,
    semantics::Role,
    text::{TextEditingValue, TextRange, TextSelection},
    widgets::{BuildContext as WidgetContext, Builder},
};

#[derive(Clone, Debug, PartialEq)]
enum Problem {
    Missing,
    NotANumber,
    TooYoung,
    Different,
    Taken,
    Offline,
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, formatter)
    }
}

impl From<ParseIntError> for Problem {
    fn from(_: ParseIntError) -> Self {
        Self::NotANumber
    }
}

fn filled(text: &str) -> Result<(), Problem> {
    if text.is_empty() {
        Err(Problem::Missing)
    } else {
        Ok(())
    }
}

fn passwords_match(form: &SignUp, errors: &mut SignUpErrors) {
    if form.password != form.repeated {
        errors.repeated = Some(Problem::Different);
    }
}

#[derive(TypedForm, Clone, Debug, Default, PartialEq)]
#[form(error = Problem, check = passwords_match)]
struct SignUp {
    #[form(check = filled)]
    name: String,
    #[form(check = |age| if *age < 18 { Err(Problem::TooYoung) } else { Ok(()) })]
    age: u32,
    password: String,
    repeated: String,
    #[form(check = |accepted: &bool| accepted.then_some(()).ok_or(Problem::Missing))]
    terms: bool,
}

fn valid() -> SignUp {
    SignUp {
        name: "Ada".into(),
        age: 36,
        password: "secret".into(),
        repeated: "secret".into(),
        terms: true,
    }
}

#[derive(TypedForm, Clone, Debug, Default, PartialEq)]
struct Note {
    title: String,
    pages: Option<String>,
}

type Reply = Result<(), Problem>;
type Request = (String, oneshot::Sender<Reply>);

/// Answers when the test says so.
#[derive(Clone, Default)]
struct Server(Arc<Mutex<Vec<Request>>>);

impl Server {
    fn ask(&self, name: String) -> impl Future<Output = Reply> + Send + use<> {
        let (sender, receiver) = oneshot::channel();
        self.0.lock().unwrap().push((name, sender));
        async move { receiver.await.expect("the test answers") }
    }

    /// The names nobody answered yet.
    fn asked(&self) -> Vec<String> {
        let requests = self.0.lock().unwrap();
        requests.iter().map(|(name, _)| name.clone()).collect()
    }

    fn answer(&self, name: &str, reply: Reply) {
        let mut requests = self.0.lock().unwrap();
        let index = requests.iter().position(|(asked, _)| asked == name);
        let (_, sender) = requests.remove(index.expect("a request for that name"));
        // The form may have dropped a request it no longer needs.
        let _ = sender.send(reply);
    }
}

struct App(Application);

impl App {
    fn new(root: impl Fn() -> Widget + 'static) -> Self {
        let app = Application::new(move |_| Directionality::new(TextDirection::Ltr, root()).into());
        let mut app = Self(app.expect("application"));
        app.frames();
        app
    }

    /// Enough frames for a focus change to reach the form and come back.
    fn frames(&mut self) {
        for _ in 0..3 {
            self.0.process_runtime_work();
            let window = self.0.primary_window();
            let view = Constraints::tight(Size::new(400., 600.));
            self.0
                .run_window_frame_at(window, view, Instant::now())
                .expect("frame");
        }
    }

    fn type_text(&mut self, text: &str) {
        let window = self.0.primary_window();
        let input = PlatformEvent::Input(InputEvent::Text(text.into()));
        self.0
            .handle_window_event(WindowEvent::platform(window, input));
        self.frames();
    }

    #[track_caller]
    fn until(&mut self, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "this never happened");
            std::thread::sleep(Duration::from_millis(5));
            self.frames();
        }
    }
}

/// A page with every field of the form.
fn page(form: &TypedForm<SignUp>) -> Widget {
    let fields: [Widget; 5] = [
        field::Root::text("Name", &form.name).into(),
        field::Root::text("Age", &form.age).into(),
        field::Root::text("Password", &form.password).into(),
        field::Root::text("Repeat it", &form.repeated).into(),
        field::Root::new()
            .child(Builder::new({
                let form = form.clone();
                move |_| {
                    Checkbox::new(form.terms.get())
                        .on_changed(form.terms.setter())
                        .into()
                }
            }))
            .bind(&form.terms)
            .into(),
    ];
    form.provide(Column::new(fields))
}

/// What a callback of the form got.
fn sink<T: 'static>() -> (Rc<RefCell<Vec<T>>>, impl Fn(T) + Clone + 'static) {
    let values = Rc::new(RefCell::new(Vec::new()));
    let push = values.clone();
    (values, move |value| push.borrow_mut().push(value))
}

#[test]
fn text_becomes_a_typed_value_or_a_typed_error() {
    let form = TypedForm::new(valid());
    let text = form.age.text();
    assert_eq!(text.text(), "36");

    text.set_text(" 40 ");
    assert_eq!(form.age.get(), 40);
    assert_eq!(text.text(), " 40 ", "typing is left alone");

    text.set_text("4o");
    assert_eq!(form.age.get(), 40, "the last value that parsed");
    assert_eq!(form.errors().age, Some(Problem::NotANumber));
    assert!(!form.is_valid());

    form.age.set(40);
    assert_eq!(text.text(), "40", "a value from outside replaces the text");
    assert!(form.is_valid());
    form.age.set(17);
    assert_eq!(
        (text.text(), form.errors().age),
        ("17".into(), Some(Problem::TooYoung))
    );

    let note = TypedForm::<Note>::default();
    note.pages.text().set_text("3");
    assert_eq!(note.get().pages.as_deref(), Some("3"));
    note.pages.text().set_text(" ");
    assert_eq!(note.get().pages, None);
}

#[test]
fn an_error_waits_until_editing_ends_and_then_follows_the_text() {
    let form = TypedForm::new(valid());
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    form.name.focus_node().request_focus();
    app.frames();
    assert!(form.name.focus_node().has_focus());

    form.name.text().set_text("");
    app.frames();
    assert_eq!(form.name.error(), None, "still typing");
    assert!(!form.is_valid(), "the form knows already");

    form.age.focus_node().request_focus();
    app.frames();
    assert_eq!(form.name.error(), Some(Problem::Missing));
    assert_eq!(
        form.name.binding().error_text().as_deref(),
        Some("Missing"),
        "what a control shows"
    );
    assert_eq!(form.age.error(), None);

    form.name.text().set_text("A");
    assert_eq!(form.name.error(), None);
    form.name.text().set_text("");
    assert_eq!(
        form.name.error(),
        Some(Problem::Missing),
        "shown while typing now"
    );
}

#[test]
fn when_errors_show_can_be_chosen() {
    let eager = TypedForm::new(valid()).show_errors(ShowErrors::WhileEditing);
    eager.name.set(String::new());
    assert_eq!(eager.name.error(), Some(Problem::Missing));

    let form = TypedForm::new(valid()).show_errors(ShowErrors::OnSubmit);
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    form.name.focus_node().request_focus();
    app.frames();
    form.name.text().set_text("");
    form.age.focus_node().request_focus();
    app.frames();
    assert_eq!(form.name.error(), None);
    form.validate();
    assert_eq!(form.name.error(), Some(Problem::Missing));
}

#[test]
fn a_failed_submission_shows_every_error_and_focuses_the_first() {
    let form = TypedForm::<SignUp>::default();
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    let (submitted, submit) = sink();

    form.submit(submit.clone());
    app.frames();
    assert!(submitted.borrow().is_empty());
    assert_eq!(form.name.error(), Some(Problem::Missing));
    assert_eq!(form.age.error(), Some(Problem::TooYoung));
    assert!(form.name.focus_node().has_focus());

    form.name.text().set_text("Ada");
    form.age.text().set_text("36");
    form.submit(submit.clone());
    app.frames();
    assert_eq!(form.terms.error(), Some(Problem::Missing));
    assert!(
        form.terms.focus_node().has_focus(),
        "the checkbox inside the bound widget has focus"
    );

    form.terms.set(true);
    form.submit(submit);
    assert_eq!(
        *submitted.borrow(),
        [SignUp {
            name: "Ada".into(),
            age: 36,
            terms: true,
            ..SignUp::default()
        }]
    );
}

#[test]
fn a_check_of_the_whole_form_puts_errors_on_fields() {
    let form = TypedForm::new(valid());
    form.password.set("other".into());
    assert_eq!(form.errors().repeated, Some(Problem::Different));
    assert!(!form.validate());
    assert_eq!(form.repeated.error(), Some(Problem::Different));
    form.repeated.set("other".into());
    assert_eq!(form.errors(), SignUpErrors::default());
}

#[test]
fn unsaved_changes_are_known_and_can_be_undone() {
    let form = TypedForm::new(valid());
    assert!(!form.is_dirty());
    form.age.text().set_text("");
    assert!(
        form.age.is_dirty() && form.is_dirty(),
        "text without a value"
    );
    form.age.text().set_text("36");
    assert!(!form.is_dirty(), "changed back");

    form.name.text().set_text("");
    form.validate();
    form.reset();
    assert_eq!(
        (form.get(), form.name.text().text()),
        (valid(), "Ada".into())
    );
    assert_eq!(form.name.error(), None);

    form.name.set("Grace".into());
    form.mark_saved();
    assert!(!form.is_dirty());
    form.reset();
    assert_eq!(form.name.get(), "Grace");

    form.reset_to(valid());
    assert_eq!(
        (form.is_dirty(), form.name.text().text()),
        (false, "Ada".into())
    );
}

#[test]
fn an_asynchronous_check_waits_for_a_pause_and_ignores_late_answers() {
    let (form, server) = (TypedForm::new(valid()), Server::default());
    form.name.check_async({
        let server = server.clone();
        move |name| server.ask(name)
    });
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });

    form.name.text().set_text("G");
    form.name.text().set_text("Gr");
    assert!(form.name.is_checking() && form.is_checking());
    app.until(|| !server.asked().is_empty());
    assert_eq!(server.asked(), ["Gr"], "one request for both edits");

    form.name.text().set_text("Grace");
    server.answer("Gr", Err(Problem::Taken));
    app.until(|| server.asked() == ["Grace"]);
    assert_eq!(
        form.name.error(),
        None,
        "that answer was about another name"
    );

    server.answer("Grace", Ok(()));
    app.until(|| !form.is_checking());
    assert!(form.name.is_checked());

    form.name.text().set_text("Bob");
    app.until(|| !server.asked().is_empty());
    server.answer("Bob", Err(Problem::Taken));
    app.until(|| form.name.error().is_some());
    assert_eq!(form.name.error(), Some(Problem::Taken));

    form.name.text().set_text("");
    assert!(!form.name.is_checking(), "another check failed");
    form.name.text().set_text("Ada");
    assert!(!form.name.is_checking(), "the unchanged value is fine");
    assert!(form.is_valid());
}

#[test]
fn a_submission_waits_for_asynchronous_checks() {
    let (form, server) = (TypedForm::new(valid()), Server::default());
    form.name.check_async({
        let server = server.clone();
        move |name| server.ask(name)
    });
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    let (submitted, submit) = sink();
    let submit = move |values: SignUp| submit(values.name);

    form.name.set("Bob".into());
    form.submit(submit.clone());
    form.submit(submit.clone());
    assert!(form.is_submitting());
    app.until(|| !server.asked().is_empty());
    server.answer("Bob", Err(Problem::Taken));
    app.until(|| !form.is_submitting());
    assert!(submitted.borrow().is_empty());
    assert_eq!(form.name.error(), Some(Problem::Taken));
    assert!(form.name.focus_node().has_focus());

    // A second try asks again: the name may be free now.
    form.submit(submit.clone());
    app.until(|| !server.asked().is_empty());
    server.answer("Bob", Ok(()));
    app.until(|| !submitted.borrow().is_empty());
    assert_eq!(*submitted.borrow(), ["Bob"], "one submission for two calls");

    form.name.set("Eve".into());
    form.submit(submit);
    app.until(|| !server.asked().is_empty());
    form.age.set(40);
    assert!(!form.is_submitting(), "an edit takes it back");
    server.answer("Eve", Ok(()));
    app.until(|| !form.is_checking());
    assert_eq!(submitted.borrow().len(), 1);
}

#[test]
fn a_server_answers_a_request_with_errors_for_fields() {
    let (form, server) = (TypedForm::new(valid()), Server::default());
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    let (saved, done) = sink();
    let send = {
        let (form, server) = (form.clone(), server.clone());
        move || {
            let (server, done) = (server.clone(), done.clone());
            form.send(
                move |values: SignUp| {
                    let answer = server.ask(values.name.clone());
                    async move {
                        match answer.await {
                            Ok(()) => Ok(values.name),
                            Err(Problem::Offline) => Err(SignUpErrors {
                                form: Some(Problem::Offline),
                                ..Default::default()
                            }),
                            Err(problem) => Err(SignUpErrors {
                                name: Some(problem),
                                ..Default::default()
                            }),
                        }
                    }
                },
                done,
            );
        }
    };

    form.name.set("Bob".into());
    send();
    server.answer("Bob", Err(Problem::Taken));
    app.until(|| !form.is_submitting());
    assert_eq!(form.name.error(), Some(Problem::Taken));
    assert!(form.name.focus_node().has_focus() && form.is_dirty());

    send();
    assert_eq!(
        form.name.error(),
        None,
        "what the server said may have changed"
    );
    server.answer("Bob", Err(Problem::Offline));
    app.until(|| !form.is_submitting());
    assert_eq!(form.error(), Some(Problem::Offline));
    form.name.set("Grace".into());
    assert_eq!(form.error(), None);

    send();
    form.age.set(50);
    server.answer("Grace", Ok(()));
    app.until(|| !form.is_submitting());
    assert_eq!(*saved.borrow(), ["Grace"]);
    assert!(!form.name.is_dirty());
    assert!(form.age.is_dirty(), "changed after it was sent");
}

#[test]
fn work_from_before_the_first_build_starts_with_it() {
    let (form, server) = (TypedForm::new(valid()), Server::default());
    form.name.check_async({
        let server = server.clone();
        move |name| server.ask(name)
    });
    let (submitted, submit) = sink();
    form.name.set("Grace".into());
    form.submit(submit);
    assert!(form.is_submitting() && server.asked().is_empty());

    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    app.until(|| !server.asked().is_empty());
    server.answer("Grace", Ok(()));
    app.until(|| !submitted.borrow().is_empty());
}

#[test]
fn an_edit_rebuilds_only_the_readers_of_its_field() {
    let form = TypedForm::new(valid());
    let (name, age) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    fn count(builds: &Rc<Cell<u32>>, read: impl Fn(&WidgetContext<'_>) + 'static) -> Widget {
        let builds = builds.clone();
        Builder::new(move |context| {
            builds.set(builds.get() + 1);
            read(context);
            SizedBox::new().into()
        })
        .into()
    }
    let mut app = App::new({
        let (form, name, age) = (form.clone(), name.clone(), age.clone());
        move || {
            form.provide(Column::new([
                count(&name, |context| {
                    let _ = TypedForm::<SignUp>::of(context).name.get();
                }),
                count(&age, |context| {
                    let _ = TypedForm::<SignUp>::of(context).age.error();
                }),
            ]))
        }
    });
    let before = (name.get(), age.get());
    form.name.set("Grace".into());
    app.frames();
    assert_eq!((name.get(), age.get()), (before.0 + 1, before.1));
}

#[test]
fn an_effect_that_changes_a_form_does_not_follow_it() {
    let (form, runs) = (TypedForm::new(valid()), Rc::new(Cell::new(0)));
    let effect = Effect::new({
        let (form, runs) = (form.clone(), runs.clone());
        move || {
            runs.set(runs.get() + 1);
            form.name.set("Grace".into());
            form.submit(|_| {});
            form.reset();
        }
    });
    let mut app = App::new(move || {
        effect.mount();
        SizedBox::new().into()
    });
    form.age.set(50);
    app.frames();
    assert_eq!(runs.get(), 1);
}

#[test]
fn a_missing_form_names_its_type_and_the_fix() {
    let message = Rc::new(RefCell::new(String::new()));
    let _app = App::new({
        let message = message.clone();
        move || {
            let message = message.clone();
            Builder::new(move |context| {
                assert!(TypedForm::<SignUp>::maybe_of(context).is_none());
                let panic = catch_unwind(AssertUnwindSafe(|| {
                    let _ = TypedForm::<SignUp>::of(context);
                }))
                .expect_err("no form is provided");
                *message.borrow_mut() = *panic.downcast().expect("a formatted message");
                SizedBox::new().into()
            })
            .into()
        }
    });
    let message = message.borrow();
    assert!(message.contains("SignUp"), "{message}");
    assert!(message.contains("form.provide(child)"), "{message}");
}

#[test]
fn a_screen_reader_hears_the_name_and_the_error_of_a_control() {
    let form = TypedForm::<SignUp>::default();
    let page = {
        let form = form.clone();
        move || -> Widget {
            let name = field::Root::text("Name", &form.name).description("As in your passport");
            // `bind` works before `child` too.
            let terms = field::Root::new().label("Terms").bind(&form.terms);
            Column::new([
                Widget::from(name.required(true)),
                terms.child(Checkbox::new(false)).into(),
                TextField::bind(&form.age).into(),
            ])
            .into()
        }
    };
    let app = Application::new(move |_| Directionality::new(TextDirection::Ltr, page()).into());
    let mut runtime = app.expect("application").into_runtime();
    let mut nodes = || {
        let view = Constraints::tight(Size::new(400., 600.));
        runtime.run_frame(view).expect("frame");
        let nodes = runtime.tree().semantics().iter();
        let nodes = nodes.map(|(_, node)| {
            let text = |text: &Option<String>| text.clone().unwrap_or_default();
            (
                node.role,
                text(&node.label),
                text(&node.description),
                node.state.is_invalid(),
                node.state.live_region,
            )
        });
        nodes.collect::<Vec<_>>()
    };
    let node = |role, label: &str, hint: &str, invalid, live| {
        (role, label.to_owned(), hint.to_owned(), invalid, live)
    };
    let passport = "As in your passport";
    assert_eq!(
        nodes(),
        [
            node(Role::TextField, "Name", passport, false, false),
            node(Role::Checkbox, "Terms", "", false, false),
            node(Role::TextField, "", "", false, false),
        ]
    );
    form.validate();
    let error = format!("{passport}. Missing");
    let mut found = nodes();
    found.sort_by_key(|node| node.4);
    assert_eq!(
        found,
        [
            node(Role::TextField, "Name", &error, true, false),
            node(Role::Checkbox, "Terms", "Missing", true, false),
            node(Role::TextField, "", "TooYoung", true, false),
            node(Role::GenericContainer, "Missing", "", false, true),
            node(Role::GenericContainer, "Missing", "", false, true),
        ]
    );
}

#[test]
fn an_answer_for_other_data_leaves_the_form_alone() {
    let (form, server) = (TypedForm::new(valid()), Server::default());
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    let (saved, done) = sink();
    let send = |form: &TypedForm<SignUp>| {
        let (server, done) = (server.clone(), done.clone());
        form.send(
            move |values: SignUp| {
                let answer = server.ask(values.name.clone());
                async move {
                    let failed = |problem| SignUpErrors {
                        name: Some(problem),
                        ..Default::default()
                    };
                    answer.await.map(|()| values.name).map_err(failed)
                }
            },
            done,
        );
    };
    let other = || SignUp {
        name: "Eve".into(),
        ..valid()
    };

    form.name.set("Bob".into());
    send(&form);
    form.reset_to(other());
    assert!(!form.is_submitting(), "other data can be sent at once");
    send(&form);
    server.answer("Bob", Ok(()));
    app.until(|| !saved.borrow().is_empty());
    assert_eq!(*saved.borrow(), ["Bob"]);
    assert!(form.is_submitting(), "the request about Eve");
    assert!(!form.is_dirty());
    server.answer("Eve", Ok(()));
    app.until(|| !form.is_submitting());

    form.name.set("Bob".into());
    send(&form);
    form.reset_to(other());
    server.answer("Bob", Err(Problem::Taken));
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        app.frames();
    }
    assert_eq!(form.errors(), SignUpErrors::default());
    assert!(!form.name.focus_node().has_focus());

    // An answer about this data does not take the focus from an edit.
    send(&form);
    form.age.focus_node().request_focus();
    app.frames();
    form.age.set(40);
    server.answer("Eve", Err(Problem::Taken));
    app.until(|| !form.is_submitting());
    assert_eq!(form.name.error(), Some(Problem::Taken));
    app.frames();
    assert!(form.age.focus_node().has_focus());
}

#[test]
fn a_value_that_is_tidied_up_while_typing_keeps_the_caret() {
    let form = TypedForm::new(valid());
    let text = form.name.text();
    let mut app = App::new({
        let form = form.clone();
        move || {
            let name = form.name.clone();
            TextField::bind(&form.name)
                .on_changed(move |text| name.set(text.to_uppercase()))
                .into()
        }
    });
    form.name.focus_node().request_focus();
    app.frames();

    text.set_selection(TextSelection::collapsed(1));
    app.type_text("x");
    app.type_text("y");
    assert_eq!(text.text(), "AXYDA");
    assert_eq!(text.selection(), TextSelection::collapsed(3));
    assert_eq!(form.name.get(), "AXYDA");

    form.name.set("AXYD".into());
    assert_eq!(text.selection(), TextSelection::collapsed(3), "cut short");
    form.name.set("(AXYD".into());
    assert_eq!(
        text.selection(),
        TextSelection::collapsed(4),
        "a mark before"
    );

    // An input method underlines the word until it is chosen.
    let mut composed = TextEditingValue::new("ni").with_selection(TextSelection::collapsed(2));
    composed.composing = Some(TextRange::new(0, 2));
    text.set_value(composed);
    form.name.set("NI".into());
    assert_eq!(
        (text.text(), form.name.get()),
        ("ni".into(), "NI".into()),
        "the word is not ready"
    );
    text.clear_composing();
    assert_eq!(text.text(), "NI");
}

#[test]
fn an_error_of_an_asynchronous_check_can_wait_for_the_submission() {
    let form = TypedForm::new(valid()).show_errors(ShowErrors::OnSubmit);
    let server = Server::default();
    form.name.check_async({
        let server = server.clone();
        move |name| server.ask(name)
    });
    let mut app = App::new({
        let form = form.clone();
        move || page(&form)
    });
    form.name.set("Bob".into());
    app.until(|| !server.asked().is_empty());
    server.answer("Bob", Err(Problem::Taken));
    app.until(|| !form.is_valid());
    assert_eq!(form.name.error(), None);
    form.validate();
    assert_eq!(form.name.error(), Some(Problem::Taken));
}

#[test]
fn focus_goes_to_the_first_error_that_can_take_it() {
    let form = TypedForm::<SignUp>::default();
    let mut app = App::new({
        let form = form.clone();
        move || {
            Column::new([
                Widget::from(field::Root::text("Name", &form.name).disabled(true)),
                field::Root::text("Age", &form.age).into(),
            ])
            .into()
        }
    });
    assert!(!form.validate());
    app.frames();
    assert!(form.age.focus_node().has_focus());
}

#[derive(Clone, Debug, PartialEq)]
struct NotADecimal;

impl From<std::num::ParseFloatError> for NotADecimal {
    fn from(_: std::num::ParseFloatError) -> Self {
        Self
    }
}

fn price(price: &f64) -> Result<(), NotADecimal> {
    if *price < 0.0 {
        Err(NotADecimal)
    } else {
        Ok(())
    }
}

/// Its fields are called like what the derive or a check uses.
#[derive(TypedForm, Clone, Debug, Default, PartialEq)]
#[form(error = NotADecimal, check = errors)]
struct Offer {
    #[form(check = price)]
    price: f64,
    #[form(check = price)]
    field: f64,
}

fn errors(offer: &Offer, errors: &mut OfferErrors) {
    if offer.field > offer.price {
        errors.field = Some(NotADecimal);
    }
}

#[test]
fn a_decimal_is_a_finite_number() {
    let form = TypedForm::<Offer>::default();
    let text = form.price.text();
    for wrong in ["nan", "inf", "-infinity", "1e999", "1,5", ""] {
        text.set_text(wrong);
        assert_eq!(form.errors().price, Some(NotADecimal), "{wrong}");
    }
    text.set_text(" 1.5 ");
    assert_eq!((form.price.get(), form.is_valid()), (1.5, true));
    form.field.set(2.0);
    assert!(!form.is_valid());
}

#[test]
fn a_field_can_change_what_it_holds() {
    let (form, runs) = (TypedForm::new(valid()), Rc::new(Cell::new(0)));
    let effect = Effect::new({
        let (form, runs) = (form.clone(), runs.clone());
        move || {
            runs.set(runs.get() + 1);
            form.name.update(|name| name.push('!'));
            assert!(form.name.get_untracked().ends_with('!'));
        }
    });
    let mut app = App::new(move || {
        effect.mount();
        SizedBox::new().into()
    });
    form.name.set("Bob".into());
    app.frames();
    assert_eq!((runs.get(), form.name.get()), (1, "Bob".into()));
}

#[test]
fn a_callback_of_the_form_can_collect_what_it_reads() {
    let form = TypedForm::new(valid());
    let (reads, read) = sink();
    form.submit(move |_| {
        // As state that saves itself does to follow its signals.
        let read = read.clone();
        let _guard = incular::core::reactivity::TrackingGuard::enter(move |_| read(()));
        Signal::new(1).get();
    });
    assert_eq!(reads.borrow().len(), 1);
}
