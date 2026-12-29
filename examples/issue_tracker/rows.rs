//! The rows of the issue list.

use super::{
    issue_data::{Issue, IssueData, Status},
    look::{AVATAR, PROJECT_WIDTH, Palette, ROW_HEIGHT, ROW_LEADING, ROW_MARGIN, RowMarks},
    look::{initials, text_style},
};
use incular::controls::{Button, ButtonStyle, StateColor};
use incular::prelude::*;
use std::sync::Arc;

/// What every row shares: its text styles, its colors and what a click does.
pub(super) struct RowStyles {
    title: Arc<TextStyle>,
    metadata: Arc<TextStyle>,
    initials: Arc<TextStyle>,
    pub(super) colors: Palette,
    pub(super) compact: bool,
    opened: Signal<bool>,
}

impl RowStyles {
    /// `opened` is set when a row is clicked. A `compact` row, for phones,
    /// leaves out the number and the project.
    pub(super) fn new(colors: Palette, compact: bool, opened: Signal<bool>) -> Self {
        let style = |size, weight, color| Arc::new(text_style(size, weight, color));
        Self {
            title: style(13.0, FontWeight::W500, colors.ink),
            metadata: style(12.0, FontWeight::W400, colors.muted),
            initials: style(9.0, FontWeight::W600, Color::WHITE),
            colors,
            compact,
            opened,
        }
    }

    pub(super) fn row(
        &self,
        issue: Issue<'_>,
        index: usize,
        active: bool,
        selected: &Signal<usize>,
    ) -> Widget {
        let line = |text: &str, style: &Arc<TextStyle>| {
            Text::new(text)
                .shared_style(Arc::clone(style))
                .max_lines(Some(1))
                .soft_wrap(false)
        };
        let title = Expanded::new(line(issue.title, &self.title).overflow(TextOverflow::Ellipsis));
        let avatar = SizedBox::new()
            .width(AVATAR)
            .child(Center::new(line(&initials(issue.owner), &self.initials)));
        let content: Vec<Widget> = if self.compact {
            vec![
                title.into(),
                SizedBox::new().width(12.0).into(),
                avatar.into(),
            ]
        } else {
            let id = SizedBox::new()
                .width(68.0)
                .child(line(issue.id, &self.metadata));
            let project = SizedBox::new()
                .width(PROJECT_WIDTH - 14.0)
                .child(line(issue.project, &self.metadata));
            vec![
                id.into(),
                title.into(),
                SizedBox::new().width(26.0).into(),
                project.into(),
                avatar.into(),
            ]
        };
        let (rest, hover) = if active {
            (self.colors.selected, self.colors.selected)
        } else {
            (self.colors.surface, self.colors.hover)
        };
        // The marks lie over the button's background and under the initials.
        let content = CustomPaint::new(Size::ZERO, DisplayList::default())
            .painter(RowMarks::new(issue, self.compact, self.colors))
            .child(SizedBox::new().height(ROW_HEIGHT).child(Padding::new(
                EdgeInsets::only(ROW_LEADING, 0.0, ROW_MARGIN, 1.0),
                Row::new(content),
            )));
        Button::with_child(content)
            .style(ButtonStyle {
                height: Some(ROW_HEIGHT),
                border_radius: Some(0.0),
                padding: Some(EdgeInsets::ZERO),
                background_states: Some(StateColor::new(rest).hovered(hover)),
                border: Some(Border::new(0.0, Color::TRANSPARENT)),
                overlay_color: Some(Color::TRANSPARENT.into()),
                animation_duration: Some(std::time::Duration::ZERO),
                ..ButtonStyle::default()
            })
            .on_click({
                let selected = selected.clone();
                let opened = self.opened.clone();
                move || {
                    selected.set(index);
                    opened.set(true);
                }
            })
            .into()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RowKey {
    index: usize,
    pub(super) selected: bool,
    status: Status,
}

/// The rows of the page, kept as widgets so that a change rebuilds only the
/// rows it touches.
#[derive(Default)]
pub(super) struct InboxRows {
    pub(super) slots: Vec<(RowKey, Widget)>,
    column: Option<Widget>,
}

impl InboxRows {
    pub(super) fn update(
        &mut self,
        page: &[usize],
        data: &IssueData,
        selected: &Signal<usize>,
        selected_index: usize,
        styles: &RowStyles,
    ) -> Option<Widget> {
        let mut changed = page.len() != self.slots.len();
        self.slots.truncate(page.len());
        for (slot, &index) in page.iter().enumerate() {
            let issue = data.get(index);
            let key = RowKey {
                index,
                selected: index == selected_index,
                status: issue.status,
            };
            if self
                .slots
                .get(slot)
                .is_some_and(|(current, _)| *current == key)
            {
                continue;
            }
            changed = true;
            let entry = (key, styles.row(issue, index, key.selected, selected));
            if slot == self.slots.len() {
                self.slots.push(entry);
            } else {
                self.slots[slot] = entry;
            }
        }
        if changed {
            self.column = (!self.slots.is_empty()).then(|| {
                Column::new(self.slots.iter().map(|(_, widget)| widget.clone()))
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .into()
            });
        }
        self.column.clone()
    }
}
