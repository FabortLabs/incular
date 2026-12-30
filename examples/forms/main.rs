//! A form derived from a struct: typed errors, a check that asks a server,
//! unsaved changes, and focus on the first error.

use incular::controls_prelude::{Button, Checkbox, TextField, field, form};
use incular::prelude::*;
use incular::reactive::Field;
use std::{fmt, num::ParseIntError, time::Duration};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

#[derive(Clone, Debug, PartialEq)]
enum Problem {
    Missing,
    NotANumber,
    TooYoung,
    TooShort(usize),
    Different,
    Taken,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "This is needed"),
            Self::NotANumber => write!(f, "Enter a whole number"),
            Self::TooYoung => write!(f, "You need to be 13 or older"),
            Self::TooShort(least) => write!(f, "Use at least {least} characters"),
            Self::Different => write!(f, "The passwords differ"),
            Self::Taken => write!(f, "Someone else has this name"),
        }
    }
}

/// What a number field says about text like "12a".
impl From<ParseIntError> for Problem {
    fn from(_: ParseIntError) -> Self {
        Self::NotANumber
    }
}

#[derive(TypedForm, Default)]
#[form(error = Problem, check = passwords_match)]
struct SignUp {
    #[form(check = filled, check_async = name_is_free)]
    name: String,
    /// `None` while the field is empty.
    #[form(check = old_enough)]
    age: Option<u8>,
    #[form(check = |password| long_enough(password, 8))]
    password: String,
    repeated: String,
    #[form(check = |accepted: &bool| accepted.then_some(()).ok_or(Problem::Missing))]
    terms: bool,
}

fn filled(text: &str) -> Result<(), Problem> {
    long_enough(text.trim(), 1).map_err(|_| Problem::Missing)
}

fn old_enough(age: &Option<u8>) -> Result<(), Problem> {
    match age {
        None => Err(Problem::Missing),
        Some(..13) => Err(Problem::TooYoung),
        Some(_) => Ok(()),
    }
}

fn long_enough(text: &str, least: usize) -> Result<(), Problem> {
    if text.chars().count() < least {
        return Err(Problem::TooShort(least));
    }
    Ok(())
}

fn passwords_match(form: &SignUp, errors: &mut SignUpErrors) {
    if form.password != form.repeated {
        errors.repeated = Some(Problem::Different);
    }
}

/// Stands in for a request to a server, which knows only Ada.
async fn name_is_free(name: String) -> Result<(), Problem> {
    incular::runtime::sleep(Duration::from_millis(600)).await;
    if name.eq_ignore_ascii_case("ada") {
        return Err(Problem::Taken);
    }
    Ok(())
}

/// Stands in for the request that creates the account.
async fn create(form: SignUp) -> Result<String, SignUpErrors> {
    incular::runtime::sleep(Duration::from_millis(900)).await;
    Ok(format!("Welcome, {}", form.name))
}

fn main() {
    let sign_up = TypedForm::<SignUp>::default();
    let welcome = Signal::new(String::new());
    let mut options = WindowOptions::new("Forms");
    options.initial_logical_size = Size::new(720.0, 720.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        ui.page(
            "Forms",
            "One struct gives the fields, their checks and their errors.",
            [ui.section(
                "Create an account",
                "The name \"Ada\" is taken. Submit too early to see where the focus goes.",
                account(&ui, &sign_up, &welcome),
            )],
        )
    })
    .expect("valid form application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native form application");
}

fn account(ui: &Ui, sign_up: &TypedForm<SignUp>, welcome: &Signal<String>) -> Widget {
    let submit = {
        let (sign_up, welcome) = (sign_up.clone(), welcome.clone());
        move || {
            let welcome = welcome.clone();
            sign_up.send(create, move |text| {
                welcome.set(text);
            });
        }
    };
    let status = if sign_up.is_submitting() {
        "Creating the account…".to_owned()
    } else if sign_up.name.is_checking() {
        "Asking whether the name is free…".to_owned()
    } else if sign_up.is_dirty() {
        "Not saved yet".to_owned()
    } else {
        welcome.get()
    };
    let fields = ui.stack([
        field::Root::text("Name", &sign_up.name).into(),
        field::Root::text("Age", &sign_up.age).into(),
        password("Password", &sign_up.password),
        password("Password again", &sign_up.repeated),
        field::Root::new()
            .child(
                Checkbox::new(sign_up.terms.get())
                    .label("I accept the house rules")
                    .on_changed(sign_up.terms.setter()),
            )
            .bind(&sign_up.terms)
            .into(),
        Button::new("Create account")
            .on_click(submit.clone())
            .into(),
        ui.muted(status).into(),
    ]);
    // Enter in any field submits too.
    form::Form::new().child(fields).on_submit(submit).into()
}

fn password(label: &str, field: &Field<String, Problem>) -> Widget {
    field::Root::new()
        .label(label)
        .child(TextField::bind(field).obscure_text(true))
        .bind_error(field)
        .into()
}
