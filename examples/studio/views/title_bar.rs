//! The bar over the panes: the project, the way into the command palette, and
//! the switches for the panes and the look.

use super::super::{
    commands::StudioCommand, icons, localization::StudioLocale, state::StudioState,
};
use super::components::View;
use incular::controls::{Button, ButtonStyle, StateColor};
use incular::prelude::*;

#[must_use]
pub fn build(view: &View) -> Widget {
    let theme = &view.theme;
    let brand = Row::new([
        icons::icon(icons::LAYERS, 18.0, theme.accent),
        view.strong(view.strings.app_title, theme.text_primary)
            .into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(8.0);

    let run = |command: StudioCommand| {
        let state = view.state.clone();
        move || state.run(command)
    };
    let switch = |icon, command: StudioCommand, on: &dyn Fn(&StudioState) -> bool| {
        let label = format!("{} ({})", command.title(), command.shortcut_label());
        view.icon_button(icon, &label, on(&view.state), run(command))
    };
    let locale = {
        let state = view.state.clone();
        let label = format!("Language: {}", view.locale.display_name());
        view.icon_button(icons::GLOBE, &label, false, move || {
            state.locale.set(match state.locale.get() {
                StudioLocale::English => StudioLocale::Arabic,
                StudioLocale::Arabic => StudioLocale::Hindi,
                StudioLocale::Hindi => StudioLocale::Japanese,
                StudioLocale::Japanese => StudioLocale::English,
            });
            state.persist();
        })
    };
    let theme_icon = if theme.is_light() {
        icons::SUN
    } else {
        icons::MOON
    };
    let mut switches = vec![
        locale,
        switch(theme_icon, StudioCommand::ToggleTheme, &|_| false),
    ];
    if !view.compact {
        switches.extend([
            switch(icons::PANEL_LEFT, StudioCommand::ToggleSidebar, &|state| {
                state.sidebar_visible.get()
            }),
            switch(
                icons::PANEL_BOTTOM,
                StudioCommand::ToggleBottomPanel,
                &|state| state.bottom_panel_visible.get(),
            ),
            switch(
                icons::PANEL_RIGHT,
                StudioCommand::ToggleInspector,
                &|state| state.inspector_visible.get(),
            ),
        ]);
    }
    let switches = Row::new(switches)
        .main_axis_size(MainAxisSize::Min)
        .spacing(2.0);

    // The sides share the free space equally, which keeps the palette button
    // in the middle of the window.
    let side = |alignment, child: Widget| Widget::from(Expanded::new(Align::new(alignment, child)));
    let items = if view.compact {
        vec![
            side(AlignmentDirectional::CENTER_START, brand.into()),
            switch(icons::SEARCH, StudioCommand::CommandPalette, &|_| false),
            switches.into(),
        ]
    } else {
        vec![
            side(AlignmentDirectional::CENTER_START, brand.into()),
            palette_button(view, run(StudioCommand::CommandPalette)),
            side(AlignmentDirectional::CENTER_END, switches.into()),
        ]
    };
    Container::new()
        .height(44.0)
        .padding(EdgeInsets::symmetric(12.0, 0.0))
        .color(theme.surface)
        .child(Row::new(items).spacing(8.0))
        .into()
}

fn palette_button(view: &View, on_click: impl Fn() + 'static) -> Widget {
    let theme = &view.theme;
    let content = Row::new([
        icons::icon(icons::SEARCH, 14.0, theme.text_muted),
        Expanded::new(view.text(view.strings.command_palette, theme.text_muted)).into(),
        view.small(
            StudioCommand::CommandPalette.shortcut_label(),
            theme.text_muted,
        )
        .into(),
    ])
    .spacing(8.0);
    let button = Button::with_child(content)
        .style(
            ButtonStyle::new()
                .background_states(StateColor::new(theme.background).hovered(theme.surface_hover))
                .overlay_color(Color::TRANSPARENT)
                .border(Border::new(1.0, theme.border))
                .border_radius(7.0)
                .height(28.0)
                .padding(EdgeInsets::symmetric(10.0, 0.0)),
        )
        .on_click(on_click);
    SizedBox::new()
        .width((view.width * 0.34).min(380.0))
        .child(button)
        .into()
}
