//! The command palette: type to filter commands and files, Enter runs the
//! first match.

use super::super::{commands::StudioCommand, icons, project, state::StudioState};
use super::components::View;
use incular::prelude::*;
use incular::widgets::EditableText;

const ROWS: usize = 11;

#[derive(Clone, Copy)]
enum Entry {
    Command(StudioCommand),
    File(&'static str),
}

impl Entry {
    fn open(self, state: &StudioState) {
        match self {
            Self::Command(command) => state.run(command),
            Self::File(path) => {
                state.set_palette_open(false);
                state.open(path);
            }
        }
    }
}

/// The commands, then the files, whose name contains every word of `query`.
fn matches(query: &str) -> Vec<Entry> {
    let query = query.to_lowercase();
    let hit = |name: &str| {
        let name = name.to_lowercase();
        query.split_whitespace().all(|word| name.contains(word))
    };
    let commands = StudioCommand::ALL
        .into_iter()
        .filter(|command| *command != StudioCommand::CommandPalette && hit(command.title()))
        .map(Entry::Command);
    let files = project::files()
        .filter(|(path, _)| !query.is_empty() && hit(path))
        .map(|(path, _)| Entry::File(path));
    commands.chain(files).take(ROWS).collect()
}

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let theme = &view.theme;
    let entries = matches(&state.palette_query.get());
    let first = entries.first().copied();

    let changed = state.clone();
    let submitted = state.clone();
    let input = view.field(
        icons::SEARCH,
        EditableText::new(state.palette_input.clone())
            .placeholder("Search commands and files")
            .focus_node(state.palette_focus.clone())
            .on_changed(move |query| {
                changed.palette_query.set(query.to_owned());
            })
            .on_submit(move |_| {
                if let Some(entry) = first {
                    entry.open(&submitted);
                }
            }),
    );
    let mut rows = vec![input, SizedBox::new().height(6.0).into()];
    if entries.is_empty() {
        rows.push(Padding::all(10.0, view.text(view.strings.no_results, theme.text_muted)).into());
    }
    rows.extend(entries.into_iter().enumerate().map(|(index, entry)| {
        let (icon, title, detail) = match entry {
            Entry::Command(command) => (
                icons::icon(icons::CHEVRON_RIGHT, 15.0, theme.text_muted),
                command.title(),
                command.shortcut_label(),
            ),
            Entry::File(path) => (view.file_icon(path, 15.0), path, "File"),
        };
        let content = Row::new([
            icon,
            Expanded::new(view.text(title, theme.text_primary)).into(),
            view.small(detail, theme.text_muted).into(),
        ])
        .spacing(10.0);
        let state = state.clone();
        view.row(content, index == 0, 32.0, move || entry.open(&state))
    }));

    let panel = Container::new()
        .padding(EdgeInsets::all(8.0))
        .decoration(
            BoxDecoration::new()
                .color(theme.surface)
                .border(Border::new(1.0, theme.border))
                .border_radius(BorderRadius::circular(12.0))
                .box_shadow(vec![BoxShadow::new(
                    Color::rgba(0, 0, 0, 90),
                    Offset::new(0.0, 12.0),
                    32.0,
                    0.0,
                )]),
        )
        .child(
            Column::new(rows)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(2.0),
        );
    let dismiss = state.clone();
    let backdrop = GestureDetector::new(Container::new().color(Color::rgba(0, 0, 0, 90)))
        .on_tap(move || dismiss.set_palette_open(false));
    Stack::new([
        Widget::from(Positioned::fill(backdrop)),
        Align::new(
            Alignment::TOP_CENTER,
            Padding::new(
                EdgeInsets::only(16.0, 56.0, 16.0, 16.0),
                ConstrainedBox::new(Constraints::new(0.0, 560.0, 0.0, f32::INFINITY), panel),
            ),
        )
        .into(),
    ])
    .into()
}
