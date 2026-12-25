//! The narrow bar that switches between the explorer and the panels.

use super::super::{
    commands::StudioCommand,
    icons,
    state::{BottomTab, StudioState},
};
use super::components::View;
use incular::prelude::*;

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let button = |icon, label: &str, selected, action: fn(&StudioState)| {
        let state = state.clone();
        view.sized_icon_button(icon, 20.0, 36.0, label, selected, move || action(&state))
    };
    let panel = |tab| state.bottom_panel_visible.get() && state.bottom_tab.get() == tab;
    let strings = &view.strings;
    let items = [
        button(
            icons::FILES,
            strings.project_tree,
            state.sidebar_visible.get(),
            |state| state.run(StudioCommand::ToggleSidebar),
        ),
        button(
            icons::SEARCH,
            strings.search,
            panel(BottomTab::Search),
            |state| state.run(StudioCommand::FindInWorkspace),
        ),
        button(
            icons::ALERT,
            strings.problems,
            panel(BottomTab::Problems),
            |state| state.show_panel(BottomTab::Problems),
        ),
        button(
            icons::PALETTE,
            strings.canvas_preview,
            panel(BottomTab::Canvas),
            |state| state.show_panel(BottomTab::Canvas),
        ),
        Spacer::new().into(),
        button(
            icons::SETTINGS,
            strings.settings,
            state.settings_open.get(),
            |state| state.run(StudioCommand::OpenSettings),
        ),
    ];
    Container::new()
        .width(48.0)
        .padding(EdgeInsets::symmetric(0.0, 8.0))
        .color(view.theme.surface)
        .child(Column::new(items).spacing(4.0))
        .into()
}
