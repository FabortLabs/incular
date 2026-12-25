//! The sidebar, the inbox and the detail pane.

use super::{
    Tracker, icons,
    issue_data::{IssueData, Status},
    look::{
        Mark, Palette, initials, mark, person_color, priority_level, project_color, text_style,
    },
    search::Filter,
};
use incular::controls::{
    Button, ButtonStyle, ControlTheme, StateColor, TextArea, TextField, TextFieldStyle,
};
use incular::prelude::*;
use incular::text::TextEditingController;
use incular::widgets::internal::ScrollView;
use std::rc::Rc;

const DETAILS_WIDTH: f32 = 324.0;
const PROJECTS: [&str; 4] = ["Desktop", "Mobile", "Platform", "Design"];

/// What the views of one build read.
pub(super) struct View {
    pub(super) tracker: Rc<Tracker>,
    pub(super) colors: Palette,
    pub(super) width: f32,
    pub(super) compact: bool,
    pub(super) sidebar: bool,
}

/// The page of the list on screen, and the counts around it.
pub(super) struct Inbox {
    pub(super) rows: Option<Widget>,
    pub(super) found: usize,
    pub(super) completed: usize,
    pub(super) page: usize,
    pub(super) pages: usize,
}

impl View {
    pub(super) fn window(
        &self,
        data: &IssueData,
        inbox: Inbox,
        notes: TextEditingController,
    ) -> Widget {
        let mut panes = Vec::new();
        if self.sidebar {
            panes.push(self.sidebar(data.len(), inbox.completed));
            panes.push(self.line(Axis::Vertical));
        }
        if self.compact && self.tracker.opened.get() {
            panes.push(Expanded::new(self.details(data, notes)).into());
        } else {
            panes.push(Expanded::new(self.inbox(data.len(), inbox)).into());
            if !self.compact {
                let details = self.details(data, notes);
                panes.push(self.line(Axis::Vertical));
                panes.push(SizedBox::new().width(DETAILS_WIDTH).child(details).into());
            }
        }
        let mut theme = ControlTheme::light();
        theme.typography.body = text_style(13.0, FontWeight::W400, self.colors.ink);
        let accent = self.colors.accent;
        theme.colors.selection = Color::rgba(accent.red, accent.green, accent.blue, 70);
        let page = Container::new()
            .color(self.colors.surface)
            .child(SafeArea::new(
                Row::new(panes).cross_axis_alignment(CrossAxisAlignment::Stretch),
            ));
        // The shared theme must not invalidate unchanged button builders when
        // only the selection or the filter has changed.
        let scoped = Widget::environment_scope_with_notification(theme, page.into(), PartialEq::ne);
        Directionality::new(TextDirection::Ltr, scoped).into()
    }

    fn sidebar(&self, total: usize, completed: usize) -> Widget {
        let colors = self.colors;
        let logo = Container::new()
            .width(24.0)
            .height(24.0)
            .decoration(
                BoxDecoration::new()
                    .color(colors.accent)
                    .border_radius(BorderRadius::circular(7.0)),
            )
            .child(Center::new(icons::icon(
                icons::GLOBE,
                15.0,
                colors.on_accent,
            )));
        let brand = Row::new([
            logo.into(),
            self.text("Orbit", 14.0, FontWeight::W600, colors.ink),
        ])
        .spacing(10.0);
        let mut items = vec![
            SizedBox::new()
                .height(52.0)
                .child(Padding::symmetric(8.0, 0.0, brand))
                .into(),
            SizedBox::new().height(8.0).into(),
        ];
        let counts = [total, total - completed, completed];
        let marks = [
            icons::icon(icons::INBOX, 16.0, colors.muted),
            mark(Mark::Status(Status::Open), colors),
            mark(Mark::Status(Status::Done), colors),
        ];
        for ((filter, count), mark) in Filter::ALL.into_iter().zip(counts).zip(marks) {
            let tracker = self.tracker.clone();
            let active = filter == self.tracker.filter.get();
            let button = self.nav_button(mark, filter.label(), active, move || {
                tracker.show_filter(filter);
            });
            items.push(self.counted(button, count));
        }
        items.push(SizedBox::new().height(22.0).into());
        items.push(Padding::symmetric(8.0, 0.0, self.group_title("Projects")).into());
        for project in PROJECTS {
            let tracker = self.tracker.clone();
            let active = self.tracker.query.get() == project;
            let dot = mark(Mark::Dot(project_color(project)), colors);
            // A second click clears the search again.
            let query = if active { "" } else { project };
            items.push(self.nav_button(dot, project, active, move || {
                tracker.search.set_text(query);
                tracker.show_matches(query.to_owned());
            }));
        }
        items.push(Spacer::new().into());
        items.push(self.cycle(total, completed));
        Container::new()
            .width(208.0)
            .color(colors.sidebar)
            .padding(EdgeInsets::only(12.0, 0.0, 12.0, 16.0))
            .child(
                Column::new(items)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .spacing(2.0),
            )
            .into()
    }

    /// `button` with a number at its right end, which stays out of its label.
    fn counted(&self, button: Widget, count: usize) -> Widget {
        let count = self.text(count.to_string(), 12.0, FontWeight::W400, self.colors.muted);
        let count = Align::new(
            Alignment::CENTER_RIGHT,
            Padding::symmetric(10.0, 0.0, count),
        );
        Stack::new([button, Positioned::fill(IgnorePointer::new(count)).into()]).into()
    }

    fn nav_button(
        &self,
        icon: Widget,
        label: &str,
        active: bool,
        on_click: impl Fn() + 'static,
    ) -> Widget {
        let colors = self.colors;
        let (rest, hover) = if active {
            (colors.selected, colors.selected)
        } else {
            (Color::TRANSPARENT, colors.line)
        };
        let weight = if active {
            FontWeight::W600
        } else {
            FontWeight::W400
        };
        let content = Row::new([icon, self.text(label, 13.0, weight, colors.ink)]).spacing(10.0);
        Button::with_child(content)
            .style(ButtonStyle {
                height: Some(32.0),
                alignment: Some(Alignment::CENTER_LEFT),
                padding: Some(EdgeInsets::symmetric(8.0, 0.0)),
                ..self.button_style(rest, hover, Color::TRANSPARENT)
            })
            .on_click(on_click)
            .into()
    }

    fn cycle(&self, total: usize, completed: usize) -> Widget {
        let colors = self.colors;
        let done = completed as f32 / total as f32;
        let bar = |fraction: f32, color| {
            FractionallySizedBox::new(
                Container::new().height(4.0).decoration(
                    BoxDecoration::new()
                        .color(color)
                        .border_radius(BorderRadius::circular(2.0)),
                ),
            )
            .width_factor(fraction)
            .alignment(Alignment::CENTER_LEFT)
        };
        let title = Row::new([
            Expanded::new(self.text("September cycle", 12.0, FontWeight::W500, colors.ink)).into(),
            self.text(
                format!("{:.0}%", done * 100.0),
                12.0,
                FontWeight::W400,
                colors.muted,
            ),
        ]);
        let content = Column::new([
            title.into(),
            SizedBox::new()
                .height(4.0)
                .child(Stack::new([
                    bar(1.0, colors.line),
                    bar(done, colors.accent),
                ]))
                .into(),
            self.text(
                "4 projects, 5 teammates",
                12.0,
                FontWeight::W400,
                colors.muted,
            ),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(8.0);
        Container::new()
            .padding(EdgeInsets::all(12.0))
            .decoration(
                BoxDecoration::new()
                    .color(colors.surface)
                    .border(Border::new(1.0, colors.line))
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(content)
            .into()
    }

    fn inbox(&self, total: usize, inbox: Inbox) -> Widget {
        let colors = self.colors;
        let muted = |text: String| self.text(text, 12.0, FontWeight::W400, colors.muted);
        let title = Column::new([
            self.text("Issue inbox", 15.0, FontWeight::W600, colors.ink),
            muted(format!(
                "{} open · {} completed",
                total - inbox.completed,
                inbox.completed
            )),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start);
        let search = {
            let tracker = self.tracker.clone();
            let width = if self.compact {
                (self.width - 32.0).max(0.0)
            } else {
                (self.width * 0.25).min(264.0)
            };
            TextField::new(self.tracker.search.clone())
                .placeholder("Search issues, projects, people")
                .size(Size::new(width, 34.0))
                .style(self.input_style(EdgeInsets::ZERO))
                .on_changed(move |query| tracker.show_matches(query))
        };
        let toolbar: Widget = if self.compact {
            Column::new([Widget::from(title), search.into()])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .spacing(12.0)
                .into()
        } else {
            Row::new([Widget::from(Expanded::new(title)), search.into()]).into()
        };
        let mut children: Vec<Widget> = vec![Padding::symmetric(16.0, 14.0, toolbar).into()];
        if !self.sidebar {
            children.push(self.filter_tabs());
        }
        children.push(self.line(Axis::Horizontal));

        let list: Widget = match inbox.rows {
            Some(rows) => ScrollView::vertical(self.tracker.list_scroll.clone(), rows),
            None => Align::new(
                Alignment::TOP_LEFT,
                Padding::all(
                    16.0,
                    self.text("No matching issues", 13.0, FontWeight::W400, colors.muted),
                ),
            )
            .into(),
        };
        children.push(Expanded::new(list).into());
        children.push(self.line(Axis::Horizontal));

        let page = |name, target: Option<usize>| {
            let tracker = self.tracker.clone();
            self.small_button(name, target.is_some(), move || {
                tracker.show_page(target.unwrap_or_default());
            })
        };
        let previous = inbox.page.checked_sub(1);
        let next = Some(inbox.page + 1).filter(|page| *page < inbox.pages);
        children.push(
            Container::new()
                .height(48.0)
                .padding(EdgeInsets::symmetric(16.0, 0.0))
                .child(
                    Row::new([
                        Expanded::new(muted(format!(
                            "{} issues · Page {} of {}",
                            inbox.found,
                            inbox.page + 1,
                            inbox.pages
                        )))
                        .into(),
                        page("Previous", previous),
                        page("Next", next),
                    ])
                    .spacing(8.0),
                )
                .into(),
        );
        Column::new(children)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .into()
    }

    /// The filters, where there is no room for the sidebar.
    fn filter_tabs(&self) -> Widget {
        let colors = self.colors;
        let tabs = Filter::ALL.map(|filter| {
            let tracker = self.tracker.clone();
            let active = filter == self.tracker.filter.get();
            let rest = if active {
                colors.selected
            } else {
                colors.surface
            };
            Button::new(filter.label())
                .style(ButtonStyle {
                    height: Some(28.0),
                    padding: Some(EdgeInsets::symmetric(10.0, 0.0)),
                    ..self.button_style(rest, colors.selected, colors.edge)
                })
                .on_click(move || tracker.show_filter(filter))
        });
        Padding::new(
            EdgeInsets::only(16.0, 0.0, 16.0, 12.0),
            Row::new(tabs).spacing(8.0),
        )
        .into()
    }

    fn details(&self, data: &IssueData, notes: TextEditingController) -> Widget {
        let colors = self.colors;
        let index = self.tracker.selected.get();
        let issue = data.get(index);
        let mut header = Vec::new();
        if self.compact {
            let opened = self.tracker.opened.clone();
            header.push(self.small_button("Back", true, move || {
                opened.set(false);
            }));
        }
        header.push(self.text(
            format!("{} / {}", issue.project, issue.id),
            12.0,
            FontWeight::W400,
            colors.muted,
        ));
        let avatar = Container::new()
            .width(18.0)
            .height(18.0)
            .decoration(
                BoxDecoration::new()
                    .color(person_color(issue.owner))
                    .border_radius(BorderRadius::circular(9.0)),
            )
            .child(Center::new(self.text(
                initials(issue.owner),
                8.0,
                FontWeight::W600,
                Color::WHITE,
            )));
        let property = |name: &str, icon: Widget, value: &str| {
            Row::new([
                SizedBox::new()
                    .width(88.0)
                    .child(self.text(name, 12.0, FontWeight::W400, colors.muted))
                    .into(),
                SizedBox::new()
                    .width(26.0)
                    .child(Align::new(Alignment::CENTER_LEFT, icon))
                    .into(),
                self.text(value, 13.0, FontWeight::W500, colors.ink),
            ])
        };
        let properties = Column::new([
            property(
                "Status",
                mark(Mark::Status(issue.status), colors),
                issue.status.text(),
            ),
            property(
                "Priority",
                mark(Mark::Priority(priority_level(issue.priority)), colors),
                issue.priority,
            ),
            property("Assignee", avatar.into(), issue.owner),
            property(
                "Project",
                mark(Mark::Dot(project_color(issue.project)), colors),
                issue.project,
            ),
        ])
        .main_axis_size(MainAxisSize::Min)
        .spacing(10.0);
        let width = if self.compact {
            (self.width - 40.0).max(0.0)
        } else {
            DETAILS_WIDTH - 40.0
        };
        let notes = {
            let tracker = self.tracker.clone();
            TextArea::new(notes)
                .size(Size::new(width, 92.0))
                .style(self.input_style(EdgeInsets::ZERO))
                .on_changed(move |notes| tracker.issues.borrow_mut().set_notes(index, notes))
        };
        let complete = {
            let tracker = self.tracker.clone();
            let label = if issue.status == Status::Done {
                "Reopen issue"
            } else {
                "Mark complete"
            };
            Button::new(label)
                .style(ButtonStyle {
                    fixed_size: Some(Size::new(width, 36.0)),
                    foreground: Some(colors.on_accent),
                    text_style: Some(text_style(13.0, FontWeight::W600, colors.on_accent)),
                    ..self.button_style(colors.accent, colors.accent, colors.accent)
                })
                .on_click(move || {
                    tracker.issues.borrow_mut().toggle_status(index);
                    tracker.revision.update(|revision| *revision += 1);
                })
        };
        let gap = |height| Widget::from(SizedBox::new().height(height));
        let content = Column::new([
            Row::new(header).spacing(12.0).into(),
            gap(12.0),
            Text::new(issue.title)
                .style(text_style(18.0, FontWeight::W600, colors.ink))
                .into(),
            gap(20.0),
            properties.into(),
            gap(20.0),
            self.line(Axis::Horizontal),
            gap(20.0),
            Text::new(data.description(index))
                .style(text_style(13.0, FontWeight::W400, colors.ink))
                .into(),
            gap(24.0),
            self.group_title("Working notes"),
            gap(8.0),
            notes.into(),
            gap(16.0),
            complete.into(),
            gap(10.0),
            self.text(
                "Changes are kept for this session.",
                12.0,
                FontWeight::W400,
                colors.muted,
            ),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        ScrollView::vertical(
            self.tracker.details_scroll.clone(),
            Padding::symmetric(20.0, 18.0, content),
        )
    }

    fn text(&self, text: impl Into<String>, size: f32, weight: FontWeight, color: Color) -> Widget {
        Text::new(text)
            .style(text_style(size, weight, color))
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
            .into()
    }

    fn group_title(&self, title: &str) -> Widget {
        Padding::symmetric(
            0.0,
            4.0,
            self.text(title, 12.0, FontWeight::W600, self.colors.muted),
        )
        .into()
    }

    fn line(&self, axis: Axis) -> Widget {
        let line = Container::new().color(self.colors.line);
        match axis {
            Axis::Horizontal => line.height(1.0),
            Axis::Vertical => line.width(1.0),
        }
        .into()
    }

    fn small_button(&self, label: &str, enabled: bool, on_click: impl Fn() + 'static) -> Widget {
        let colors = self.colors;
        let ink = if enabled { colors.ink } else { colors.faint };
        Button::new(label)
            .enabled(enabled)
            .style(ButtonStyle {
                height: Some(30.0),
                foreground: Some(ink),
                text_style: Some(text_style(12.0, FontWeight::W500, ink)),
                padding: Some(EdgeInsets::symmetric(12.0, 0.0)),
                ..self.button_style(colors.surface, colors.hover, colors.edge)
            })
            .on_click(on_click)
            .into()
    }

    fn button_style(&self, rest: Color, hover: Color, edge: Color) -> ButtonStyle {
        let ink = self.colors.ink;
        ButtonStyle {
            background_states: Some(StateColor::new(rest).hovered(hover)),
            foreground: Some(ink),
            text_style: Some(text_style(13.0, FontWeight::W500, ink)),
            border: Some(Border::new(if edge.alpha == 0 { 0.0 } else { 1.0 }, edge)),
            border_radius: Some(7.0),
            overlay_color: Some(Color::TRANSPARENT.into()),
            animation_duration: Some(std::time::Duration::ZERO),
            ..ButtonStyle::default()
        }
    }

    fn input_style(&self, padding: EdgeInsets) -> TextFieldStyle {
        let colors = self.colors;
        TextFieldStyle {
            background: Some(colors.surface),
            foreground: Some(colors.ink),
            placeholder_color: Some(colors.muted),
            border: Some(Border::new(1.0, colors.edge)),
            border_focused: Some(Border::new(2.0, colors.accent)),
            border_radius: Some(7.0),
            padding: Some(padding),
        }
    }
}
