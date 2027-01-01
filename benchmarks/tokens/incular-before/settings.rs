use incular::material_prelude::*;
use incular::prelude::*;

#[derive(Clone)]
pub struct SettingsState {
    theme_mode: Signal<ThemeMode>,
    text_scale: Signal<f32>,
    push: Signal<bool>,
    sounds: Signal<bool>,
    confirming: Signal<bool>,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            theme_mode: Signal::new(ThemeMode::System),
            text_scale: Signal::new(1.0),
            push: Signal::new(true),
            sounds: Signal::new(false),
            confirming: Signal::new(false),
        }
    }
}

pub fn settings(
    state: &SettingsState,
    on_open_privacy: impl Fn() + Clone + 'static,
    on_open_licenses: impl Fn() + Clone + 'static,
    on_sign_out: impl Fn() + Clone + 'static,
) -> Widget {
    let state = state.clone();
    Builder::new(move |cx| {
        let theme = Theme::of(cx).unwrap_or_default();
        let theme_mode = state.theme_mode.clone();
        let text_scale = state.text_scale.clone();
        let push = state.push.clone();
        let sounds = state.sounds.clone();
        let confirming = state.confirming.clone();

        let body = ListView::new([
            section_title("Appearance", &theme),
            ListTile::new(Text::new("Theme"))
                .trailing(
                    DropdownButton::new([
                        DropdownMenuItem::label("System").value(ThemeMode::System),
                        DropdownMenuItem::label("Light").value(ThemeMode::Light),
                        DropdownMenuItem::label("Dark").value(ThemeMode::Dark),
                    ])
                    .value(theme_mode.get())
                    .on_changed(move |mode| {
                        if let Some(mode) = mode {
                            theme_mode.set(mode);
                        }
                    }),
                )
                .into(),
            ListTile::new(Text::new("Text size"))
                .subtitle(
                    Slider::new(text_scale.get())
                        .range(0.8, 1.4)
                        .divisions(Some(6))
                        .label(format!("{:.0}%", text_scale.get() * 100.0))
                        .on_changed(move |value| {
                            text_scale.set(value);
                        }),
                )
                .into(),
            Divider::new().into(),
            section_title("Notifications", &theme),
            SwitchListTile::new(push.get(), Text::new("Push notifications"))
                .subtitle(Text::new("Messages and mentions"))
                .on_changed(move |value| {
                    push.set(value);
                })
                .into(),
            SwitchListTile::new(sounds.get(), Text::new("Sounds"))
                .enabled(state.push.get())
                .on_changed(move |value| {
                    sounds.set(value);
                })
                .into(),
            Divider::new().into(),
            section_title("Account", &theme),
            ListTile::new(Text::new("Privacy"))
                .leading(Icons::PRIVACY_TIP_OUTLINED)
                .trailing(Icons::CHEVRON_RIGHT)
                .on_tap(on_open_privacy.clone())
                .into(),
            ListTile::new(Text::new("Licenses"))
                .leading(Icons::DESCRIPTION_OUTLINED)
                .trailing(Icons::CHEVRON_RIGHT)
                .on_tap(on_open_licenses.clone())
                .into(),
            ListTile::new(Text::new("Sign out"))
                .leading(Icons::LOGOUT)
                .on_tap(move || {
                    confirming.set(true);
                })
                .into(),
        ]);

        let page = Scaffold::new(body).app_bar(AppBar::new(Text::new("Settings")));
        let mut layers: Vec<Widget> = vec![page.into()];
        if state.confirming.get() {
            layers.push(sign_out_dialog(&state.confirming, on_sign_out.clone()));
        }
        Stack::new(layers).into()
    })
    .into()
}

fn section_title(title: &str, theme: &ThemeData) -> Widget {
    let core = theme.core();
    Padding::new(
        EdgeInsets::only(16.0, 24.0, 16.0, 8.0),
        Text::new(title).style(
            core.text_theme
                .title_small
                .clone()
                .color(core.color_scheme.primary),
        ),
    )
    .into()
}

fn sign_out_dialog(open: &Signal<bool>, on_sign_out: impl Fn() + 'static) -> Widget {
    let (dismiss, cancel, confirm) = (open.clone(), open.clone(), open.clone());
    Stack::new([
        Widget::from(
            ModalBarrierWidget::new()
                .color(Color::rgba(0, 0, 0, 138))
                .on_dismiss(move || {
                    dismiss.set(false);
                }),
        ),
        Center::new(
            AlertDialog::new()
                .title_text("Sign out?")
                .content(Text::new("You will need your password to sign in again."))
                .action(TextButton::new("Cancel").on_pressed(move || {
                    cancel.set(false);
                }))
                .action(FilledButton::new("Sign out").on_pressed(move || {
                    confirm.set(false);
                    on_sign_out();
                })),
        )
        .into(),
    ])
    .into()
}
