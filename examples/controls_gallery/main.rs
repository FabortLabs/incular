//! Incular controls gallery.
//!
//! Shows the platform-neutral controls with nothing but their default theme:
//! buttons, text inputs, selection, tabs, sliders, feedback and scroll areas.
//! The sidebar shows one group at a time, and the button beneath it switches
//! between the light and the dark theme.

use incular::prelude::{
    Application, BorderRadius, BoxDecoration, Brightness, BuildContext, Color, Column,
    ConstrainedBox, Constraints, Container, CrossAxisAlignment, DefaultTextStyle, Directionality,
    EdgeInsets, Expanded, FontWeight, LayoutBuilder, MainAxisAlignment, MainAxisSize, Padding, Row,
    SafeArea, Signal, SingleChildScrollView, Size, SizedBox, Spacer, Text, TextDirection,
    TextStyle, Widget, WindowOptions, Wrap, WrapCrossAlignment,
};
use incular::widgets::{Alignment, internal::TextEditingController};
use incular_controls::prelude::*;
use incular_controls::{
    Card, Divider, IconButton, avatar, meter, progress, radio, scroll_area, toast,
};
use ui_icons as icons;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/icons.rs"]
mod ui_icons;

/// Windows narrower than this trade the sidebar for a row of buttons.
const SIDEBAR_FROM: f32 = 700.0;
/// Windows at least this wide show the cards in two columns.
const TWO_COLUMNS: f32 = 960.0;

const GROUPS: [(&str, &str); 9] = [
    ("Overview", icons::GRID),
    ("Buttons", icons::BOLT),
    ("Text fields", icons::EDIT),
    ("Selection", icons::CIRCLE_CHECK),
    ("Tabs & sliders", icons::SLIDERS),
    ("Progress & meter", icons::CHART),
    ("Toasts", icons::BELL),
    ("Cards & avatars", icons::USERS),
    ("Scroll areas", icons::LIST),
];

const TEAM: [(&str, &str); 3] = [
    ("Ada Lovelace", "Owner"),
    ("Grace Hopper", "Editor"),
    ("Alan Turing", "Viewer"),
];

const CHANGES: [(&str, &str); 10] = [
    ("Fix focus order in dialogs", "2 min ago"),
    ("Cache glyph runs between frames", "1 h ago"),
    ("Add keyboard support to sliders", "3 h ago"),
    ("Round popup shadows to pixels", "Yesterday"),
    ("Support high contrast themes", "Yesterday"),
    ("Speed up the first frame", "Monday"),
    ("Keep selection after undo", "Monday"),
    ("Clamp scroll offsets on resize", "Last week"),
    ("Announce toasts to screen readers", "Last week"),
    ("Add right-to-left tabs", "Last week"),
];

#[derive(Clone)]
struct Gallery {
    /// `None` follows the system, `Some` keeps the chosen theme.
    dark: Signal<Option<bool>>,
    group: Signal<usize>,
    updates: Signal<bool>,
    beta: Signal<bool>,
    notifications: Signal<bool>,
    plan: Signal<&'static str>,
    tab: Signal<String>,
    zoom: Signal<f32>,
    clicked: Signal<&'static str>,
    name: TextEditingController,
    notes: TextEditingController,
}

/// A callback that stores the new value of a control.
fn store<T: Clone + PartialEq + 'static>(signal: &Signal<T>) -> impl Fn(T) + 'static {
    let signal = signal.clone();
    move |value| {
        signal.set(value);
    }
}

fn main() {
    let mut options = WindowOptions::new("Incular Controls Gallery");
    options.initial_logical_size = Size::new(1180.0, 760.0);
    let gallery = Gallery {
        dark: Signal::new(None),
        group: Signal::new(0),
        updates: Signal::new(true),
        beta: Signal::new(false),
        notifications: Signal::new(true),
        plan: Signal::new("team"),
        tab: Signal::new("Overview".to_owned()),
        zoom: Signal::new(0.65),
        clicked: Signal::new("Nothing clicked yet"),
        name: TextEditingController::new(),
        notes: TextEditingController::new(),
    };
    let app = Application::new_with_options(options, move |cx| {
        let dark = gallery.dark.get().unwrap_or_else(|| system_is_dark(cx));
        let theme = if dark {
            ControlTheme::dark()
        } else {
            ControlTheme::light()
        };
        let page = View {
            gallery: &gallery,
            theme: &theme,
            width: cx.viewport().width,
            dark,
        }
        .page();
        let body = DefaultTextStyle::new(theme.typography.body.clone(), page);
        Directionality::new(TextDirection::Ltr, ControlThemeScope::new(theme, body)).into()
    });

    let app = app.expect("valid controls gallery application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native controls gallery application");
}

/// The system brightness, unless `INCULAR_EXAMPLE_THEME` overrides it.
fn system_is_dark(cx: &BuildContext) -> bool {
    match std::env::var("INCULAR_EXAMPLE_THEME").as_deref() {
        Ok(theme) => theme == "dark",
        Err(_) => cx.brightness() == Brightness::Dark,
    }
}

/// One build of the window.
struct View<'a> {
    gallery: &'a Gallery,
    theme: &'a ControlTheme,
    width: f32,
    dark: bool,
}

impl View<'_> {
    fn page(&self) -> Widget {
        let group = self.gallery.group.get();
        let cards: Vec<Widget> = [
            (1, self.buttons()),
            (2, self.text_fields()),
            (3, self.selection()),
            (4, self.tabs_and_sliders()),
            (5, self.progress()),
            (6, self.toasts()),
            (7, self.team()),
            (8, self.scroll_area()),
        ]
        .into_iter()
        .filter(|(of, _)| group == 0 || group == *of)
        .map(|(_, card)| card)
        .collect();
        let content = if self.width >= TWO_COLUMNS {
            let mut columns = [Vec::new(), Vec::new()];
            for (index, card) in cards.into_iter().enumerate() {
                columns[index % 2].push(card);
            }
            Row::new(columns.map(|cards| Expanded::new(column(cards, 16.0))))
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .spacing(16.0)
                .into()
        } else {
            column(cards, 16.0)
        };

        let narrow = self.narrow();
        let mut rows = vec![
            Text::new(GROUPS[group].0)
                .style(self.theme.typography.heading.clone())
                .into(),
            SizedBox::new().height(16.0).into(),
            content,
        ];
        if narrow {
            let mut items = self.navigation();
            items.push(self.theme_toggle());
            rows.splice(1..1, [SizedBox::new().height(12.0).into(), wrap(items)]);
        }
        let scroll = SingleChildScrollView::new(ConstrainedBox::new(
            Constraints::new(0.0, 1080.0, 0.0, f32::INFINITY),
            Padding::all(if narrow { 16.0 } else { 24.0 }, column(rows, 0.0)),
        ));
        let body: Widget = if narrow {
            scroll.into()
        } else {
            Row::new([
                self.sidebar(),
                Container::new()
                    .width(1.0)
                    .color(self.theme.colors.border)
                    .into(),
                Expanded::new(scroll).into(),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .into()
        };
        Container::new()
            .color(self.theme.colors.background)
            .child(SafeArea::new(body))
            .into()
    }

    fn narrow(&self) -> bool {
        self.width < SIDEBAR_FROM
    }

    fn sidebar(&self) -> Widget {
        let title = Text::new("Controls").style(self.theme.typography.title.clone());
        let mut rows = vec![Padding::new(EdgeInsets::only(8.0, 4.0, 8.0, 12.0), title).into()];
        rows.extend(self.navigation());
        rows.push(Spacer::new().into());
        rows.push(self.theme_toggle());
        Container::new()
            .width(208.0)
            .color(self.theme.colors.surface)
            .padding(EdgeInsets::all(12.0))
            .child(
                Column::new(rows)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .spacing(2.0),
            )
            .into()
    }

    fn navigation(&self) -> Vec<Widget> {
        let selected = self.gallery.group.get();
        GROUPS
            .into_iter()
            .enumerate()
            .map(|(index, (label, icon))| {
                let group = self.gallery.group.clone();
                self.item(label, icon, index == selected)
                    .on_click(move || {
                        group.set(index);
                    })
                    .into()
            })
            .collect()
    }

    fn theme_toggle(&self) -> Widget {
        let (label, icon) = if self.dark {
            ("Light theme", icons::SUN)
        } else {
            ("Dark theme", icons::MOON)
        };
        let dark = self.gallery.dark.clone();
        let next = !self.dark;
        self.item(label, icon, false)
            .on_click(move || {
                dark.set(Some(next));
            })
            .into()
    }

    /// A quiet button that is filled while `selected`.
    fn item(&self, label: &str, icon: &'static str, selected: bool) -> Button {
        let colors = &self.theme.colors;
        let (ink, fill) = if selected {
            (colors.foreground, colors.surface_active)
        } else {
            (colors.foreground_muted, colors.surface)
        };
        Button::with_child(
            Row::new([
                icons::icon(icon, 16.0, ink),
                Text::new(label).color(ink).into(),
            ])
            // Fills the sidebar, but not the row above a narrow page.
            .main_axis_size(if self.narrow() {
                MainAxisSize::Min
            } else {
                MainAxisSize::Max
            })
            .spacing(10.0),
        )
        .style(
            ButtonStyle::new()
                .variant(ButtonVariant::Ghost)
                .background_states(StateColor::new(fill).hovered(colors.surface_variant))
                .height(32.0)
                .padding(EdgeInsets::symmetric(8.0, 0.0))
                .alignment(Alignment::CENTER_LEFT),
        )
    }

    fn card(&self, title: &str, children: impl IntoIterator<Item = Widget>) -> Widget {
        let title = Text::new(title).style(self.theme.typography.title.clone());
        let content = column(std::iter::once(title.into()).chain(children), 14.0);
        Card::new(Padding::all(6.0, content)).into()
    }

    fn muted(&self, text: impl Into<String>) -> Text {
        Text::new(text).color(self.theme.colors.foreground_muted)
    }

    fn strong(&self, text: &str) -> Text {
        Text::new(text).style(
            TextStyle::new()
                .font_size(13.0)
                .font_weight(FontWeight::W600)
                .color(self.theme.colors.foreground),
        )
    }

    /// `leading` and `trailing` at the two ends of a row.
    fn between(&self, leading: impl Into<Widget>, trailing: impl Into<Widget>) -> Widget {
        Row::new([leading.into(), trailing.into()])
            .main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .into()
    }

    fn buttons(&self) -> Widget {
        let click = |message: &'static str| {
            let clicked = self.gallery.clicked.clone();
            move || {
                clicked.set(message);
            }
        };
        let size = |label: &str, height: f32, padding: f32| -> Widget {
            Button::new(label)
                .style(
                    ButtonStyle::new()
                        .height(height)
                        .padding(EdgeInsets::symmetric(padding, 0.0)),
                )
                .on_click(click("A smaller or larger button"))
                .into()
        };
        self.card(
            "Buttons",
            [
                wrap([
                    PrimaryButton::new("Primary Action")
                        .on_click(click("Primary Action"))
                        .into(),
                    Button::new("Standard Button")
                        .on_click(click("Standard Button"))
                        .into(),
                    GhostButton::new("Ghost Button")
                        .on_click(click("Ghost Button"))
                        .into(),
                    IconButton::with_child(icons::icon(
                        icons::SETTINGS,
                        16.0,
                        self.theme.colors.foreground,
                    ))
                    .on_click(click("Settings"))
                    .into(),
                ]),
                wrap([
                    size("Compact", 26.0, 8.0),
                    size("Standard", 32.0, 12.0),
                    size("Comfortable", 38.0, 16.0),
                    Button::new("Disabled").enabled(false).into(),
                ]),
                self.muted(format!("Last click: {}", self.gallery.clicked.get()))
                    .into(),
            ],
        )
    }

    fn text_fields(&self) -> Widget {
        self.card(
            "Text fields",
            [
                TextField::new(self.gallery.name.clone())
                    .placeholder("Project name")
                    .into(),
                TextArea::new(self.gallery.notes.clone())
                    .placeholder("What is this project about?")
                    .into(),
            ],
        )
    }

    fn selection(&self) -> Widget {
        let gallery = self.gallery;
        let plan = |value: &'static str, label: &str| -> Widget {
            radio::Root::new(value)
                .selected(gallery.plan.get())
                .label(label)
                .on_value_change(store(&gallery.plan))
                .into()
        };
        self.card(
            "Selection",
            [
                self.between(
                    column(
                        [
                            Checkbox::new(gallery.updates.get())
                                .label("Install updates automatically")
                                .on_changed(store(&gallery.updates))
                                .into(),
                            Checkbox::new(gallery.beta.get())
                                .label("Include beta versions")
                                .on_changed(store(&gallery.beta))
                                .into(),
                        ],
                        10.0,
                    ),
                    column([plan("team", "Team"), plan("personal", "Personal")], 10.0),
                ),
                Divider::new().into(),
                self.between(
                    Text::new("Notifications"),
                    Switch::new(gallery.notifications.get())
                        .on_changed(store(&gallery.notifications)),
                ),
            ],
        )
    }

    fn tabs_and_sliders(&self) -> Widget {
        let colors = &self.theme.colors;
        let zoom = self.gallery.zoom.get();
        let selected = self.gallery.tab.get();
        let tab = |value: &str| -> Widget {
            let (ink, fill) = if value == selected {
                (colors.foreground, colors.surface)
            } else {
                (colors.foreground_muted, Color::TRANSPARENT)
            };
            let label = Container::new()
                .padding(EdgeInsets::symmetric(14.0, 5.0))
                .decoration(
                    BoxDecoration::new()
                        .color(fill)
                        .border_radius(BorderRadius::circular(6.0)),
                )
                .child(Text::new(value).color(ink));
            tabs::Tab::new(value, label).into()
        };
        let tabs = Container::new()
            .padding(EdgeInsets::all(3.0))
            .decoration(
                BoxDecoration::new()
                    .color(colors.surface_active)
                    .border_radius(BorderRadius::circular(8.0)),
            )
            .child(
                Row::new(["Overview", "Details", "History"].map(tab))
                    .main_axis_size(MainAxisSize::Min),
            );
        let page = match selected.as_str() {
            "Overview" => "Three people are looking at this page.",
            "Details" => "Created in May, 4.2 MB, shared with the team.",
            _ => "Last changed by Grace two hours ago.",
        };
        self.card(
            "Tabs & sliders",
            [
                wrap([tabs::Root::new()
                    .value(selected.clone())
                    .on_value_change(store(&self.gallery.tab))
                    .child(tabs::List::new(tabs))
                    .into()]),
                self.muted(page).into(),
                Row::new([
                    Widget::from(Text::new("Zoom")),
                    slider::Root::new()
                        .value(zoom)
                        .step(0.05)
                        .on_value_change(store(&self.gallery.zoom))
                        .into(),
                    self.muted(format!("{:.0}%", zoom * 100.0)).into(),
                ])
                .spacing(12.0)
                .into(),
                collapsible::Root::new()
                    .open(zoom > 0.5)
                    .child(collapsible::Panel::new(
                        self.muted("Large previews also need more memory."),
                    ))
                    .into(),
            ],
        )
    }

    fn progress(&self) -> Widget {
        self.card(
            "Progress & meter",
            [
                self.between(Text::new("Uploading 42 photos"), self.muted("62%")),
                full_width(|width| {
                    progress::Root::new()
                        .value(0.62)
                        .width(width)
                        .label("Upload progress")
                        .into()
                }),
                self.between(Text::new("Storage"), self.muted("7.8 GB of 10 GB")),
                full_width(|width| {
                    meter::Root::new()
                        .value(0.78)
                        .width(width)
                        .label("Storage used")
                        .into()
                }),
            ],
        )
    }

    fn toasts(&self) -> Widget {
        self.card(
            "Toasts",
            [toast::Root::new("Changes saved")
                .description("Everyone in the project can see them now.")
                .into()],
        )
    }

    fn team(&self) -> Widget {
        let people = TEAM.map(|(name, role)| {
            let person = Row::new([
                Widget::from(avatar::Root::new().label(name)),
                self.strong(name).into(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(10.0);
            self.between(person, self.muted(role))
        });
        self.card("Cards & avatars", people)
    }

    fn scroll_area(&self) -> Widget {
        let rows = CHANGES.map(|(change, time)| {
            Padding::symmetric(4.0, 6.0, self.between(Text::new(change), self.muted(time))).into()
        });
        self.card(
            "Scroll areas",
            [SizedBox::new()
                .height(132.0)
                .child(scroll_area::Root::new().child(column(rows, 0.0)))
                .into()],
        )
    }
}

/// Builds a control that wants its width in pixels as wide as its card.
fn full_width(build: impl Fn(f32) -> Widget + 'static) -> Widget {
    LayoutBuilder::new(move |_, space| build(space.max_width())).into()
}

fn column(children: impl IntoIterator<Item = Widget>, spacing: f32) -> Widget {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(spacing)
        .into()
}

fn wrap(children: impl IntoIterator<Item = Widget>) -> Widget {
    Wrap::new(children)
        .spacing(8.0)
        .run_spacing(8.0)
        .cross_axis_alignment(WrapCrossAlignment::Center)
        .into()
}
