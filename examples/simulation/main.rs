//! A live in-process simulator: semantic mouse input, keyboard input, and a
//! rendered application-frame capture, without using the host mouse/keyboard.
//!
//! The simulator blocks a second thread on UI replies, so a browser page,
//! which has only the UI thread, shows the application without the driver.

use incular::material::FilledButton;
use incular::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use incular::testing::{Simulation, SimulationError};
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, path::Path};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

#[cfg(not(target_arch = "wasm32"))]
const DRIVER_NOTE: &str = "Another thread types into the field and clicks the button.";
#[cfg(target_arch = "wasm32")]
const DRIVER_NOTE: &str = "The driver needs a second thread, so use the page yourself here.";

fn main() {
    let count = Signal::new(0_u32);
    let input = TextEditingController::new();
    let focus = FocusNode::new();

    let mut options = WindowOptions::new("Simulation");
    options.initial_logical_size = Size::new(640.0, 480.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let clicks = count.clone();
        let increment = FilledButton::new("Increment").on_click(move || {
            clicks.update(|count| *count += 1);
            println!("application callback: increment");
        });
        let field = Widget::from(ui.field(&input, &focus).placeholder("Simulation input"))
            .accessibility_label("Simulation input");
        ui.page(
            "Live simulation",
            DRIVER_NOTE,
            [ui.section(
                "A page under control",
                "The driver finds both by their accessibility labels.",
                ui.stack([
                    field,
                    ui.fact("Clicks", count.get().to_string()),
                    ui.flow([increment.into()]),
                ]),
            )],
        )
    })
    .expect("valid simulation example application");

    let simulation = app.simulation();
    if std::env::var_os(example_support::SIMULATION_ENV).is_some() {
        example_support::spawn_if_requested(simulation, simulations::run);
    } else {
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            if let Err(error) = drive(&simulation) {
                eprintln!("simulation: failed: {error}");
            }
        });
    }

    println!("live simulation running; use your real mouse/keyboard independently");
    incular::run(app).expect("native simulation example application");
}

#[cfg(not(target_arch = "wasm32"))]
fn drive(simulation: &Simulation) -> Result<(), SimulationError> {
    simulation.wait_for_frame()?;
    println!("simulation: initial frame presented");

    simulation.click("Simulation input")?;
    simulation.type_text("Typed by simulation")?;
    simulation.press(Code::Backspace)?;
    simulation.wait_for_frame()?;
    println!("simulation: semantic field click and keyboard input complete");

    for step in 1..=3 {
        simulation.click("Increment")?;
        simulation.wait_for_frame()?;
        println!("simulation: semantic click {step} complete");
    }

    let screenshot = simulation.capture()?;
    let path = Path::new("target/simulation-example.ppm");
    let (width, height) = (screenshot.width(), screenshot.height());
    match write_ppm(path, &screenshot) {
        Ok(()) => println!("simulation: captured {width}x{height} RGBA8 frame to {path:?}"),
        Err(error) => eprintln!("simulation: could not save {path:?}: {error}"),
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn write_ppm(path: &Path, screenshot: &incular::testing::Screenshot) -> std::io::Result<()> {
    let mut bytes =
        format!("P6\n{} {}\n255\n", screenshot.width(), screenshot.height()).into_bytes();
    for pixel in screenshot.pixels().as_chunks::<4>().0 {
        bytes.extend_from_slice(&pixel[..3]);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}
