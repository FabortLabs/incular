//! The panel under the editor: problems, search, output and the canvas.

use super::super::{
    icons,
    state::{BottomTab, Severity},
};
use super::{components::View, interactive_canvas};
use incular::prelude::*;
use incular::widgets::EditableText;

const ROW_HEIGHT: f32 = 26.0;

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let strings = &view.strings;
    let current = state.bottom_tab.get();
    let tab = |tab, label: String| panel_tab(view, tab, label, tab == current);
    let close = state.clone();
    let tabs = Row::new([
        tab(
            BottomTab::Problems,
            format!("{}  {}", strings.problems, state.problems.len()),
        ),
        tab(BottomTab::Search, strings.search.to_owned()),
        tab(BottomTab::Output, strings.output.to_owned()),
        tab(BottomTab::Canvas, strings.canvas_preview.to_owned()),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(2.0);
    let header = Row::new([
        Expanded::new(Align::new(
            AlignmentDirectional::CENTER_START,
            SingleChildScrollView::new(SizedBox::new().height(36.0).child(tabs))
                .scroll_direction(Axis::Horizontal),
        ))
        .into(),
        view.sized_icon_button(icons::CLOSE, 15.0, 24.0, "Close panel", false, move || {
            close.bottom_panel_visible.set(false);
        }),
    ]);
    let body = match current {
        BottomTab::Problems => problems(view),
        BottomTab::Search => search(view),
        BottomTab::Output => output(view),
        BottomTab::Canvas => interactive_canvas::build(view),
    };
    Container::new()
        .color(view.theme.surface)
        .child(
            Column::new([
                Widget::from(
                    Container::new()
                        .height(36.0)
                        .padding(EdgeInsets::symmetric(8.0, 0.0))
                        .child(header),
                ),
                Expanded::new(body).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .into()
}

fn panel_tab(view: &View, tab: BottomTab, label: String, active: bool) -> Widget {
    let state = view.state.clone();
    let ink = if active {
        view.theme.text_primary
    } else {
        view.theme.text_muted
    };
    view.row(view.small(label, ink), active, 24.0, move || {
        state.bottom_tab.set(tab);
    })
}

fn problems(view: &View) -> Widget {
    let count = view.state.problems.len();
    let view = view.clone();
    ListView::builder(count, move |index| {
        let problem = &view.state.problems[index];
        let (icon, color) = match problem.severity {
            Severity::Warning => (icons::ALERT, view.theme.warning),
            Severity::Info => (icons::INFO, view.theme.info),
        };
        location_row(
            &view,
            icons::icon(icon, 15.0, color),
            view.text(&problem.message, view.theme.text_primary),
            &problem.path,
            problem.line,
        )
    })
    .padding(EdgeInsets::only(8.0, 0.0, 8.0, 8.0))
    .into()
}

/// A row that opens `path` at `line`.
fn location_row(view: &View, icon: Widget, text: Text, path: &str, line: usize) -> Widget {
    let location = view.small(format!("{path}:{line}"), view.theme.text_muted);
    let content = Row::new([
        icon,
        Expanded::new(text).into(),
        if view.compact {
            SizedBox::shrink().into()
        } else {
            location.into()
        },
    ])
    .spacing(10.0);
    let state = view.state.clone();
    let path = path.to_owned();
    view.row(content, false, ROW_HEIGHT, move || {
        state.open_at(&path, line);
    })
}

fn search(view: &View) -> Widget {
    let state = &view.state;
    let results = state.search_results.get();
    let query = state.search_query.get();
    let search = state.clone();
    let input = view.field(
        icons::SEARCH,
        EditableText::new(state.search_input.clone())
            .placeholder(view.strings.search_placeholder)
            .focus_node(state.search_focus.clone())
            .on_changed(move |query| search.search(query)),
    );
    let summary = match (query.is_empty(), results.len()) {
        (true, _) => String::new(),
        (false, 0) => view.strings.no_results.to_owned(),
        (false, count) => format!("{count} lines"),
    };
    let row_view = view.clone();
    let list = ListView::builder(results.len(), move |index| {
        let result = &results[index];
        let theme = &row_view.theme;
        let line = row_view
            .text(&result.preview, theme.text_primary)
            .style(row_view.code_style(12.0, theme.text_primary));
        location_row(
            &row_view,
            row_view.file_icon(&result.path, 15.0),
            line,
            &result.path,
            result.line,
        )
    })
    .padding(EdgeInsets::only(8.0, 4.0, 8.0, 8.0));
    let header = Row::new([
        Widget::from(Flexible::new(ConstrainedBox::new(
            Constraints::new(0.0, 420.0, 0.0, f32::INFINITY),
            input,
        ))),
        view.small(summary, view.theme.text_muted).into(),
    ])
    .spacing(12.0);
    Column::new([
        Widget::from(Padding::symmetric(12.0, 2.0, header)),
        Expanded::new(list).into(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .into()
}

fn output(view: &View) -> Widget {
    let style = view
        .code_style(12.0, view.theme.text_secondary)
        .line_height_multiplier(1.7);
    let log = Text::new(view.state.output.get().join("\n")).style(style);
    SingleChildScrollView::new(Padding::symmetric(
        16.0,
        4.0,
        Align::new(AlignmentDirectional::TOP_START, log).height_factor(1.0),
    ))
    .into()
}
