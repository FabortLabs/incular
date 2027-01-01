use incular::material_prelude::*;

pub fn settings(
    on_open_privacy: impl Fn() + Clone + 'static,
    on_open_licenses: impl Fn() + Clone + 'static,
    on_sign_out: impl Fn() + Clone + 'static,
) -> Widget {
    local(
        || {
            (
                Signal::new(ThemeMode::System),
                Signal::new(1.0_f32),
                Signal::new(true),
                Signal::new(false),
                Signal::new(false),
            )
        },
        move |(theme_mode, text_scale, push, sounds, confirming), cx| {
            let theme = ThemeData::of(cx);
            let body = ListView::new(widgets![
                section_title("Appearance", &theme),
                ListTile::new("Theme").trailing(
                    DropdownButton::new([
                        DropdownMenuItem::label("System").value(ThemeMode::System),
                        DropdownMenuItem::label("Light").value(ThemeMode::Light),
                        DropdownMenuItem::label("Dark").value(ThemeMode::Dark),
                    ])
                    .value(theme_mode.get())
                    .on_selected(theme_mode.setter()),
                ),
                ListTile::new("Text size").subtitle(
                    Slider::new(text_scale.get())
                        .range(0.8, 1.4)
                        .divisions(6)
                        .label(format!("{:.0}%", text_scale.get() * 100.0))
                        .on_changed(text_scale.setter()),
                ),
                Divider::new(),
                section_title("Notifications", &theme),
                SwitchListTile::new(push.get(), "Push notifications")
                    .subtitle("Messages and mentions")
                    .on_changed(push.setter()),
                SwitchListTile::new(sounds.get(), "Sounds")
                    .enabled(push.get())
                    .on_changed(sounds.setter()),
                Divider::new(),
                section_title("Account", &theme),
                ListTile::new("Privacy")
                    .leading(Icons::PRIVACY_TIP_OUTLINED)
                    .trailing(Icons::CHEVRON_RIGHT)
                    .on_tap(on_open_privacy.clone()),
                ListTile::new("Licenses")
                    .leading(Icons::DESCRIPTION_OUTLINED)
                    .trailing(Icons::CHEVRON_RIGHT)
                    .on_tap(on_open_licenses.clone()),
                ListTile::new("Sign out")
                    .leading(Icons::LOGOUT)
                    .on_tap(confirming.set_to(true)),
            ]);
            let (close, on_sign_out) = (confirming.set_to(false), on_sign_out.clone());
            confirming.dialog(
                Scaffold::new(body).app_bar(AppBar::new("Settings")),
                move || sign_out_dialog(close.clone(), on_sign_out.clone()),
            )
        },
    )
}

fn section_title(title: &str, theme: &ThemeData) -> Widget {
    Text::new(title)
        .style(theme.text_theme().title_small.clone())
        .color(theme.color_scheme().primary)
        .padding_only(16.0, 24.0, 16.0, 8.0)
}

fn sign_out_dialog(
    close: impl Fn() + Clone + 'static,
    on_sign_out: impl Fn() + 'static,
) -> AlertDialog {
    AlertDialog::new()
        .title("Sign out?")
        .content("You will need your password to sign in again.")
        .action(TextButton::new("Cancel").on_pressed(close.clone()))
        .action(FilledButton::new("Sign out").on_pressed(move || {
            close();
            on_sign_out();
        }))
}
