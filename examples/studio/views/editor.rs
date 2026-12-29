//! The tabs and the code editor.

use super::super::{
    commands::StudioCommand,
    highlight::{HighlightedText, Language},
    icons,
    state::DocumentTab,
};
use super::components::View;
use incular::prelude::*;
use incular::text::TextPainter;
use incular::widgets::{EditableText, ExcludeSemantics, IntrinsicWidth, RichParagraph};

/// The space over the first line of code.
const TOP: f32 = 8.0;

#[must_use]
pub fn build(view: &View) -> Widget {
    let content = match view.state.active_document() {
        Some(document) => Column::new([
            breadcrumbs(view, &document),
            Expanded::new(code(view, &document)).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .into(),
        None => empty(view),
    };
    Container::new()
        .color(view.theme.background)
        .child(
            Column::new([tab_bar(view), Expanded::new(content).into()])
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .into()
}

fn tab_bar(view: &View) -> Widget {
    let state = &view.state;
    let documents = state.documents.get();
    let active = state.active_tab.get();
    let mut tabs: Vec<Widget> = documents
        .iter()
        .enumerate()
        .map(|(index, document)| tab(view, index, document, index == active))
        .collect();
    let new_file = state.clone();
    tabs.push(
        Padding::symmetric(
            6.0,
            0.0,
            view.icon_button(icons::PLUS, view.strings.new_file, false, move || {
                new_file.run(StudioCommand::NewFile);
            }),
        )
        .into(),
    );
    let tabs = Row::new(tabs).main_axis_size(MainAxisSize::Min);
    Container::new()
        .height(38.0)
        .color(view.theme.surface)
        .child(Align::new(
            AlignmentDirectional::CENTER_START,
            SingleChildScrollView::new(tabs).scroll_direction(Axis::Horizontal),
        ))
        .into()
}

fn tab(view: &View, index: usize, document: &DocumentTab, active: bool) -> Widget {
    let theme = &view.theme;
    let ink = if active {
        theme.text_primary
    } else {
        theme.text_muted
    };
    let title = Row::new([
        view.file_icon(&document.path, 15.0),
        view.text(&document.title, ink).into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(7.0);
    let select = view.state.clone();
    let title = view.row(title, false, 28.0, move || {
        select.active_tab.set(index);
        select.settings_open.set(false);
    });

    let close = view.state.clone();
    let (icon, label) = if document.is_dirty.get() {
        (icons::CIRCLE, "Unsaved changes, close")
    } else {
        (icons::CLOSE, view.strings.close_tab)
    };
    let close = view.sized_icon_button(icon, 13.0, 20.0, label, false, move || {
        close.close_tab(index);
    });

    let (fill, accent) = if active {
        (theme.background, theme.accent)
    } else {
        (theme.surface, theme.surface)
    };
    let body = Container::new()
        .height(36.0)
        .padding(EdgeInsets::symmetric(6.0, 0.0))
        .child(
            Row::new([title, close])
                .main_axis_size(MainAxisSize::Min)
                .spacing(2.0),
        );
    let marked = Column::new([
        Widget::from(Container::new().height(2.0).color(accent)),
        body.into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Stretch);
    IntrinsicWidth::new(Container::new().color(fill).child(marked)).into()
}

fn breadcrumbs(view: &View, document: &DocumentTab) -> Widget {
    let theme = &view.theme;
    let mut items: Vec<Widget> = vec![view.small("incular-studio", theme.text_muted).into()];
    for part in document.path.split('/') {
        items.push(icons::icon(icons::CHEVRON_RIGHT, 12.0, theme.text_muted));
        items.push(view.small(part, theme.text_muted).into());
    }
    Container::new()
        .height(28.0)
        .padding(EdgeInsets::symmetric(16.0, 0.0))
        .child(Row::new(items).spacing(4.0))
        .into()
}

fn code(view: &View, document: &DocumentTab) -> Widget {
    let state = &view.state;
    let theme = &view.theme;
    let font_size = state.font_size.get();
    let line_height = state.line_height();
    let wrap = state.word_wrap.get();
    let style = view
        .code_style(font_size, theme.text_primary)
        .line_height_multiplier(line_height / font_size);

    let edited = document.clone();
    let moved = document.clone();
    let settings = state.clone();
    let editor: Widget = EditableText::with_controller(HighlightedText {
        controller: document.controller.clone(),
        colors: theme.syntax,
        language: Language::of(&document.path),
    })
    .multiline(true)
    .paragraph_layout(true)
    .focus_node(document.focus_node.clone())
    .style(style.clone())
    .text_direction(TextDirection::Ltr)
    .cursor_color(theme.accent)
    .cursor_width(2.0)
    .selection_color(theme.selection)
    .on_changed(move |_| {
        edited.is_dirty.set(!settings.auto_save.get());
        edited.sync_caret();
    })
    .on_selection_changed(move |_, _| moved.sync_caret())
    .into();

    // Without wrapping, the editor is as wide as its longest line and scrolls
    // sideways, so a line of code is always one numbered row.
    let text = document.controller.text();
    let lines = text.split('\n').count();
    let longest = text.lines().map(|line| line.chars().count()).max();
    let digit = digit_width(&style);
    let width = (longest.unwrap_or(0) + 4) as f32 * digit;
    let editor: Widget = if wrap {
        Padding::symmetric(16.0, 0.0, editor).into()
    } else {
        LayoutBuilder::new(move |_, constraints| {
            SingleChildScrollView::new(
                SizedBox::new()
                    .width(width.max(constraints.max_width()))
                    .child(editor.clone()),
            )
            .scroll_direction(Axis::Horizontal)
            .into()
        })
        .into()
    };
    let digits = lines.to_string().len().max(3) as f32;
    let row = if wrap {
        // Wrapped lines take several rows, so numbers beside them would lie.
        editor
    } else {
        Row::new([
            Widget::from(
                SizedBox::new()
                    .width(digits.mul_add(digit, 40.0))
                    .child(line_numbers(view, document, style, lines)),
            ),
            Expanded::new(editor).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into()
    };
    let highlight = (!wrap).then(|| current_line(view, document, line_height));
    let layers =
        highlight
            .into_iter()
            .chain([Padding::new(EdgeInsets::only(0.0, TOP, 0.0, 48.0), row).into()]);
    SingleChildScrollView::new(Directionality::new(TextDirection::Ltr, Stack::new(layers)))
        .controller(document.scroll.clone())
        .into()
}

/// The numbers beside the code, with the caret's line brighter.
fn line_numbers(view: &View, document: &DocumentTab, style: TextStyle, lines: usize) -> Widget {
    let caret = document.caret.clone();
    let theme = view.theme.clone();
    Builder::new(move |_| {
        let (current, _) = caret.get();
        let numbers = |range: std::ops::RangeInclusive<usize>, color| {
            let text = range.map(|line| format!("{line}\n")).collect::<String>();
            TextSpan::new(text).style(TextStyle::new().color(color))
        };
        let muted = theme.text_muted;
        let span = TextSpan::empty().style(style.clone()).children([
            numbers(1..=current - 1, muted),
            numbers(current..=current, theme.text_primary),
            numbers(current + 1..=lines, muted),
        ]);
        Padding::new(
            EdgeInsets::only(0.0, 0.0, 24.0, 0.0),
            ExcludeSemantics::new(RichParagraph::new(
                RichText::new(span).text_align(TextAlign::Right),
            )),
        )
        .into()
    })
    .into()
}

fn current_line(view: &View, document: &DocumentTab, line_height: f32) -> Widget {
    let caret = document.caret.clone();
    let color = view.theme.line_highlight;
    Positioned::fill(Builder::new(move |_| {
        let (line, _) = caret.get();
        Align::new(
            Alignment::TOP_LEFT,
            Padding::new(
                EdgeInsets::only(0.0, (line as f32 - 1.0).mul_add(line_height, TOP), 0.0, 0.0),
                Container::new()
                    .height(line_height)
                    .width(f32::INFINITY)
                    .color(color),
            ),
        )
        .into()
    }))
    .into()
}

/// The advance of one character of the editor's fixed-width font.
fn digit_width(style: &TextStyle) -> f32 {
    let mut painter = TextPainter::new();
    painter.set_text(Some(TextSpan::new("0").style(style.clone())));
    painter.set_text_direction(Some(TextDirection::Ltr));
    painter
        .layout(0.0, f32::INFINITY)
        .and_then(|()| painter.width())
        .unwrap_or(8.0)
}

fn empty(view: &View) -> Widget {
    let theme = &view.theme;
    let hint = |command: StudioCommand| {
        Widget::from(
            Row::new([
                Widget::from(Expanded::new(view.text(command.title(), theme.text_muted))),
                view.text(command.shortcut_label(), theme.text_secondary)
                    .into(),
            ])
            .spacing(16.0),
        )
    };
    let hints = [
        StudioCommand::CommandPalette,
        StudioCommand::NewFile,
        StudioCommand::FindInWorkspace,
    ]
    .map(hint);
    Center::new(
        SizedBox::new().width(300.0).child(
            Column::new(hints)
                .main_axis_size(MainAxisSize::Min)
                .spacing(12.0),
        ),
    )
    .into()
}
