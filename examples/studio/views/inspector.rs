//! The facts about the open file and an outline of what it declares.

use super::super::{highlight::Language, icons, state::DocumentTab};
use super::components::View;
use incular::prelude::*;

#[must_use]
pub fn build(view: &View) -> Widget {
    let content: Widget = match view.state.active_document() {
        Some(document) => details(view, &document),
        None => Padding::all(14.0, view.text("No file is open", view.theme.text_muted)).into(),
    };
    Container::new()
        .color(view.theme.surface)
        .child(SingleChildScrollView::new(content))
        .into()
}

fn details(view: &View, document: &DocumentTab) -> Widget {
    let text = document.controller.text();
    let property = |label: &str, value: String| {
        Widget::from(Padding::symmetric(
            14.0,
            0.0,
            Row::new([
                Widget::from(Expanded::new(view.small(label, view.theme.text_muted))),
                view.small(value, view.theme.text_primary).into(),
            ]),
        ))
    };
    let title = |text: &str| {
        Widget::from(SizedBox::new().height(36.0).child(Padding::symmetric(
            14.0,
            0.0,
            Row::new([view.section_title(text)]),
        )))
    };
    let saved = if document.is_dirty.get() {
        "Modified"
    } else {
        "Saved"
    };
    let mut rows = vec![
        title(view.strings.inspector),
        property("Language", Language::of(&document.path).name().to_owned()),
        property("Status", saved.to_owned()),
        property("Lines", text.split('\n').count().to_string()),
        property("Size", format!("{:.1} kB", text.len() as f32 / 1000.0)),
        property("Encoding", "UTF-8, LF".to_owned()),
        SizedBox::new().height(4.0).into(),
        view.line(Axis::Horizontal),
        title("Outline"),
    ]
    .into_iter()
    .map(|row| Padding::new(EdgeInsets::only(0.0, 0.0, 0.0, 8.0), row).into())
    .collect::<Vec<Widget>>();
    rows.extend(outline(&text).into_iter().map(|(line, kind, name)| {
        let state = view.state.clone();
        let path = document.path.clone();
        let color = match kind {
            Symbol::Function => view.theme.syntax.function,
            Symbol::Type => view.theme.syntax.type_name,
        };
        let icon = match kind {
            Symbol::Function => icons::BRACES,
            Symbol::Type => icons::LAYERS,
        };
        let content = Row::new([
            icons::icon(icon, 14.0, color),
            Expanded::new(view.text(name, view.theme.text_secondary)).into(),
            view.small(line.to_string(), view.theme.text_muted).into(),
        ])
        .spacing(8.0);
        Padding::symmetric(
            6.0,
            0.0,
            view.row(content, false, 26.0, move || state.open_at(&path, line)),
        )
        .into()
    }));
    Column::new(rows)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .into()
}

#[derive(Clone, Copy)]
enum Symbol {
    Function,
    Type,
}

/// The functions, types and tables a file declares, with their lines.
fn outline(text: &str) -> Vec<(usize, Symbol, String)> {
    const KEYWORDS: [(&str, Symbol); 5] = [
        ("fn ", Symbol::Function),
        ("struct ", Symbol::Type),
        ("enum ", Symbol::Type),
        ("trait ", Symbol::Type),
        ("impl ", Symbol::Type),
    ];
    let symbol = |(index, line): (usize, &str)| {
        if let Some(table) = line.strip_prefix('[') {
            return Some((
                index + 1,
                Symbol::Type,
                table.trim_matches(['[', ']']).to_owned(),
            ));
        }
        let declaration = line.trim_start();
        let declaration = declaration.strip_prefix("pub ").unwrap_or(declaration);
        KEYWORDS.iter().find_map(|(keyword, kind)| {
            let name = declaration.strip_prefix(keyword)?;
            let end = name.find(['(', '{', ';', '<']).unwrap_or(name.len());
            let shown = if *keyword == "impl " {
                format!("impl {}", name[..end].trim())
            } else {
                name[..end].trim().to_owned()
            };
            Some((index + 1, *kind, shown))
        })
    };
    text.lines().enumerate().filter_map(symbol).collect()
}
