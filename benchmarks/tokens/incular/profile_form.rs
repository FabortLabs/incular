use incular::material_prelude::*;
use std::rc::Rc;

const COUNTRIES: [&str; 5] = ["Brazil", "Germany", "India", "Japan", "United States"];

#[derive(Clone, Default)]
pub struct Profile {
    pub name: String,
    pub email: String,
    pub bio: String,
    pub country: Option<String>,
    pub newsletter: bool,
}

struct Fields {
    name: TextEditingController,
    email: TextEditingController,
    bio: TextEditingController,
    country: Signal<Option<String>>,
    newsletter: Signal<bool>,
    submitted: Signal<bool>,
}

pub fn profile_form(initial: Profile, on_save: impl Fn(Profile) + 'static) -> Widget {
    let on_save = Rc::new(on_save);
    local(
        move || Fields {
            name: TextEditingController::with_text(&initial.name),
            email: TextEditingController::with_text(&initial.email),
            bio: TextEditingController::with_text(&initial.bio),
            country: Signal::new(initial.country.clone()),
            newsletter: Signal::new(initial.newsletter),
            submitted: Signal::new(false),
        },
        move |fields, _cx| {
            let profile = Profile {
                name: fields.name.text(),
                email: fields.email.text(),
                bio: fields.bio.text(),
                country: fields.country.get(),
                newsletter: fields.newsletter.get(),
            };
            let filled = !profile.name.is_empty() && !profile.email.is_empty();
            let name_error = profile.name.trim().is_empty().then_some("Enter your name");
            let email_error = (!profile.email.contains('@')).then_some("Enter a valid email");
            let country_error = profile.country.is_none().then_some("Choose a country");
            let valid = name_error.or(email_error).or(country_error).is_none();
            let submitted = fields.submitted.get();
            let shown = |error: Option<&'static str>| error.filter(|_| submitted);

            let country = DropdownButtonFormField::new(
                COUNTRIES.map(|country| DropdownMenuItem::label(country).value(country.to_owned())),
            )
            .decoration(InputDecoration::new().label_text("Country"))
            .maybe_value(profile.country.clone())
            .maybe_error_text(shown(country_error))
            .on_changed(fields.country.setter());
            let (on_save, submit) = (on_save.clone(), fields.submitted.set_to(true));

            Scaffold::new(
                SingleChildScrollView::new(
                    Column::new(widgets![
                        text_field(&fields.name, "Name", shown(name_error)),
                        text_field(&fields.email, "Email", shown(email_error))
                            .keyboard_type(TextInputType::EmailAddress),
                        text_field(&fields.bio, "Bio", None).max_lines(4),
                        country,
                        CheckboxListTile::new(profile.newsletter, "Send me the newsletter")
                            .on_changed(fields.newsletter.setter()),
                        FilledButton::new("Save")
                            .enabled(filled)
                            .on_pressed(move || {
                                submit();
                                if valid {
                                    on_save(profile.clone());
                                }
                            }),
                    ])
                    .cross_stretch()
                    .spacing(16.0),
                )
                .padding(EdgeInsets::all(24.0)),
            )
            .app_bar(AppBar::new("Edit profile"))
        },
    )
}

fn text_field(controller: &TextEditingController, label: &str, error: Option<&str>) -> TextField {
    TextField::new(controller.clone())
        .input_decoration(InputDecoration::new().label_text(label).maybe_error(error))
}
