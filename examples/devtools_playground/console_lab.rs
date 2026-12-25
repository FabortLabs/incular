//! Section 8: application log messages sent to the DevTools Console.
use super::theme::*;
use super::ui::Ui;
use incular::controls_prelude::{Button, PrimaryButton};
use incular::devtools::{LogLevel, log};
use incular::prelude::*;

const TARGET: &str = "playground::console";

#[derive(Clone)]
pub struct ConsoleLab {
    pub sent: Signal<u32>,
}

impl ConsoleLab {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Default for ConsoleLab {
    fn default() -> Self {
        Self {
            sent: Signal::new(0),
        }
    }
}

/// Logs `count` numbered messages of `level` and returns how many were sent.
pub fn emit(level: LogLevel, label: &str, count: u32) -> u32 {
    for index in 1..=count {
        log(level, TARGET, format!("{label} #{index}"));
    }
    count
}

pub fn view(ui: &Ui, lab: &ConsoleLab) -> Widget {
    let send = |label: &'static str, level: LogLevel, count: u32| {
        let sent = lab.sent.clone();
        move || {
            let count = emit(level, label, count);
            sent.update(|total| *total += count);
        }
    };
    let button = |label: &'static str, level: LogLevel, count: u32| {
        Button::new(label)
            .on_click(send(label, level, count))
            .into()
    };
    let buttons = ui.section(
        "Send log messages",
        "Each button calls incular::devtools::log.",
        ui.stack([
            ui.flow([
                PrimaryButton::new("Log info")
                    .on_click(send("Log info", LogLevel::Info, 1))
                    .into(),
                button("Log warning", LogLevel::Warn, 1),
                button("Log error", LogLevel::Error, 1),
                button("Log burst (100)", LogLevel::Debug, 100),
            ]),
            ui.muted(format!("Sent {} messages", lab.sent.get())).into(),
        ]),
    );
    let about = ui.section(
        "How it works",
        "Any thread can log.",
        ui.body(
            "Records wait in a queue of 1024 entries of up to 4 KiB each; when it is full, the \
             oldest go first. The desktop host forwards them to DevTools. Without the devtools \
             feature they are discarded.",
        ),
    );
    page(
        ui,
        "Console",
        "Log application messages into the DevTools Console.",
        vec![buttons, about],
    )
}
