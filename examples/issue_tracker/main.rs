//! Native reproduction of the pinned QuickGUI/Electron issue-tracker-v1 workload,
//! styled to match the QuickGUI window shown on quickgui.dev.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use incular::controls::{
    Button, ButtonStyle, ControlTheme, ControlThemeScope, StateColor, TextArea, TextField,
    TextFieldStyle,
};
use incular::prelude::*;
use incular::text::TextEditingController;
use incular::widgets::internal::ScrollView;
use serde::Deserialize;
use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "benchmark-probe")]
#[path = "tests/automation.rs"]
mod automation;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Open,
    Completed,
}

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All issues",
            Self::Open => "Open",
            Self::Completed => "Completed",
        }
    }
}

#[derive(Clone, Deserialize)]
struct Issue {
    id: String,
    title: String,
    project: String,
    owner: String,
    priority: String,
    status: String,
    description: String,
    notes: String,
}

// The upstream workload's palette (benchmarks/desktop/reference/electron/web/index.html),
// as QuickGUI renders it on quickgui.dev.
const INK: Color = Color::rgba(32, 36, 44, 255);
const MUTED: Color = Color::rgba(115, 124, 140, 255);
const LINE: Color = Color::rgba(226, 229, 235, 255);
const BLUE: Color = Color::rgba(40, 91, 212, 255);
const SIDEBAR: Color = Color::rgba(244, 245, 247, 255);
const HEADER: Color = Color::rgba(250, 251, 252, 255);
const CONTROL_BORDER: Color = Color::rgba(220, 224, 231, 255);

fn text_style(size: f32, height: f32, weight: FontWeight, color: Color) -> TextStyle {
    TextStyle::new()
        .font_family("Arial")
        .font_size(size)
        .font_weight(weight)
        .line_height_absolute(height)
        .color(color)
}

fn text(
    value: impl Into<String>,
    size: f32,
    height: f32,
    weight: FontWeight,
    color: Color,
) -> Widget {
    Text::new(value)
        .style(text_style(size, height, weight, color))
        .into()
}

fn label(value: impl Into<String>, size: f32, height: f32) -> Widget {
    text(value, size, height, FontWeight::W400, INK)
}

fn gap(height: f32) -> Widget {
    SizedBox::new().height(height).into()
}

fn column(children: Vec<Widget>) -> Column {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start)
}

fn between(left: Widget, right: Widget) -> Widget {
    Row::new(vec![left, Spacer::new().into(), right])
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into()
}

fn button_style(width: f32, height: f32, background: Color) -> ButtonStyle {
    ButtonStyle {
        fixed_size: Some(Size::new(width, height)),
        background: Some(background),
        foreground: Some(INK),
        border: Some(Border::new(0.0, Color::TRANSPARENT)),
        border_radius: Some(7.0),
        padding: Some(EdgeInsets::symmetric(12.0, 0.0)),
        text_style: Some(text_style(14.0, 16.0, FontWeight::W400, INK)),
        overlay_color: Some(Color::TRANSPARENT.into()),
        animation_duration: Some(std::time::Duration::ZERO),
        ..ButtonStyle::default()
    }
}

fn input_style(background: Color, padding: EdgeInsets) -> TextFieldStyle {
    TextFieldStyle {
        background: Some(background),
        foreground: Some(INK),
        placeholder_color: Some(Color::rgba(117, 117, 117, 255)),
        border: Some(Border::new(1.0, CONTROL_BORDER)),
        border_focused: Some(Border::new(2.0, BLUE)),
        border_radius: Some(7.0),
        padding: Some(padding),
    }
}

// Explicit one-pixel separators preserve the source CSS's individual border edges.
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors the source CSS per-edge separator geometry"
)]
fn ruled(
    child: Widget,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    color: Color,
) -> Widget {
    Container::new()
        .width(width)
        .height(height)
        .child(Stack::new(vec![
            child,
            Positioned::new(IgnorePointer::new(
                Container::new().width(rw).height(rh).color(color),
            ))
            .left(x)
            .top(y)
            .into(),
        ]))
        .into()
}

// QuickGUI's macOS window uses overlay scrollbars: hidden at rest, revealed on
// hover, draggable, and taking no layout space. The retained viewport paints
// and hit-tests them itself, so no scrollbar widgets are built per frame.
fn overlay_scrollbar(controller: &ScrollController) {
    let mut style = controller.scrollbar_style();
    style.width = 7.0;
    style.thumb_color = Color::rgba(0, 0, 0, 115);
    controller.set_scrollbar_style(style);
}

fn scroll_area(controller: &ScrollController, width: f32, height: f32, child: Widget) -> Widget {
    Container::new()
        .width(width)
        .height(height)
        .child(ScrollView::vertical(controller.clone(), child))
        .into()
}

pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    let issues: Vec<Issue> = {
        // Preserve the reference workload exactly while keeping the embedded
        // asset small. Release the temporary JSON buffer before creating UI.
        let json = miniz_oxide::inflate::decompress_to_vec_with_limit(
            include_bytes!("issues.json.deflate"),
            1_048_576,
        )
        .map_err(|error| {
            std::io::Error::other(format!("invalid embedded issue dataset: {error}"))
        })?;
        serde_json::from_slice(&json)?
    };
    assert_eq!(issues.len(), 1000);
    let notes = Rc::new(RefCell::new((
        0_usize,
        TextEditingController::with_text(&issues[0].notes),
    )));
    let issues = Rc::new(RefCell::new(issues));
    let selected = Signal::new(0_usize);
    let filter = Signal::new(Filter::All);
    let query = Signal::new(String::new());
    let page = Signal::new(0_usize);
    let revision = Signal::new(0_u64);
    let search = TextEditingController::new();
    let scroll = ScrollController::new();
    let details_scroll = ScrollController::new();
    overlay_scrollbar(&scroll);
    overlay_scrollbar(&details_scroll);
    #[cfg(feature = "benchmark-probe")]
    let probe = automation::Probe::new();
    #[cfg(feature = "benchmark-probe")]
    let _scroll_subscription = scroll.add_listener({
        let probe = probe.clone();
        move |event| {
            probe.observe_scroll(false, event.metrics.pixels);
            false
        }
    });
    #[cfg(feature = "benchmark-probe")]
    let _details_subscription = details_scroll.add_listener({
        let probe = probe.clone();
        move |event| {
            probe.observe_scroll(true, event.metrics.pixels);
            false
        }
    });
    #[cfg(feature = "benchmark-probe")]
    let app_probe = probe.clone();
    let app = Application::new_with_options(
        WindowOptions {
            title: "Issue tracker — ready".into(),
            initial_logical_size: Size::new(1100.0, 720.0),
            size_policy: incular::platform::WindowSizePolicy::Viewport,
            resizable: false,
            background_color: Color::WHITE,
            ..WindowOptions::default()
        },
        move |_| -> Widget {
            let root: Widget = {
                let _ = revision.get();
                let active_filter = filter.get();
                let needle = query.get().trim().to_lowercase();
                let selected_index = selected.get();
                let data = issues.borrow();
                let completed = data.iter().filter(|issue| issue.status == "Done").count();
                let matching: Vec<usize> = data
                    .iter()
                    .enumerate()
                    .filter(|(_, issue)| {
                        let in_filter = match active_filter {
                            Filter::All => true,
                            Filter::Open => issue.status != "Done",
                            Filter::Completed => issue.status == "Done",
                        };
                        in_filter
                            && (needle.is_empty()
                                || format!(
                                    "{} {} {} {}",
                                    issue.id, issue.title, issue.project, issue.owner
                                )
                                .to_lowercase()
                                .contains(&needle))
                    })
                    .map(|(index, _)| index)
                    .collect();
                let pages = matching.len().div_ceil(100).max(1);
                let current_page = page.get().min(pages - 1);
                let rows: Vec<Widget> = matching
                    .iter()
                    .skip(current_page * 100)
                    .take(100)
                    .map(|&index| {
                        let issue = &data[index];
                        let selected = selected.clone();
                        let background = if index == selected_index {
                            Color::rgba(237, 243, 255, 255)
                        } else {
                            Color::WHITE
                        };
                        let button = Button::with_child(column(vec![
                            Text::new(&issue.title)
                                .style(text_style(14.0, 16.0, FontWeight::W500, INK))
                                .max_lines(Some(1))
                                .soft_wrap(false)
                                .overflow(TextOverflow::Ellipsis)
                                .into(),
                            gap(8.0),
                            Text::new(format!(
                                "{}  ·  {}  ·  {}  ·  {}",
                                issue.id, issue.project, issue.status, issue.owner
                            ))
                            .style(text_style(11.0, 12.0, FontWeight::W400, MUTED))
                            .max_lines(Some(1))
                            .soft_wrap(false)
                            .into(),
                        ]))
                        .style(ButtonStyle {
                            border_radius: Some(0.0),
                            padding: Some(EdgeInsets::only(20.0, 0.0, 20.0, 1.0)),
                            alignment: Some(Alignment::CENTER_LEFT),
                            background_states: Some(StateColor::new(background).hovered(
                                if index == selected_index {
                                    background
                                } else {
                                    Color::rgba(247, 249, 252, 255)
                                },
                            )),
                            ..button_style(574.0, 68.0, background)
                        })
                        .on_click(move || {
                            selected.set(index);
                        });
                        ruled(
                            button.into(),
                            574.0,
                            68.0,
                            0.0,
                            67.0,
                            574.0,
                            1.0,
                            Color::rgba(237, 240, 244, 255),
                        )
                    })
                    .collect();
                let issue = &data[selected_index];
                #[cfg(feature = "benchmark-probe")]
                app_probe.observe(|| automation::Observation {
                    records: data.len(),
                    rows: rows.len(),
                    page: current_page,
                    matches: matching.len(),
                    selected: selected_index,
                    status: issue.status.clone(),
                    notes: issue.notes.clone(),
                    list_scroll: scroll.offset(),
                    details_scroll: details_scroll.offset(),
                });
                let notes = {
                    let mut current = notes.borrow_mut();
                    if current.0 != selected_index {
                        *current = (
                            selected_index,
                            TextEditingController::with_text(&issue.notes),
                        );
                    }
                    current.1.clone()
                };
                let mut nav = vec![
                    Container::with_child(text("Orbit", 22.0, 30.0, FontWeight::W700, INK))
                        .padding(EdgeInsets::symmetric(12.0, 0.0))
                        .into(),
                    gap(16.0),
                    Container::with_child(text(
                        "Product workspace",
                        12.0,
                        14.0,
                        FontWeight::W400,
                        MUTED,
                    ))
                    .padding(EdgeInsets::symmetric(12.0, 0.0))
                    .into(),
                    gap(33.0),
                ];
                for status in [Filter::All, Filter::Open, Filter::Completed] {
                    let filter = filter.clone();
                    let page = page.clone();
                    let scroll = scroll.clone();
                    let is_active = status == active_filter;
                    let background = if is_active {
                        Color::rgba(228, 235, 251, 255)
                    } else {
                        Color::TRANSPARENT
                    };
                    nav.push(
                        Button::new(status.label())
                            .style(ButtonStyle {
                                foreground: Some(if is_active { BLUE } else { INK }),
                                text_style: Some(text_style(
                                    14.0,
                                    16.0,
                                    if is_active {
                                        FontWeight::W600
                                    } else {
                                        FontWeight::W400
                                    },
                                    INK,
                                )),
                                alignment: Some(Alignment::CENTER_LEFT),
                                background_states: Some(
                                    StateColor::new(background)
                                        .hovered(Color::rgba(232, 235, 241, 255)),
                                ),
                                ..button_style(151.0, 42.0, background)
                            })
                            .on_click(move || {
                                filter.set(status);
                                page.set(0);
                                scroll.jump_to(0.0);
                            })
                            .into(),
                    );
                    nav.push(gap(8.0));
                }
                nav.push(Spacer::new().into());
                nav.push(
                    Container::with_child(text(
                        "September cycle\n4 projects · 5 teammates",
                        12.0,
                        18.0,
                        FontWeight::W400,
                        MUTED,
                    ))
                    .padding(EdgeInsets::all(12.0))
                    .into(),
                );
                let sidebar: Widget = Container::new()
                    .width(176.0)
                    .height(720.0)
                    .color(SIDEBAR)
                    .padding(EdgeInsets::only(12.0, 24.0, 13.0, 24.0))
                    .child(column(nav).main_axis_size(MainAxisSize::Max))
                    .into();
                let mut theme = ControlTheme::light();
                theme.typography.body = text_style(14.0, 16.0, FontWeight::W400, INK);
                let toolbar: Widget = Container::new()
                    .width(924.0)
                    .height(94.0)
                    .alignment(Alignment::CENTER)
                    .padding(EdgeInsets::only(24.0, 0.0, 24.0, 1.0))
                    .child(between(
                        column(vec![
                            text("Issue inbox", 24.0, 28.0, FontWeight::W700, INK),
                            gap(8.0),
                            text(
                                format!("{} open · {} completed", 1000 - completed, completed),
                                12.0,
                                14.0,
                                FontWeight::W400,
                                MUTED,
                            ),
                        ])
                        .into(),
                        TextField::new(search.clone())
                            .placeholder("Search issues, projects, people")
                            .size(Size::new(270.0, 34.0))
                            .style(input_style(
                                Color::rgba(248, 249, 251, 255),
                                EdgeInsets::only(5.0, 1.0, 5.0, 1.0),
                            ))
                            .on_changed({
                                let query = query.clone();
                                let page = page.clone();
                                let scroll = scroll.clone();
                                move |value| {
                                    query.set(value);
                                    page.set(0);
                                    scroll.jump_to(0.0);
                                }
                            })
                            .into(),
                    ))
                    .into();
                let header: Widget = Container::new()
                    .width(574.0)
                    .height(48.0)
                    .alignment(Alignment::CENTER)
                    .padding(EdgeInsets::symmetric(20.0, 0.0))
                    .color(HEADER)
                    .child(between(
                        text(
                            format!("{} issues", matching.len()),
                            12.0,
                            14.0,
                            FontWeight::W400,
                            MUTED,
                        ),
                        text("Updated this week", 12.0, 14.0, FontWeight::W400, MUTED),
                    ))
                    .into();
                let controls: Vec<Widget> = [
                    ("Previous", current_page > 0),
                    ("Next", current_page + 1 < pages),
                ]
                .into_iter()
                .map(|(name, enabled)| {
                    let page = page.clone();
                    let scroll = scroll.clone();
                    Button::new(name)
                        .enabled(enabled)
                        .style(ButtonStyle {
                            foreground: Some(if enabled {
                                INK
                            } else {
                                Color::rgba(166, 167, 171, 255)
                            }),
                            border: Some(Border::new(
                                1.0,
                                if enabled {
                                    CONTROL_BORDER
                                } else {
                                    Color::rgba(241, 243, 245, 255)
                                },
                            )),
                            border_radius: Some(6.0),
                            text_style: Some(text_style(12.0, 14.0, FontWeight::W400, INK)),
                            // Sized by the label plus 12 px padding, as the source's
                            // `.control`, so "Previous" and "Next" never wrap.
                            fixed_size: None,
                            minimum_size: Some(Size::new(0.0, 32.0)),
                            ..button_style(0.0, 32.0, Color::WHITE)
                        })
                        .on_click(move || {
                            page.set(if name == "Next" {
                                current_page + 1
                            } else {
                                current_page.saturating_sub(1)
                            });
                            scroll.jump_to(0.0);
                        })
                        .into()
                })
                .collect();
                let footer: Widget = Container::new()
                    .width(574.0)
                    .height(58.0)
                    .alignment(Alignment::CENTER)
                    .padding(EdgeInsets::only(20.0, 1.0, 20.0, 0.0))
                    .child(between(
                        label(
                            format!("Page {} of {}", current_page + 1, pages),
                            12.0,
                            14.0,
                        ),
                        Row::new(controls).spacing(8.0).into(),
                    ))
                    .into();
                let header = ruled(header, 574.0, 48.0, 0.0, 47.0, 574.0, 1.0, LINE);
                let footer = ruled(footer, 574.0, 58.0, 0.0, 0.0, 574.0, 1.0, LINE);
                let mut inbox_children = vec![header];
                if rows.is_empty() {
                    // Electron puts its empty message after the shrinking flex viewport.
                    inbox_children.push(SizedBox::new().width(574.0).height(456.0).into());
                    inbox_children.push(
                        Container::with_child(text(
                            "No matching issues",
                            14.0,
                            16.0,
                            FontWeight::W400,
                            MUTED,
                        ))
                        .width(574.0)
                        .height(64.0)
                        .padding(EdgeInsets::all(24.0))
                        .into(),
                    );
                } else {
                    inbox_children.push(scroll_area(&scroll, 574.0, 520.0, column(rows).into()));
                }
                inbox_children.push(footer);
                let inbox: Widget = column(inbox_children).into();
                let mut notes_theme = theme.clone();
                notes_theme.typography.body = text_style(13.0, 19.0, FontWeight::W400, INK);
                let metadata = column(
                    [
                        ("Status", &issue.status),
                        ("Assignee", &issue.owner),
                        ("Priority", &issue.priority),
                    ]
                    .into_iter()
                    .map(|(name, value)| {
                        between(
                            text(name, 12.0, 14.0, FontWeight::W400, MUTED),
                            text(value, 12.0, 14.0, FontWeight::W500, INK),
                        )
                    })
                    .collect(),
                )
                .spacing(16.0);
                let details_content: Widget = Container::new()
                    .width(349.0)
                    .padding(EdgeInsets::only(24.0, 27.0, 24.0, 24.0))
                    .child(column(vec![
                        text(
                            format!("{} / {}", issue.id, issue.project),
                            12.0,
                            14.0,
                            FontWeight::W400,
                            MUTED,
                        ),
                        gap(15.0),
                        text(&issue.title, 21.0, 28.0, FontWeight::W700, INK),
                        gap(25.0),
                        metadata.into(),
                        gap(24.0),
                        label(&issue.description, 13.0, 20.0),
                        gap(22.0),
                        text("Working notes", 12.0, 14.0, FontWeight::W600, INK),
                        gap(8.0),
                        ControlThemeScope::new(
                            notes_theme,
                            TextArea::new(notes)
                                .size(Size::new(295.0, 94.0))
                                .style(input_style(Color::WHITE, EdgeInsets::all(3.0)))
                                .on_changed({
                                    let issues = issues.clone();
                                    move |value| issues.borrow_mut()[selected_index].notes = value
                                }),
                        )
                        .into(),
                        gap(20.0),
                        Button::new(if issue.status == "Done" {
                            "Reopen issue"
                        } else {
                            "Mark complete"
                        })
                        .style(ButtonStyle {
                            foreground: Some(Color::WHITE),
                            text_style: Some(text_style(
                                14.0,
                                16.0,
                                FontWeight::W500,
                                Color::WHITE,
                            )),
                            ..button_style(301.0, 36.0, BLUE)
                        })
                        .on_click({
                            let issues = issues.clone();
                            let revision = revision.clone();
                            move || {
                                let mut data = issues.borrow_mut();
                                let status = &mut data[selected_index].status;
                                *status =
                                    if *status == "Done" { "Open" } else { "Done" }.to_owned();
                                drop(data);
                                revision.update(|value| *value += 1);
                            }
                        })
                        .into(),
                        gap(10.0),
                        text(
                            "Changes are kept for this session.",
                            11.0,
                            12.0,
                            FontWeight::W400,
                            MUTED,
                        ),
                    ]))
                    .into();
                drop(data);
                let details: Widget = Container::new()
                    .width(350.0)
                    .height(626.0)
                    .padding(EdgeInsets::only(1.0, 0.0, 0.0, 0.0))
                    .child(scroll_area(&details_scroll, 349.0, 626.0, details_content))
                    .into();
                let sidebar = ruled(sidebar, 176.0, 720.0, 175.0, 0.0, 1.0, 720.0, LINE);
                let toolbar = ruled(toolbar, 924.0, 94.0, 0.0, 93.0, 924.0, 1.0, LINE);
                let details = ruled(details, 350.0, 626.0, 0.0, 0.0, 1.0, 626.0, LINE);
                ControlThemeScope::new(
                    theme,
                    Row::new(vec![
                        sidebar,
                        column(vec![
                            toolbar,
                            Row::new(vec![inbox, details])
                                .cross_axis_alignment(CrossAxisAlignment::Start)
                                .into(),
                        ])
                        .into(),
                    ])
                    .cross_axis_alignment(CrossAxisAlignment::Start),
                )
                .into()
            };
            Directionality::new(TextDirection::Ltr, root).into()
        },
    )?;
    #[cfg(feature = "benchmark-probe")]
    automation::start(app.simulation(), probe);
    incular::run(app)?;
    Ok(())
}
