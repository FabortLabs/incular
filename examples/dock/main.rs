//! A small editor whose panes dock.
//!
//! Drag a tab to reorder it, onto another group to join it, or to a side to
//! split. Drag it out of the window to tear it off, and close that window or
//! drag its tab back to dock it again. The toolbar opens and closes panes,
//! saves the arrangement as one line of text and restores it.

use std::{fmt, str::FromStr};

use incular::controls::dock::{DockArea, DockController, DockLayout, DockNode, FloatMode, Pane};
use incular::controls::prelude::*;
use incular::prelude::{
    Application, Brightness, BuildContext, Builder, Center, Column, Container, CrossAxisAlignment,
    DefaultTextStyle, Directionality, EdgeInsets, Expanded, GestureDetector, ListView, Padding,
    Row, SafeArea, Signal, SingleChildScrollView, Size, SizedBox, Text, TextDirection, Widget,
    WindowOptions, Wrap,
};
use incular::widgets::{HitTestBehavior, internal::TextEditingController};
use ui_icons as icons;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/icons.rs"]
mod ui_icons;

const FILES: [(&str, &str); 4] = [
    (
        "main.rs",
        "use app::Window;\n\nfn main() {\n    let window = Window::new(\"Dock\");\n    window.show();\n}\n",
    ),
    (
        "layout.rs",
        "/// A pane is somewhere in here at most once.\npub struct Layout {\n    root: Option<Node>,\n    floating: Vec<Floating>,\n}\n",
    ),
    (
        "theme.rs",
        "pub const ACCENT: Color = Color::rgb(40, 110, 230);\npub const TAB_HEIGHT: f32 = 34.0;\n",
    ),
    (
        "README.md",
        "# Dock\n\nDrag a tab to a side of a pane to split it.\nDrag it out of the window to tear it off.\n",
    ),
];

/// The names of the panes. Tools exist once; every file has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Item {
    Files,
    Outline,
    Terminal,
    Notes,
    File(usize),
}

const TOOLS: [(Item, &str, &str); 4] = [
    (Item::Files, "Files", icons::FOLDER),
    (Item::Outline, "Outline", icons::LIST),
    (Item::Terminal, "Terminal", icons::TERMINAL),
    (Item::Notes, "Notes", icons::EDIT),
];

impl Item {
    fn title(self) -> &'static str {
        match self {
            Self::File(index) => FILES[index].0,
            tool => {
                let found = TOOLS.iter().find(|(item, ..)| *item == tool);
                found.expect("every tool is in the list").1
            }
        }
    }

    fn icon(self) -> &'static str {
        let found = TOOLS.iter().find(|(item, ..)| *item == self);
        found.map_or(icons::FILE, |(.., icon)| icon)
    }
}

/// How a saved layout names a pane.
impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.title())
    }
}

impl FromStr for Item {
    type Err = ();

    fn from_str(name: &str) -> Result<Self, ()> {
        let tools = TOOLS.iter().map(|(item, ..)| *item);
        let mut all = tools.chain((0..FILES.len()).map(Self::File));
        all.find(|item| item.title() == name).ok_or(())
    }
}

fn initial_layout() -> DockLayout<Item> {
    DockLayout::new(DockNode::row([
        DockNode::pane(Item::Files),
        DockNode::column([
            DockNode::tabs([Item::File(0), Item::File(1), Item::File(2)]).weight(2.4),
            DockNode::tabs([Item::Terminal, Item::Notes]),
        ])
        .weight(3.6),
        DockNode::pane(Item::Outline),
    ]))
}

/// What the panes share. A torn-off window reads the same signals and
/// controllers, so nothing is lost on the way.
#[derive(Clone)]
struct Editor {
    dock: DockController<Item>,
    /// `None` follows the system.
    dark: Signal<Option<bool>>,
    /// Phones and browsers always float panes in the page. This tries it on
    /// a desktop.
    in_page: Signal<bool>,
    saved: Signal<Option<String>>,
    builds: Signal<u32>,
    notes: TextEditingController,
}

fn main() {
    let mut options = WindowOptions::new("Dock");
    options.initial_logical_size = Size::new(1180.0, 740.0);
    let editor = Editor {
        dock: DockController::new(initial_layout()),
        dark: Signal::new(None),
        in_page: Signal::new(false),
        saved: Signal::new(None),
        builds: Signal::new(0),
        notes: TextEditingController::with_text("Drag this tab out of the window."),
    };
    let app = Application::new_with_options(options, move |cx| {
        let editor = editor.clone();
        let dark = editor.dark.get().unwrap_or_else(|| system_is_dark(cx));
        let theme = if dark {
            ControlTheme::dark()
        } else {
            ControlTheme::light()
        };
        let page = Column::new([
            Widget::from(Builder::new({
                let (editor, theme) = (editor.clone(), theme.clone());
                move |_| toolbar(&editor, &theme, dark)
            })),
            Expanded::new(Builder::new({
                let editor = editor.clone();
                move |_| area(&editor)
            }))
            .into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        let page = Container::with_child(SafeArea::new(page)).color(theme.colors.surface_variant);
        let body = DefaultTextStyle::new(theme.typography.body.clone(), page);
        Directionality::new(TextDirection::Ltr, ControlThemeScope::new(theme, body)).into()
    })
    .expect("valid dock application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native dock application");
}

/// The system brightness, unless `INCULAR_EXAMPLE_THEME` overrides it.
fn system_is_dark(cx: &BuildContext) -> bool {
    match std::env::var("INCULAR_EXAMPLE_THEME").as_deref() {
        Ok(theme) => theme == "dark",
        Err(_) => cx.brightness() == Brightness::Dark,
    }
}

fn area(editor: &Editor) -> Widget {
    let mode = if editor.in_page.get() {
        FloatMode::InPage
    } else {
        FloatMode::Windows
    };
    let editor = editor.clone();
    DockArea::new(editor.dock.clone(), move |item: &Item| {
        let content = match *item {
            Item::Files => files(&editor),
            Item::Outline => themed(outline),
            Item::Terminal => terminal(editor.builds.clone()),
            Item::Notes => notes(&editor),
            Item::File(index) => themed(move |theme| source(theme, FILES[index].1)),
        };
        Pane::new(item.title(), content)
            .icon(icons::themed(item.icon()))
            .min_size(Size::new(140.0, 60.0))
    })
    .float_mode(mode)
    .empty(Center::new(Text::new("Open a pane from the toolbar.")))
    .into()
}

fn toolbar(editor: &Editor, theme: &ControlTheme, is_dark: bool) -> Widget {
    let mut row: Vec<Widget> = Vec::new();
    for (item, title, _) in TOOLS {
        let dock = editor.dock.clone();
        row.push(
            GhostButton::new(if dock.is_open(&item) {
                format!("Hide {title}")
            } else {
                format!("Show {title}")
            })
            .on_click(move || dock.toggle(item))
            .into(),
        );
    }
    let action =
        |label: &str, run: Box<dyn Fn()>| -> Widget { Button::new(label).on_click(run).into() };
    let (dock, saved) = (editor.dock.clone(), editor.saved.clone());
    row.push(action(
        "Save layout",
        Box::new(move || {
            saved.set(Some(dock.layout().to_string()));
        }),
    ));
    if let Some(text) = editor.saved.get() {
        let dock = editor.dock.clone();
        row.push(action(
            "Restore layout",
            Box::new(move || dock.set_layout(text.parse().expect("this app saved it"))),
        ));
    }
    let dock = editor.dock.clone();
    row.push(action("Reset", Box::new(move || dock.reset())));
    let in_page = editor.in_page.clone();
    row.push(action(
        if in_page.get() {
            "Float in windows"
        } else {
            "Float in page"
        },
        Box::new(move || {
            in_page.set(!in_page.get());
        }),
    ));
    let dark = editor.dark.clone();
    row.push(action(
        if is_dark { "Light" } else { "Dark" },
        Box::new(move || {
            dark.set(Some(!is_dark));
        }),
    ));
    Container::with_child(Wrap::new(row).spacing(6.0).run_spacing(6.0))
        .padding(EdgeInsets::all(8.0))
        .color(theme.colors.surface_variant)
        .into()
}

/// A list of files. Pressing one opens it, or shows it where it is.
fn files(editor: &Editor) -> Widget {
    let rows = FILES.iter().enumerate().map(|(index, (name, _))| {
        let dock = editor.dock.clone();
        let row = Row::new([
            Widget::from(icons::themed(icons::FILE).size(16.0)),
            Text::new(*name).into(),
        ])
        .spacing(8.0);
        Widget::from(
            GestureDetector::new(Padding::new(EdgeInsets::symmetric(8.0, 6.0), row))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || dock.open(Item::File(index))),
        )
    });
    ListView::new(rows.collect::<Vec<_>>())
        .padding(EdgeInsets::all(6.0))
        .into()
}

/// Builds with the control theme, which torn-off windows have too.
fn themed(build: impl Fn(&ControlTheme) -> Widget + 'static) -> Widget {
    Builder::new(move |context| build(&current_control_theme(context))).into()
}

/// A file. Its scroll offset stays with the pane while that moves around.
fn source(theme: &ControlTheme, text: &'static str) -> Widget {
    let numbers = (1..=text.lines().count())
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let style = theme.typography.monospace.clone();
    let muted = style.clone().color(theme.colors.foreground_muted);
    SingleChildScrollView::new(Padding::all(
        12.0,
        Row::new([
            Text::new(numbers).style(muted).into(),
            Widget::from(SizedBox::new().width(16.0)),
            Expanded::new(Text::new(text).style(style)).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start),
    ))
    .into()
}

fn outline(theme: &ControlTheme) -> Widget {
    let kind = theme
        .typography
        .monospace
        .clone()
        .color(theme.colors.accent);
    let rows = [
        ("fn", "main"),
        ("struct", "Layout"),
        ("const", "ACCENT"),
        ("const", "TAB_HEIGHT"),
    ]
    .map(|(word, name)| {
        Row::new([
            Text::new(word).style(kind.clone()),
            Text::new(name).style(theme.typography.monospace.clone()),
        ])
        .spacing(8.0)
    });
    Padding::all(
        12.0,
        Column::new(rows)
            .spacing(8.0)
            .cross_axis_alignment(CrossAxisAlignment::Start),
    )
    .into()
}

fn terminal(count: Signal<u32>) -> Widget {
    themed(move |theme| {
        let builds = count.get();
        let mut lines = String::from("$ cargo run\n");
        for build in 1..=builds {
            lines += &format!("   Finished build {build}\n");
        }
        let count = count.clone();
        let output = GestureDetector::new(Padding::all(
            12.0,
            Text::new(lines + "Click to build again").style(theme.typography.monospace.clone()),
        ))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move || count.update(|builds| *builds += 1));
        output.into()
    })
}

fn notes(editor: &Editor) -> Widget {
    Padding::all(8.0, TextArea::new(editor.notes.clone())).into()
}
