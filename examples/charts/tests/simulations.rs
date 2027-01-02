use super::example_support::{self, ExampleScenario};
use incular::prelude::Code;
use incular::testing::{Simulation, SimulationError};

pub const SCENARIO: ExampleScenario =
    ExampleScenario::new("charts", &["Orders", "Response time"], &[], None, None);

pub fn run(simulation: Simulation) {
    example_support::run_custom(simulation, SCENARIO, exercise);
}

/// Hides a series, shows it again and walks along the chart with the keyboard.
fn exercise(simulation: &Simulation) -> Result<(), SimulationError> {
    simulation.click("Returns")?;
    simulation.wait_for_frame()?;
    simulation.click("Returns")?;
    simulation.wait_for_frame()?;
    // Past the three names of the legend.
    for code in [
        Code::Tab,
        Code::Tab,
        Code::Tab,
        Code::Tab,
        Code::ArrowRight,
        Code::ArrowRight,
    ] {
        simulation.press(code)?;
    }
    simulation.wait_for_frame()
}
