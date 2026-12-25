//! Public-API-only Material workbench.
//!
//! A small application rather than a test fixture. It keeps the common
//! controls visible at once, so keyboard, pointer, popup, tab, dialog,
//! snackbar and theme changes can be exercised by hand.

use incular::material::{
    AlertDialog, AppBar, CheckboxListTile, Drawer, ElevatedButton, FilledButton,
    FloatingActionButton, IconButton, InputDecoration, MaterialApp, MenuAnchor, MenuController,
    MenuItemButton, NavigationBar, NavigationDestination, NavigationDrawer,
    NavigationDrawerDestination, RangeSlider, RangeValues, Scaffold, ScaffoldMessenger,
    ScaffoldMessengerController, Slider, SnackBar, SnackBarAction, SubmenuButton, SwitchListTile,
    Tab, TabBar, TabBarView, TabController, TextField, ThemeMode,
};
use incular::prelude::*;
use std::{rc::Rc, time::Duration};
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Windows at least this wide show the cards in two columns.
const TWO_COLUMNS: f32 = 820.0;

const PLACES: [(&str, &str); 3] = [
    ("Home", icons::HOME),
    ("Search", icons::SEARCH),
    ("Settings", icons::SETTINGS),
];

struct Workbench {
    /// `None` follows the system, `Some` keeps the chosen mode.
    dark: Signal<Option<bool>>,
    drawer_open: Signal<bool>,
    dialog_open: Signal<bool>,
    shared: Signal<bool>,
    volume: Signal<f32>,
    hours: Signal<RangeValues>,
    place: Signal<usize>,
    project: TextEditingController,
    tabs: TabController,
    menu: MenuController,
    messenger: ScaffoldMessengerController,
}

impl Workbench {
    fn new() -> Self {
        Self {
            dark: Signal::new(None),
            drawer_open: Signal::new(false),
            dialog_open: Signal::new(false),
            shared: Signal::new(true),
            volume: Signal::new(0.35),
            hours: Signal::new(RangeValues::new(0.2, 0.8)),
            place: Signal::new(0),
            project: TextEditingController::with_text("Harbor walk"),
            tabs: TabController::new(3),
            menu: MenuController::new(),
            messenger: ScaffoldMessengerController::new(),
        }
    }

    fn page(&self, ui: &Ui, width: f32) -> Widget {
        let left = [self.feedback(ui), self.settings(ui)];
        let right = [self.menus_and_tabs(ui), self.project(ui)];
        let cards = if width < TWO_COLUMNS {
            column(left.into_iter().chain(right))
        } else {
            Row::new([left, right].map(|cards| Expanded::new(column(cards))))
                .cross_axis_alignment(CrossAxisAlignment::Start)
                .spacing(16.0)
                .into()
        };
        let margin = if ui.compact { 16.0 } else { 24.0 };
        let body = SingleChildScrollView::new(Align::new(
            Alignment::TOP_CENTER,
            ConstrainedBox::new(
                Constraints::new(0.0, 1080.0, 0.0, f32::INFINITY),
                // The space at the end keeps the last card clear of "Create".
                Padding::new(EdgeInsets::only(margin, 8.0, margin, 96.0), cards),
            ),
        ));

        let dark = ui.is_dark();
        let mode = self.dark.clone();
        let toggle =
            IconButton::with_child(ui.icon(if dark { icons::SUN } else { icons::MOON }, 22.0))
                .tooltip(if dark {
                    "Use light theme"
                } else {
                    "Use dark theme"
                })
                .on_click(move || {
                    mode.set(Some(!dark));
                });
        let drawer = self.drawer_open.clone();
        let app_bar = AppBar::new(
            Text::new("Workbench").style(
                TextStyle::new()
                    .font_size(20.0)
                    .font_weight(FontWeight::W600),
            ),
        )
        .center_title(false)
        .leading(
            IconButton::with_child(ui.icon(icons::MENU, 22.0))
                .tooltip("Open drawer")
                .on_click(move || {
                    drawer.set(true);
                }),
        )
        .actions([toggle]);
        let scaffold = Scaffold::new(body)
            .background_color(ui.canvas)
            .app_bar(app_bar)
            .floating_action_button(FloatingActionButton::extended("Create"));

        let page = self.drawer(ui, scaffold.into());

        // The page stays in the stack while the dialog is closed, so it keeps
        // its state.
        let mut layers =
            vec![ScaffoldMessenger::with_controller(self.messenger.clone(), page).into()];
        if self.dialog_open.get() {
            layers.push(self.dialog());
        }
        Stack::new(layers).into()
    }

    fn feedback(&self, ui: &Ui) -> Widget {
        let messenger = self.messenger.clone();
        let snackbar = move || {
            let hide = messenger.clone();
            messenger.show_snack_bar(
                SnackBar::text("Changes saved")
                    .duration(Duration::from_secs(3))
                    .action(SnackBarAction::new("Dismiss", move || {
                        let _ = hide.hide_current_snack_bar();
                    })),
            );
        };
        ui.section(
            "Feedback",
            "A message that leaves by itself, and one that waits.",
            ui.flow([
                FilledButton::new("Show snackbar").on_click(snackbar).into(),
                ElevatedButton::new("Open dialog")
                    .on_click(set(&self.dialog_open, true))
                    .into(),
            ]),
        )
    }

    fn settings(&self, ui: &Ui) -> Widget {
        let volume = self.volume.get();
        let slider = |label: &str, slider: Widget| {
            Row::new([Widget::from(Expanded::new(ui.body(label))), slider])
                .spacing(16.0)
                .into()
        };
        ui.section(
            "Settings",
            "The checkbox and the switch share one value.",
            ui.stack([
                Column::new([
                    Widget::from(
                        CheckboxListTile::new(self.shared.get(), Text::new("Share with the team"))
                            .content_padding(EdgeInsets::ZERO)
                            .on_changed(store(&self.shared)),
                    ),
                    SwitchListTile::new(self.shared.get(), Text::new("Notify the team"))
                        .content_padding(EdgeInsets::ZERO)
                        .on_changed(store(&self.shared))
                        .into(),
                ])
                .main_axis_size(MainAxisSize::Min)
                .into(),
                slider(
                    "Volume",
                    Slider::new(volume).on_changed(store(&self.volume)).into(),
                ),
                slider(
                    "Quiet hours",
                    RangeSlider::new(self.hours.get())
                        .range(0.0, 1.0)
                        .on_changed(store(&self.hours))
                        .into(),
                ),
            ]),
        )
    }

    fn menus_and_tabs(&self, ui: &Ui) -> Widget {
        let menu = MenuAnchor::new([
            Widget::from(
                MenuItemButton::label("New document").on_pressed(|| println!("new document")),
            ),
            MenuItemButton::label("Disabled item").enabled(false).into(),
            SubmenuButton::new(
                Text::new("More"),
                vec![Widget::from(MenuItemButton::label("Preferences"))],
            )
            .into(),
        ])
        .controller(self.menu.clone())
        .child(FilledButton::tonal("Open menu"));
        let pages = [
            "Three of five tasks are done.",
            "The last change was five minutes ago.",
            "Two people can edit this project.",
        ];
        ui.section(
            "Menus and tabs",
            "A menu with a submenu, and three pages.",
            ui.stack([
                ui.flow([menu.into()]),
                TabBar::new(["Overview", "Activity", "People"].map(Tab::text))
                    .controller(self.tabs.clone())
                    .into(),
                // A scroll view gives its child no height, and pages need one.
                SizedBox::new()
                    .height(48.0)
                    .child(
                        TabBarView::new(pages.map(|page| Center::new(ui.body(page))))
                            .controller(self.tabs.clone()),
                    )
                    .into(),
            ]),
        )
    }

    fn project(&self, ui: &Ui) -> Widget {
        let places = PLACES.map(|(label, icon)| {
            NavigationDestination::new(ui.icon(icon, 22.0), label).selected_icon(icons::icon(
                icon,
                22.0,
                ui.colors.primary,
            ))
        });
        ui.section(
            "Form and navigation",
            "The bar and the drawer show the same place.",
            ui.stack([
                TextField::new(self.project.clone())
                    .cursor_color(ui.colors.primary)
                    .input_decoration(InputDecoration::new().label("Project name"))
                    .into(),
                NavigationBar::new(places)
                    .selected_index(self.place.get())
                    .on_destination_selected(store(&self.place))
                    .into(),
            ]),
        )
    }

    /// `page` with the drawer that slides over it.
    fn drawer(&self, ui: &Ui, page: Widget) -> Widget {
        let places =
            PLACES.map(|(label, icon)| {
                NavigationDrawerDestination::new(ui.icon(icon, 20.0), label)
                    .selected_icon(icons::icon(icon, 20.0, ui.colors.primary))
            });
        let open = self.drawer_open.get();
        let mut layers = vec![page];
        if open {
            layers.push(barrier(&self.drawer_open));
        }
        Drawer::new()
            .open(open)
            .modal(false)
            .panel(
                NavigationDrawer::new(places)
                    .header(Padding::all(16.0, ui.title("Workbench")))
                    .selected_index(self.place.get())
                    .on_destination_selected(store(&self.place)),
            )
            .child(Stack::new(layers))
            .into()
    }

    fn dialog(&self) -> Widget {
        let dialog = AlertDialog::new()
            .title_text("Archive the project?")
            .content(Text::new("You can restore it for 30 days."))
            .action(FilledButton::tonal("Close dialog").on_click(set(&self.dialog_open, false)))
            .semantic_label("Workbench dialog");
        Stack::new([barrier(&self.dialog_open), Center::new(dialog).into()]).into()
    }
}

fn main() {
    let mut options = WindowOptions::new("Incular Material workbench");
    options.initial_logical_size = Size::new(1080.0, 720.0);
    let workbench = Workbench::new();
    let themes = [Brightness::Light, Brightness::Dark].map(ui::theme);
    let app = Application::new_with_options(options, move |cx| {
        let dark = workbench
            .dark
            .get()
            .unwrap_or_else(|| ui::brightness(cx) == Brightness::Dark);
        let [light_theme, dark_theme] = &themes;
        let theme = if dark { dark_theme } else { light_theme };
        let page = workbench.page(&Ui::with_theme(cx, theme.clone()), cx.viewport().width);
        MaterialApp::new(page)
            .theme_shared(Rc::clone(light_theme))
            .dark_theme_shared(Rc::clone(dark_theme))
            .theme_mode(if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            })
            .title("Incular Material workbench")
            .into()
    })
    .expect("valid Material workbench application");

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native Material workbench application");
}

/// A callback that stores the new value of a control.
fn store<T: Clone + PartialEq + 'static>(signal: &Signal<T>) -> impl Fn(T) + 'static {
    let signal = signal.clone();
    move |value| {
        signal.set(value);
    }
}

/// A callback that sets `signal` to `value`.
fn set(signal: &Signal<bool>, value: bool) -> impl Fn() + 'static {
    let signal = signal.clone();
    move || {
        signal.set(value);
    }
}

/// Dims the page behind a layer; a press closes the layer.
fn barrier(open: &Signal<bool>) -> Widget {
    let shade = Container::new().color(Color::rgba(0, 0, 0, 110));
    Positioned::fill(GestureDetector::new(shade).on_tap(set(open, false))).into()
}

fn column(children: impl IntoIterator<Item = Widget>) -> Widget {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(16.0)
        .into()
}
