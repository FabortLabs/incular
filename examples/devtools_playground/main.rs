//! A single app that exercises every part of Incular DevTools: overlays, FPS,
//! animation speed, property editing, semantics, layers, caches and signals.
//!
//! ```text
//! cargo run -p incular-devtools-playground-example --features devtools
//! ```
//!
//! Start it with `INCULAR_DEVTOOLS=1` (agent only) or `--devtools` (which also
//! opens a DevTools window). Without the `devtools` feature it still runs as an
//! ordinary demo, but the named signals are not registered.
use incular::prelude::*;

pub mod console_lab;
mod editable;
mod jank;
mod layout_lab;
mod motion;
mod semantics_lab;
mod signals_lab;
mod text_lab;
mod theme;
#[path = "../ui/mod.rs"]
mod ui;

use ui::{Ui, icons};

/// One page of the playground, selected from the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Motion,
    Jank,
    Editable,
    Signals,
    Layout,
    Text,
    Semantics,
    Console,
}

impl Section {
    pub const ALL: [Self; 8] = [
        Self::Motion,
        Self::Jank,
        Self::Editable,
        Self::Signals,
        Self::Layout,
        Self::Text,
        Self::Semantics,
        Self::Console,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Motion => "Live motion",
            Self::Jank => "Jank lab",
            Self::Editable => "Editable widgets",
            Self::Signals => "Signals",
            Self::Layout => "Layout & scroll",
            Self::Text => "Text",
            Self::Semantics => "Semantics",
            Self::Console => "Console",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Motion => icons::PLAY,
            Self::Jank => icons::BUG,
            Self::Editable => icons::EDIT,
            Self::Signals => icons::BOLT,
            Self::Layout => icons::GRID,
            Self::Text => icons::FILE,
            Self::Semantics => icons::EYE,
            Self::Console => icons::TERMINAL,
        }
    }
}

/// Everything the sections keep alive between rebuilds.
#[derive(Clone)]
struct Playground {
    section: Signal<Section>,
    motion: motion::Motion,
    jank: jank::Jank,
    signals: signals_lab::Signals,
    text: text_lab::TextLab,
    semantics: semantics_lab::SemanticsLab,
    console: console_lab::ConsoleLab,
}

impl Playground {
    fn new(section: Section) -> Self {
        Self {
            section: Signal::new(section),
            motion: motion::Motion::new(),
            jank: jank::Jank::new(),
            signals: signals_lab::Signals::new(),
            text: text_lab::TextLab::new(),
            semantics: semantics_lab::SemanticsLab::new(),
            console: console_lab::ConsoleLab::new(),
        }
    }

    fn page(&self, ui: &Ui, section: Section) -> Widget {
        match section {
            Section::Motion => motion::view(ui, &self.motion),
            Section::Jank => jank::view(ui, &self.jank),
            Section::Editable => editable::view(ui),
            Section::Signals => signals_lab::view(ui, &self.signals),
            Section::Layout => layout_lab::view(ui),
            Section::Text => text_lab::view(ui, &self.text),
            Section::Semantics => semantics_lab::view(ui, &self.semantics),
            Section::Console => console_lab::view(ui, &self.console),
        }
    }
}

fn root(ui: &Ui, playground: &Playground) -> Widget {
    let current = playground.section.get();
    let items = Section::ALL.map(|section| {
        let selected = playground.section.clone();
        ui.nav_item(
            section.icon(),
            section.title(),
            section == current,
            move || {
                selected.set(section);
            },
        )
    });
    let side = ui.side("DevTools playground", [("Sections", items.into())]);
    ui.shell(side, playground.page(ui, current))
}

/// Builds the playground opened on `section`.
pub fn build_app_at(section: Section) -> Application {
    let mut options = WindowOptions::new("Incular DevTools Playground");
    options.initial_logical_size = Size::new(1120., 760.);
    let playground = Playground::new(section);
    Application::new_with_options(options, move |cx| root(&Ui::new(cx), &playground))
        .expect("valid devtools playground application")
}

/// `INCULAR_PLAYGROUND_SECTION=jank` (any title word, case-insensitive) opens that page.
fn initial_section() -> Section {
    let wanted = std::env::var("INCULAR_PLAYGROUND_SECTION")
        .unwrap_or_default()
        .to_lowercase();
    Section::ALL
        .into_iter()
        .find(|section| !wanted.is_empty() && section.title().to_lowercase().starts_with(&wanted))
        .unwrap_or(Section::Motion)
}

/// `INCULAR_PLAYGROUND_LOG_DEMO=1` logs a message from a background thread
/// every two seconds, to watch the Console without clicking.
fn spawn_log_demo() {
    if std::env::var_os("INCULAR_PLAYGROUND_LOG_DEMO").is_none() {
        return;
    }
    std::thread::spawn(|| {
        let mut tick = 0_u32;
        loop {
            tick = tick.wrapping_add(1);
            incular::devtools::log(
                incular::devtools::LogLevel::Info,
                "playground::demo",
                format!("background heartbeat {tick}"),
            );
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

fn main() {
    incular::devtools::log(
        incular::devtools::LogLevel::Info,
        "playground",
        "DevTools playground started",
    );
    spawn_log_demo();
    incular::run(build_app_at(initial_section())).expect("native devtools playground");
}
