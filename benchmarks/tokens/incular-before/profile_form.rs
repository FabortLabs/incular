use std::rc::Rc;

use incular::material_prelude::{TextInputType, *};
use incular::prelude::*;

const COUNTRIES: [&str; 5] = ["Brazil", "Germany", "India", "Japan", "United States"];

#[derive(Clone, Default)]
pub struct Profile {
    pub name: String,
    pub email: String,
    pub bio: String,
    pub country: Option<String>,
    pub newsletter: bool,
}

#[derive(Clone)]
pub struct ProfileState {
    name: TextEditingController,
    email: TextEditingController,
    bio: TextEditingController,
    country: Signal<Option<String>>,
    newsletter: Signal<bool>,
    submitted: Signal<bool>,
}

impl ProfileState {
    pub fn new(initial: Profile) -> Self {
        Self {
            name: TextEditingController::with_text(initial.name),
            email: TextEditingController::with_text(initial.email),
            bio: TextEditingController::with_text(initial.bio),
            country: Signal::new(initial.country),
            newsletter: Signal::new(initial.newsletter),
            submitted: Signal::new(false),
        }
    }

    fn profile(&self) -> Profile {
        Profile {
            name: self.name.text(),
            email: self.email.text(),
            bio: self.bio.text(),
            country: self.country.get(),
            newsletter: self.newsletter.get(),
        }
    }
}

pub fn profile_form(state: &ProfileState, on_save: impl Fn(Profile) + 'static) -> Widget {
    let state = state.clone();
    let on_save: Rc<dyn Fn(Profile)> = Rc::new(on_save);
    Builder::new(move |_cx| form(&state, on_save.clone())).into()
}

fn form(state: &ProfileState, on_save: Rc<dyn Fn(Profile)>) -> Widget {
    let profile = state.profile();
    let filled = !profile.name.is_empty() && !profile.email.is_empty();
    let name_error = profile.name.trim().is_empty().then_some("Enter your name");
    let email_error = (!profile.email.contains('@')).then_some("Enter a valid email");
    let country_error = profile.country.is_none().then_some("Choose a country");
    let valid = name_error.or(email_error).or(country_error).is_none();
    let submitted = state.submitted.get();
    let shown = |error: Option<&'static str>| error.filter(|_| submitted);

    let selected = state.country.clone();
    let mut country = DropdownButtonFormField::new(
        COUNTRIES.map(|country| DropdownMenuItem::label(country).value(country.to_owned())),
    )
    .decoration(InputDecoration::new().label("Country"))
    .on_changed(move |value| {
        selected.set(value);
    });
    if let Some(value) = profile.country.clone() {
        country = country.value(value);
    }
    if let Some(error) = shown(country_error) {
        country = country.error_text(error);
    }
    let newsletter = state.newsletter.clone();
    let submit = state.submitted.clone();

    let children: Vec<Widget> = vec![
        text_field(&state.name, "Name", shown(name_error)).into(),
        text_field(&state.email, "Email", shown(email_error))
            .keyboard_type(TextInputType::EmailAddress)
            .into(),
        text_field(&state.bio, "Bio", None)
            .max_lines(Some(4))
            .into(),
        country.into(),
        CheckboxListTile::new(profile.newsletter, Text::new("Send me the newsletter"))
            .on_changed(move |value| {
                newsletter.set(value);
            })
            .into(),
        FilledButton::new("Save")
            .enabled(filled)
            .on_click(move || {
                submit.set(true);
                if valid {
                    on_save(profile.clone());
                }
            })
            .into(),
    ];
    Scaffold::new(
        SingleChildScrollView::new(
            Column::new(children)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(16.0),
        )
        .padding(EdgeInsets::all(24.0)),
    )
    .app_bar(AppBar::new(Text::new("Edit profile")))
    .into()
}

fn text_field(controller: &TextEditingController, label: &str, error: Option<&str>) -> TextField {
    let mut decoration = InputDecoration::new().label(label);
    if let Some(error) = error {
        decoration = decoration.error(error);
    }
    TextField::new(controller.clone()).input_decoration(decoration)
}
