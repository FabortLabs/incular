//! The settings page: one row per setting, applied as soon as it changes.

use super::super::{icons, localization::StudioLocale, state::StudioState, theme::ThemeMode};
use super::components::View;
use incular::prelude::*;

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let theme = &view.theme;
    let strings = &view.strings;
    let close = state.clone();
    let header = Row::new([
        Expanded::new(
            view.text(strings.settings, theme.text_primary).style(
                TextStyle::new()
                    .font_size(22.0)
                    .font_weight(FontWeight::W600)
                    .color(theme.text_primary),
            ),
        )
        .into(),
        view.icon_button(icons::CLOSE, "Close settings", false, move || {
            close.settings_open.set(false);
        }),
    ]);

    let font_size = state.font_size.get();
    let step = |icon, label, by: f32| {
        let state = state.clone();
        view.icon_button(icon, label, false, move || {
            state
                .font_size
                .set((state.font_size.get() + by).clamp(8.0, 32.0));
            state.persist();
        })
    };
    let sizes = Row::new([
        step(icons::MINUS, "Smaller text", -1.0),
        SizedBox::new()
            .width(48.0)
            .child(Center::new(
                view.text(format!("{font_size:.0} px"), theme.text_primary),
            ))
            .into(),
        step(icons::PLUS, "Larger text", 1.0),
    ])
    .main_axis_size(MainAxisSize::Min);

    let on_off = |signal: fn(&StudioState) -> &Signal<bool>| {
        options(view, [("On", true), ("Off", false)], signal)
    };
    let rows: [(&str, &str, Widget); 6] = [
        (
            strings.theme,
            "Colors of the editor and the panes",
            options(
                view,
                [ThemeMode::Dark, ThemeMode::Light, ThemeMode::HighContrast]
                    .map(|mode| (mode.name(), mode)),
                |state| &state.theme_mode,
            ),
        ),
        (
            strings.language,
            "Arabic also mirrors the layout",
            options(
                view,
                [
                    ("English", StudioLocale::English),
                    ("العربية", StudioLocale::Arabic),
                    ("हिन्दी", StudioLocale::Hindi),
                    ("日本語", StudioLocale::Japanese),
                ],
                |state| &state.locale,
            ),
        ),
        (strings.font_size, "Text size in the editor", sizes.into()),
        (
            strings.tab_size,
            "Columns between tab stops",
            options(view, [("2", 2), ("4", 4), ("8", 8)], |state| {
                &state.tab_size
            }),
        ),
        (
            strings.word_wrap,
            "Break long lines at the edge of the editor",
            on_off(|state| &state.word_wrap),
        ),
        (
            strings.auto_save,
            "Keep edits without asking",
            on_off(|state| &state.auto_save),
        ),
    ];

    let mut content = vec![header.into(), SizedBox::new().height(16.0).into()];
    for (label, description, control) in rows {
        content.push(view.line(Axis::Horizontal));
        content.push(setting(view, label, description, control));
    }
    let reset = state.clone();
    content.push(view.line(Axis::Horizontal));
    content.push(SizedBox::new().height(20.0).into());
    content.push(
        Align::new(
            AlignmentDirectional::CENTER_START,
            view.button(strings.reset_defaults, move || {
                reset.theme_mode.set(ThemeMode::Dark);
                reset.locale.set(StudioLocale::English);
                reset.font_size.set(13.0);
                reset.tab_size.set(4);
                reset.word_wrap.set(false);
                reset.auto_save.set(true);
                reset.persist();
            }),
        )
        .height_factor(1.0)
        .into(),
    );

    let margin = if view.compact { 16.0 } else { 40.0 };
    let page = Align::new(
        AlignmentDirectional::TOP_START,
        ConstrainedBox::new(
            Constraints::new(0.0, 760.0 + 2.0 * margin, 0.0, f32::INFINITY),
            Padding::symmetric(
                margin,
                28.0,
                Column::new(content)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
            ),
        ),
    )
    .height_factor(1.0);
    Container::new()
        .color(theme.background)
        .child(SingleChildScrollView::new(page))
        .into()
}

fn setting(view: &View, label: &str, description: &str, control: Widget) -> Widget {
    let theme = &view.theme;
    let text = Column::new([
        Widget::from(view.strong(label, theme.text_primary)),
        view.small(description, theme.text_muted).into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .spacing(4.0);
    let content: Widget = if view.compact {
        Column::new([text.into(), control])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(12.0)
            .into()
    } else {
        Row::new([Expanded::new(text).into(), control])
            .spacing(24.0)
            .into()
    };
    Padding::symmetric(0.0, 14.0, content).into()
}

/// Buttons for the values a setting can take, with the current one filled.
fn options<T: Clone + PartialEq + 'static, const N: usize>(
    view: &View,
    values: [(&str, T); N],
    signal: fn(&StudioState) -> &Signal<T>,
) -> Widget {
    let current = signal(&view.state).get();
    let buttons = values.map(|(label, value)| {
        let state = view.state.clone();
        view.choice(label, value == current, move || {
            signal(&state).set(value.clone());
            state.persist();
        })
    });
    Wrap::new(buttons).spacing(6.0).run_spacing(6.0).into()
}
