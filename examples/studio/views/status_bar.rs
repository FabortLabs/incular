//! The bar under the panes: the project, the caret and the file format.

use super::super::{
    highlight::Language,
    icons,
    state::{BottomTab, Severity},
};
use super::components::View;
use incular::prelude::*;

#[must_use]
pub fn build(view: &View) -> Widget {
    let state = &view.state;
    let theme = &view.theme;
    let count = |severity| {
        let problems = state.problems.iter();
        problems
            .filter(|problem| problem.severity == severity)
            .count()
    };
    let counter = |icon, severity| {
        Widget::from(
            Row::new([
                icons::icon(icon, 13.0, theme.text_muted),
                view.small(count(severity).to_string(), theme.text_secondary)
                    .into(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(4.0),
        )
    };
    let problems = Row::new([
        counter(icons::ALERT, Severity::Warning),
        counter(icons::INFO, Severity::Info),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(10.0);
    let show = state.clone();
    let mut items = vec![
        icons::icon(icons::GIT_BRANCH, 13.0, theme.text_muted),
        view.small("main", theme.text_secondary).into(),
        view.row(problems, false, 22.0, move || {
            show.show_panel(BottomTab::Problems);
        }),
        Spacer::new().into(),
    ];
    if let Some(document) = state.active_document() {
        items.push(caret(view, document.caret.clone()));
        if !view.compact {
            items.extend(
                [
                    format!("{}: {}", view.strings.tab_size, state.tab_size.get()),
                    "UTF-8".to_owned(),
                    Language::of(&document.path).name().to_owned(),
                ]
                .map(|text| view.small(text, theme.text_secondary).into()),
            );
        }
    }
    items.push(view.small(view.locale.code(), theme.text_secondary).into());
    Container::new()
        .height(26.0)
        .padding(EdgeInsets::symmetric(12.0, 0.0))
        .color(theme.surface)
        .child(Row::new(items).spacing(if view.compact { 6.0 } else { 14.0 }))
        .into()
}

/// The caret position, which rebuilds alone while the caret moves.
fn caret(view: &View, caret: Signal<(usize, usize)>) -> Widget {
    let view = view.clone();
    Builder::new(move |_| {
        let (line, column) = caret.get();
        let strings = &view.strings;
        view.small(
            format!("{} {line}, {} {column}", strings.line, strings.column),
            view.theme.text_secondary,
        )
        .into()
    })
    .into()
}
