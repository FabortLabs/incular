use incular::material_prelude::*;
use incular::material_prelude::{TextInputAction, TextInputType};
use incular::prelude::*;
use incular::reactive::{Action, ActionError, ActionState};

pub type SignInRequest = Action<(String, String), (), String>;

#[derive(Clone)]
pub struct SignInState {
    email: TextEditingController,
    password: TextEditingController,
    email_error: Signal<Option<&'static str>>,
    obscured: Signal<bool>,
}

impl Default for SignInState {
    fn default() -> Self {
        Self {
            email: TextEditingController::new(),
            password: TextEditingController::new(),
            email_error: Signal::new(None),
            obscured: Signal::new(true),
        }
    }
}

impl SignInState {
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

pub fn sign_in(
    state: &SignInState,
    request: &SignInRequest,
    on_forgot_password: impl Fn() + Clone + 'static,
) -> Widget {
    let state = state.clone();
    let request = request.clone();
    Builder::new(move |cx| {
        let theme = Theme::of(cx).unwrap_or_default();
        let core = theme.core();
        let status = request.state();
        let loading = status.is_loading();
        let obscured = state.obscured.get();

        let toggle = state.obscured.clone();
        let (enter_state, enter_request) = (state.clone(), request.clone());
        let (click_state, click_request) = (state.clone(), request.clone());

        let mut children: Vec<Widget> = vec![
            Text::new("Welcome back")
                .style(core.text_theme.headline_medium.clone())
                .into(),
            TextField::new(state.email.clone())
                .enabled(!loading)
                .keyboard_type(TextInputType::EmailAddress)
                .text_input_action(TextInputAction::Next)
                .input_decoration(InputDecoration {
                    error_text: state.email_error.get().map(Into::into),
                    ..InputDecoration::new()
                        .label("Email")
                        .border(OutlineInputBorder::new().into())
                })
                .into(),
            TextField::new(state.password.clone())
                .enabled(!loading)
                .obscure_text(obscured)
                .on_submit(move |_| enter_state.submit(&enter_request))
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
                            .on_pressed(move || {
                                toggle.set(!obscured);
                            }),
                        ),
                )
                .into(),
        ];
        if let ActionState::Error(ActionError::Operation(message)) = status {
            children.push(Text::new(message).color(core.color_scheme.error).into());
        }
        children.push(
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
            .on_pressed(move || click_state.submit(&click_request))
            .into(),
        );
        children.push(
            Align::new(
                Alignment::CENTER_RIGHT,
                TextButton::new("Forgot password?").on_pressed(on_forgot_password.clone()),
            )
            .into(),
        );

        Scaffold::new(Center::new(
            SingleChildScrollView::new(ConstrainedBox::new(
                Constraints::at_most(400.0, f32::INFINITY),
                Column::new(children)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .spacing(16.0),
            ))
            .padding(EdgeInsets::all(24.0)),
        ))
        .into()
    })
    .into()
}
