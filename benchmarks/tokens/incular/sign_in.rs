use incular::material_prelude::*;
use incular::reactive::{Action, ActionError, ActionState};

pub type SignInRequest = Action<(String, String), (), String>;

#[derive(Clone)]
struct SignInState {
    email: TextEditingController,
    password: TextEditingController,
    email_error: Signal<Option<&'static str>>,
    obscured: Signal<bool>,
}

impl SignInState {
    fn new() -> Self {
        Self {
            email: TextEditingController::new(),
            password: TextEditingController::new(),
            email_error: Signal::new(None),
            obscured: Signal::new(true),
        }
    }

    fn submit(&self, request: &SignInRequest) {
        let email = self.email.text().trim().to_owned();
        if !email.contains('@') {
            self.email_error.set(Some("Enter a valid email address"));
            return;
        }
        self.email_error.set(None);
        let _ = request.dispatch((email, self.password.text()));
    }
}

pub fn sign_in(request: SignInRequest, on_forgot_password: impl Fn() + Clone + 'static) -> Widget {
    local(SignInState::new, move |state, cx| {
        let theme = ThemeData::of(cx);
        let loading = request.state().is_loading();
        let error = match request.state() {
            ActionState::Error(ActionError::Operation(message)) => Some(message),
            _ => None,
        };
        let obscured = state.obscured.get();
        let submit = {
            let (state, request) = (state.clone(), request.clone());
            move || state.submit(&request)
        };
        let on_enter = submit.clone();

        Scaffold::new(
            SingleChildScrollView::new(
                Column::new(widgets![
                    Text::new("Welcome back").style(theme.text_theme().headline_medium.clone()),
                    TextField::new(state.email.clone())
                        .enabled(!loading)
                        .keyboard_type(TextInputType::EmailAddress)
                        .text_input_action(TextInputAction::Next)
                        .input_decoration(
                            InputDecoration::new()
                                .label("Email")
                                .border(OutlineInputBorder::new().into())
                                .maybe_error(state.email_error.get())
                        ),
                    TextField::new(state.password.clone())
                        .enabled(!loading)
                        .obscure_text(obscured)
                        .on_submit(move |_| on_enter())
                        .input_decoration(
                            InputDecoration::new()
                                .label("Password")
                                .border(OutlineInputBorder::new().into())
                                .suffix_icon(
                                    IconButton::new(if obscured {
                                        Icons::VISIBILITY
                                    } else {
                                        Icons::VISIBILITY_OFF
                                    })
                                    .tooltip(if obscured {
                                        "Show password"
                                    } else {
                                        "Hide password"
                                    })
                                    .on_pressed(state.obscured.set_to(!obscured)),
                                ),
                        ),
                    ..error.map(|error| Text::new(error).color(theme.color_scheme().error)),
                    FilledButton::with_child(if loading {
                        Widget::from(
                            CircularProgressIndicator::new()
                                .size(20.0)
                                .stroke_width(2.0),
                        )
                    } else {
                        Text::new("Sign in").into()
                    })
                    .enabled(!loading)
                    .on_pressed(submit),
                    TextButton::new("Forgot password?")
                        .on_pressed(on_forgot_password.clone())
                        .aligned(Alignment::CENTER_RIGHT),
                ])
                .main_min()
                .cross_stretch()
                .spacing(16.0)
                .constrained(Constraints::at_most(400.0, f32::INFINITY)),
            )
            .padding(EdgeInsets::all(24.0))
            .centered(),
        )
    })
}
