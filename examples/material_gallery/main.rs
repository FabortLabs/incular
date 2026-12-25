//! Material 3 component gallery.
//!
//! Every card is built from the public Material widgets and the theme alone,
//! so it shows what an app gets without styling anything itself. The rail
//! picks a group, the button in the app bar switches between light and dark.

use incular::material::{
    ActionChip, AlertDialog, AppBar, Badge, Card, CheckboxListTile, ChoiceChip,
    CircularProgressIndicator, DropdownButton, DropdownMenuItem, ElevatedButton, FilledButton,
    FilterChip, FloatingActionButton, IconButton, InputChip, InputDecoration,
    LinearProgressIndicator, ListTile, MaterialApp, MenuAnchor, MenuController, MenuItemButton,
    NavigationBar, NavigationDestination, NavigationDrawer, NavigationDrawerDestination,
    NavigationRail, NavigationRailDestination, OutlinedButton, PopupMenuButton, PopupMenuItem,
    RadioListTile, RangeSlider, RangeValues, Scaffold, ScaffoldMessenger,
    ScaffoldMessengerController, Slider, SnackBar, SnackBarAction, SwitchListTile, Tab, TabBar,
    TabBarView, TabController, TextButton, TextField, ThemeMode, Tooltip,
};
use incular::prelude::*;
use std::rc::Rc;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Windows at least this wide show the cards in two columns.
const TWO_COLUMNS: f32 = 940.0;

const GROUPS: [(&str, &str); 5] = [
    ("All", icons::GRID),
    ("Actions", icons::BOLT),
    ("Selection", icons::CIRCLE_CHECK),
    ("Inputs", icons::EDIT),
    ("Navigation", icons::MENU),
];

#[derive(Clone)]
struct Gallery {
    /// `None` follows the system, `Some` keeps the chosen mode.
    dark: Signal<Option<bool>>,
    group: Signal<usize>,
    remember: Signal<bool>,
    notify: Signal<bool>,
    plan: Signal<String>,
    size: Signal<&'static str>,
    offline: Signal<bool>,
    progress: Signal<f32>,
    volume: Signal<f32>,
    price: Signal<RangeValues>,
    fruit: Signal<Option<&'static str>>,
    destination: Signal<usize>,
    dialog_open: Signal<bool>,
    project: TextEditingController,
    email: TextEditingController,
    tabs: TabController,
    menu: MenuController,
    messenger: ScaffoldMessengerController,
}

impl Gallery {
    fn new() -> Self {
        Self {
            dark: Signal::new(None),
            group: Signal::new(0),
            remember: Signal::new(true),
            notify: Signal::new(true),
            plan: Signal::new("monthly".to_owned()),
            size: Signal::new("Medium"),
            offline: Signal::new(true),
            progress: Signal::new(0.62),
            volume: Signal::new(0.45),
            price: Signal::new(RangeValues::new(0.2, 0.8)),
            fruit: Signal::new(None),
            destination: Signal::new(0),
            dialog_open: Signal::new(false),
            project: TextEditingController::with_text("Aurora"),
            email: TextEditingController::new(),
            tabs: TabController::new(3),
            menu: MenuController::new(),
            messenger: ScaffoldMessengerController::new(),
        }
    }

    fn say(&self, message: &str) {
        let messenger = self.messenger.clone();
        self.messenger
            .show_snack_bar(SnackBar::text(message).action(SnackBarAction::new(
                "Dismiss",
                move || {
                    let _ = messenger.hide_current_snack_bar();
                },
            )));
    }
}

/// A callback that stores the new value of a control.
fn store<T: Clone + PartialEq + 'static>(signal: &Signal<T>) -> impl Fn(T) + 'static {
    let signal = signal.clone();
    move |value| {
        signal.set(value);
    }
}

fn main() {
    let mut options = WindowOptions::new("Incular Material 3.47.1 gallery");
    options.initial_logical_size = Size::new(1180.0, 820.0);
    let gallery = Rc::new(Gallery::new());
    let themes =
        [Brightness::Light, Brightness::Dark].map(|brightness| Rc::new(ui::material(brightness)));

    let app = Application::new_with_options(options, move |cx| {
        let dark = gallery
            .dark
            .get()
            .unwrap_or_else(|| ui::brightness(cx) == Brightness::Dark);
        let [light_theme, dark_theme] = &themes;
        let theme = if dark { dark_theme } else { light_theme };
        let ui = Ui::with_theme(cx, theme.clone());
        let page = page(&gallery, &ui, cx.viewport().width, dark);
        MaterialApp::new(page)
            .theme_shared(light_theme.clone())
            .dark_theme_shared(dark_theme.clone())
            .theme_mode(if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            })
            .title("Incular Material gallery")
            .into()
    })
    .expect("valid Material gallery application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native Material gallery application");
}

fn page(gallery: &Gallery, ui: &Ui, width: f32, dark: bool) -> Widget {
    let group = gallery.group.get();
    let cards: Vec<Widget> = [
        (1, buttons(gallery, ui)),
        (2, selection(gallery, ui)),
        (1, feedback(gallery, ui)),
        (2, chips(gallery, ui)),
        (3, text_fields(gallery, ui)),
        (2, progress(gallery, ui)),
        (3, sliders(gallery, ui)),
        (4, tabs(gallery, ui)),
        (3, menus(gallery, ui)),
        (4, navigation_bar(gallery, ui)),
        (4, navigation_drawer(gallery, ui)),
    ]
    .into_iter()
    .filter(|(of, _)| group == 0 || group == *of)
    .map(|(_, card)| card)
    .collect();

    let content = if width >= TWO_COLUMNS {
        let mut columns = [Vec::new(), Vec::new()];
        for (index, card) in cards.into_iter().enumerate() {
            columns[index % 2].push(card);
        }
        Row::new(columns.map(|cards| Expanded::new(column(cards))))
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(16.0)
            .into()
    } else {
        column(cards)
    };
    let margin = if ui.compact { 16.0 } else { 24.0 };
    let scroll = SingleChildScrollView::new(Align::new(
        Alignment::TOP_CENTER,
        ConstrainedBox::new(
            Constraints::new(0.0, 1240.0, 0.0, f32::INFINITY),
            Padding::new(EdgeInsets::only(margin, 8.0, margin, 96.0), content),
        ),
    ));
    let body: Widget = if ui.compact {
        scroll.into()
    } else {
        Row::new([rail(gallery, ui, group), Expanded::new(scroll).into()])
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .into()
    };

    let mode = gallery.dark.clone();
    let toggle = IconButton::with_child(icons::icon(
        if dark { icons::SUN } else { icons::MOON },
        22.0,
        ui.colors.on_surface_variant,
    ))
    .tooltip(if dark { "Light theme" } else { "Dark theme" })
    .on_click(move || {
        mode.set(Some(!dark));
    });
    let created = gallery.clone();
    let mut scaffold = Scaffold::new(body)
        .app_bar(
            AppBar::new(
                Text::new("Material 3").style(
                    TextStyle::new()
                        .font_size(20.0)
                        .font_weight(FontWeight::W600),
                ),
            )
            .center_title(false)
            .action(toggle),
        )
        .floating_action_button(
            FloatingActionButton::new(icons::icon(
                icons::PLUS,
                24.0,
                ui.colors.on_primary_container,
            ))
            .tooltip("Create")
            .on_click(move || created.say("Project created")),
        );
    if ui.compact {
        scaffold = scaffold.background_color(ui.colors.surface);
    }
    // The page stays in the stack while the dialog is closed: moving it in and
    // out would build it anew and lose its state.
    let mut layers =
        vec![ScaffoldMessenger::with_controller(gallery.messenger.clone(), scaffold).into()];
    if gallery.dialog_open.get() {
        layers.push(dialog(gallery));
    }
    Stack::new(layers).into()
}

fn rail(gallery: &Gallery, ui: &Ui, group: usize) -> Widget {
    NavigationRail::new(GROUPS.map(|(label, icon)| {
        NavigationRailDestination::new(icons::icon(icon, 20.0, ui.colors.on_surface_variant), label)
            .selected_icon(icons::icon(icon, 20.0, ui.colors.primary))
    }))
    .extended(true)
    .min_extended_width(164.0)
    .selected_index(group)
    .on_destination_selected(store(&gallery.group))
    .into()
}

fn column(children: Vec<Widget>) -> Widget {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(16.0)
        .into()
}

/// An outlined card with a title.
fn card(ui: &Ui, title: &str, children: impl IntoIterator<Item = Widget>) -> Widget {
    let title = Text::new(title).style(
        TextStyle::new()
            .font_size(15.0)
            .font_weight(FontWeight::W600),
    );
    Card::outlined(
        Column::new(std::iter::once(title.into()).chain(children))
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(14.0),
    )
    .border(Border::new(1.0, ui.colors.outline_variant))
    .margin(EdgeInsets::ZERO)
    .padding(EdgeInsets::all(20.0))
    .into()
}

/// An icon in front of a button's label.
fn labelled(icon: &'static str, label: &str, color: Color) -> Widget {
    Row::new([
        icons::icon(icon, 18.0, color),
        Text::new(label).color(color).into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(8.0)
    .into()
}

fn wrap(children: impl IntoIterator<Item = Widget>) -> Widget {
    Wrap::new(children)
        .spacing(8.0)
        .run_spacing(4.0)
        .cross_axis_alignment(WrapCrossAlignment::Center)
        .into()
}

fn buttons(gallery: &Gallery, ui: &Ui) -> Widget {
    let say = |message: &'static str| {
        let gallery = gallery.clone();
        move || gallery.say(message)
    };
    card(
        ui,
        "Buttons",
        [
            wrap([
                ElevatedButton::new("Elevated")
                    .on_click(say("Elevated button"))
                    .into(),
                FilledButton::new("Filled")
                    .on_click(say("Filled button"))
                    .into(),
                FilledButton::tonal("Tonal")
                    .on_click(say("Tonal button"))
                    .into(),
                OutlinedButton::new("Outlined")
                    .on_click(say("Outlined button"))
                    .into(),
            ]),
            wrap([
                FilledButton::with_child(labelled(icons::SEND, "Send", ui.colors.on_primary))
                    .on_click(say("Message sent"))
                    .into(),
                FilledButton::tonal_with_child(labelled(
                    icons::DOWNLOAD,
                    "Download",
                    ui.colors.on_surface,
                ))
                .on_click(say("Download started"))
                .into(),
                TextButton::new("Text").on_click(say("Text button")).into(),
            ]),
            wrap([
                Widget::from(
                    FloatingActionButton::small(icons::icon(
                        icons::PLUS,
                        24.0,
                        ui.colors.on_primary_container,
                    ))
                    .tooltip("Add item")
                    .on_click(say("Item added")),
                ),
                FloatingActionButton::new(icons::icon(
                    icons::EDIT,
                    24.0,
                    ui.colors.on_primary_container,
                ))
                .tooltip("Edit")
                .on_click(say("Editing"))
                .into(),
                IconButton::with_child(icons::icon(
                    icons::HEART,
                    22.0,
                    ui.colors.on_surface_variant,
                ))
                .tooltip("Favorite")
                .on_click(say("Added to favorites"))
                .into(),
                IconButton::with_child(icons::icon(
                    icons::SHARE,
                    22.0,
                    ui.colors.on_surface_variant,
                ))
                .tooltip("Share")
                .on_click(say("Link copied"))
                .into(),
                IconButton::with_child(icons::icon(
                    icons::MORE,
                    22.0,
                    ui.colors.on_surface_variant,
                ))
                .tooltip("More")
                .on_click(say("No more actions"))
                .into(),
                FilledButton::new("Disabled").enabled(false).into(),
            ]),
        ],
    )
}

fn selection(gallery: &Gallery, ui: &Ui) -> Widget {
    let plan = |value: &str, title: &str, price: &str| -> Widget {
        RadioListTile::new(
            value.to_owned(),
            Some(gallery.plan.get()),
            Text::new(title.to_owned()),
        )
        .subtitle(Text::new(price.to_owned()))
        .selected(false)
        .on_changed(store(&gallery.plan))
        .into()
    };
    card(
        ui,
        "Selection",
        [Column::new([
            CheckboxListTile::new(gallery.remember.get(), Text::new("Remember settings"))
                .on_changed(store(&gallery.remember))
                .into(),
            SwitchListTile::new(gallery.notify.get(), Text::new("Enable notifications"))
                .on_changed(store(&gallery.notify))
                .into(),
            plan("monthly", "Billed monthly", "12 € per seat"),
            plan("yearly", "Billed yearly", "10 € per seat, save 17%"),
        ])
        .main_axis_size(MainAxisSize::Min)
        .into()],
    )
}

fn chips(gallery: &Gallery, ui: &Ui) -> Widget {
    let selected = gallery.size.get();
    let sizes = ["Small", "Medium", "Large"].map(|size| {
        let signal = gallery.size.clone();
        ChoiceChip::new(size, size == selected)
            .on_selected(move |_| {
                signal.set(size);
            })
            .into()
    });
    let action = gallery.clone();
    let removed = gallery.clone();
    card(
        ui,
        "Chips",
        [
            wrap(sizes),
            wrap([
                ActionChip::new("Action")
                    .on_pressed(move || action.say("Action chip"))
                    .into(),
                FilterChip::new("Available offline", gallery.offline.get())
                    .on_selected(store(&gallery.offline))
                    .into(),
                InputChip::new("ada@example.com")
                    .on_deleted(move || removed.say("Recipient removed"))
                    .into(),
            ]),
        ],
    )
}

fn progress(gallery: &Gallery, ui: &Ui) -> Widget {
    let value = gallery.progress.get();
    let signal = gallery.progress.clone();
    let opened = gallery.clone();
    card(
        ui,
        "Progress and lists",
        [
            LayoutBuilder::new(move |_, space| {
                LinearProgressIndicator::new()
                    .value(value)
                    .width(space.max_width())
                    .label("Uploading photos")
                    .into()
            })
            .into(),
            Row::new([
                Widget::from(CircularProgressIndicator::new().value(value)),
                Expanded::new(Text::new(format!("{:.0}% uploaded", value * 100.0))).into(),
                FilledButton::tonal("Advance")
                    .on_click(move || {
                        // Start over once the upload is complete.
                        let next = signal.get() + 0.1;
                        signal.set(if next > 1.05 { 0.0 } else { next.min(1.0) });
                    })
                    .into(),
            ])
            .spacing(16.0)
            .into(),
            ui.divider(),
            ListTile::new(Text::new("Material list tile"))
                .leading(icons::icon(
                    icons::IMAGE,
                    22.0,
                    ui.colors.on_surface_variant,
                ))
                .subtitle(Text::new("Updated 5 minutes ago"))
                .trailing(icons::icon(
                    icons::CHEVRON_RIGHT,
                    22.0,
                    ui.colors.on_surface_variant,
                ))
                .on_tap(move || opened.say("List tile"))
                .into(),
        ],
    )
}

fn text_fields(gallery: &Gallery, ui: &Ui) -> Widget {
    card(
        ui,
        "Text fields",
        [
            TextField::new(gallery.project.clone())
                .cursor_color(ui.colors.primary)
                .input_decoration(InputDecoration::new().label("Project name"))
                .into(),
            TextField::new(gallery.email.clone())
                .cursor_color(ui.colors.primary)
                .input_decoration(InputDecoration::new().hint("name@example.com"))
                .into(),
        ],
    )
}

fn sliders(gallery: &Gallery, ui: &Ui) -> Widget {
    let volume = gallery.volume.get();
    card(
        ui,
        "Sliders",
        [
            Row::new([
                Widget::from(Text::new("Volume")),
                Slider::new(volume)
                    .range(0.0, 1.0)
                    .divisions(Some(20))
                    .label("Volume")
                    .on_changed(store(&gallery.volume))
                    .into(),
                ui.muted(format!("{:.0}%", volume * 100.0)).into(),
            ])
            .spacing(16.0)
            .into(),
            RangeSlider::new(gallery.price.get())
                .range(0.0, 1.0)
                .on_changed(store(&gallery.price))
                .into(),
        ],
    )
}

fn menus(gallery: &Gallery, ui: &Ui) -> Widget {
    let created = gallery.clone();
    let mut fruits = DropdownButton::new(
        ["Apple", "Pear", "Plum"].map(|fruit| DropdownMenuItem::label(fruit).value(fruit)),
    )
    .hint(Text::new("Choose a fruit"))
    .on_changed(store(&gallery.fruit));
    if let Some(fruit) = gallery.fruit.get() {
        fruits = fruits.value(fruit);
    }
    card(
        ui,
        "Menus",
        [wrap([
            MenuAnchor::new([
                MenuItemButton::label("New")
                    .on_pressed(move || created.say("New document"))
                    .into(),
                Widget::from(MenuItemButton::label("Disabled").enabled(false)),
            ])
            .controller(gallery.menu.clone())
            .child(FilledButton::tonal("Menu"))
            .into(),
            PopupMenuButton::from_items([
                PopupMenuItem::label("Rename").value("rename"),
                PopupMenuItem::label("Duplicate").value("duplicate"),
            ])
            .child(TextButton::new("Popup menu"))
            .into(),
            SizedBox::new().width(180.0).child(fruits).into(),
        ])],
    )
}

fn feedback(gallery: &Gallery, ui: &Ui) -> Widget {
    let open = gallery.dialog_open.clone();
    let saved = gallery.clone();
    card(
        ui,
        "Feedback",
        [wrap([
            OutlinedButton::new("Dialog")
                .on_click(move || {
                    open.set(true);
                })
                .into(),
            OutlinedButton::new("SnackBar")
                .on_click(move || saved.say("Changes saved"))
                .into(),
            Tooltip::new("Three unread messages", {
                Badge::new("3").child(Padding::all(
                    6.0,
                    icons::icon(icons::MAIL, 22.0, ui.colors.on_surface_variant),
                ))
            })
            .into(),
        ])],
    )
}

fn dialog(gallery: &Gallery) -> Widget {
    let close = |signal: &Signal<bool>| {
        let signal = signal.clone();
        move || {
            signal.set(false);
        }
    };
    let open = &gallery.dialog_open;
    let barrier =
        GestureDetector::new(Container::new().color(Color::rgba(0, 0, 0, 110))).on_tap(close(open));
    let dialog = AlertDialog::new()
        .title_text("Discard draft?")
        .content(Text::new("The changes since your last save will be lost."))
        .action(TextButton::new("Cancel").on_click(close(open)))
        .action(FilledButton::new("Discard").on_click(close(open)))
        .semantic_label("Discard draft");
    Stack::new([
        Widget::from(Positioned::fill(barrier)),
        Center::new(dialog).into(),
    ])
    .into()
}

fn tabs(gallery: &Gallery, ui: &Ui) -> Widget {
    let pages = [
        "12 open tasks, 3 due this week",
        "28 files, 146 MB in total",
        "Ada, Grace and Linus can edit",
    ];
    // Tab bars and their pages fill the width; inside a scrolling page they
    // need a fixed height.
    card(
        ui,
        "Tabs",
        [
            TabBar::new([
                Tab::text("Overview"),
                Tab::text("Files"),
                Tab::text("People"),
            ])
            .controller(gallery.tabs.clone())
            .into(),
            SizedBox::new()
                .height(44.0)
                .child(
                    TabBarView::new(pages.map(|page| Center::new(ui.muted(page))))
                        .controller(gallery.tabs.clone()),
                )
                .into(),
        ],
    )
}

const PAGES: [(&str, &str); 3] = [
    ("Home", icons::HOME),
    ("Saved", icons::BOOKMARK),
    ("Account", icons::USER),
];

fn navigation_bar(gallery: &Gallery, ui: &Ui) -> Widget {
    let destinations = PAGES.map(|(label, icon)| {
        NavigationDestination::new(icons::icon(icon, 22.0, ui.colors.on_surface_variant), label)
            .selected_icon(icons::icon(icon, 22.0, ui.colors.primary))
    });
    card(
        ui,
        "Navigation bar",
        [NavigationBar::new(destinations)
            .selected_index(gallery.destination.get())
            .on_destination_selected(store(&gallery.destination))
            .into()],
    )
}

fn navigation_drawer(gallery: &Gallery, ui: &Ui) -> Widget {
    let destinations = PAGES.map(|(label, icon)| {
        NavigationDrawerDestination::new(
            icons::icon(icon, 20.0, ui.colors.on_surface_variant),
            label,
        )
        .selected_icon(icons::icon(icon, 20.0, ui.colors.primary))
    });
    let drawer = NavigationDrawer::new(destinations)
        .width(280.0)
        .selected_index(gallery.destination.get())
        .on_destination_selected(store(&gallery.destination));
    card(
        ui,
        "Navigation drawer",
        [Align::new(Alignment::CENTER_LEFT, drawer)
            .height_factor(1.0)
            .into()],
    )
}
