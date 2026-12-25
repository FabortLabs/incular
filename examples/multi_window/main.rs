//! Several native windows, each with its own widget tree, that share one
//! Signal, the Tokio runtime and the GPU device. Close and reopen the
//! auxiliary windows to exercise generation checks and independent
//! environments.

use incular::material::{FilledButton, OutlinedButton};
use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let count = Signal::new(0_u32);
    let mut options = WindowOptions::new("Multiple windows");
    options.initial_logical_size = Size::new(720.0, 580.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let opener = cx
            .window_opener()
            .expect("application owns a window opener");
        let shared = count.clone();
        let counters = opener.clone();
        let open_counter = move || {
            let count = shared.clone();
            let _ = counters.open_window_with(
                WindowOptions {
                    title: "Shared Counter".into(),
                    initial_logical_size: Size::new(420.0, 260.0),
                    ..WindowOptions::default()
                },
                move |cx| counter_window(&Ui::new(cx), &count),
            );
        };
        let shared = count.clone();
        let open_inspector = move || {
            let count = shared.clone();
            let _ = opener.open_window_with(
                WindowOptions {
                    title: "Window Inspector".into(),
                    initial_logical_size: Size::new(460.0, 320.0),
                    ..WindowOptions::default()
                },
                move |cx| inspector_window(cx, &count),
            );
        };
        ui.page(
            "Multiple windows",
            "Every window has its own widgets and reads the same count.",
            [
                ui.section(
                    "Shared count",
                    "All open windows change together.",
                    ui.stack([
                        ui.heading(count.get().to_string()).into(),
                        ui.flow([increment("Increment shared count", &count)]),
                    ]),
                ),
                ui.section(
                    "Windows",
                    "Close them in any order and open them again.",
                    ui.flow([
                        OutlinedButton::new("Open Counter Window")
                            .on_click(open_counter)
                            .into(),
                        OutlinedButton::new("Open Inspector Window")
                            .on_click(open_inspector)
                            .into(),
                    ]),
                ),
            ],
        )
    })
    .expect("valid multi-window application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native multi-window application");
}

fn increment(label: &str, count: &Signal<u32>) -> Widget {
    let count = count.clone();
    FilledButton::new(label)
        .on_click(move || count.update(|value| *value += 1))
        .into()
}

fn counter_window(ui: &Ui, count: &Signal<u32>) -> Widget {
    ui.app(Padding::all(
        24.0,
        ui.stack([
            ui.muted("Shared count").into(),
            ui.heading(count.get().to_string()).into(),
            ui.flow([increment("Increment", count)]),
        ]),
    ))
}

fn inspector_window(cx: &BuildContext, count: &Signal<u32>) -> Widget {
    let ui = Ui::new(cx);
    let size = cx.viewport();
    ui.app(Padding::all(
        24.0,
        ui.stack([
            ui.title("This window").into(),
            ui.fact(
                "Logical size",
                format!("{:.0} × {:.0}", size.width, size.height),
            ),
            ui.fact("Scale", format!("{:.2}", cx.scale_factor())),
            ui.fact("Brightness", format!("{:?}", cx.brightness())),
            ui.divider(),
            ui.fact("Shared count", count.get().to_string()),
        ]),
    ))
}
