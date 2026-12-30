use super::example_support::{self, ExampleScenario};
use incular::prelude::Code;
use incular::testing::{Simulation, SimulationError};

pub const SCENARIO: ExampleScenario =
    ExampleScenario::new("data_grid", &["Total", "Quantity"], &[], None, Some("7"));

pub fn run(simulation: Simulation) {
    example_support::run_custom(simulation, SCENARIO, exercise);
}

/// Sorts by a header, selects a range and opens an editor beside it.
fn exercise(simulation: &Simulation) -> Result<(), SimulationError> {
    simulation.click("Total")?;
    simulation.wait_for_frame()?;
    for code in [Code::ArrowDown, Code::ArrowDown, Code::ArrowRight] {
        simulation.press(code)?;
    }
    simulation.key_down(Code::ShiftLeft)?;
    for code in [Code::ArrowDown, Code::ArrowDown, Code::ArrowRight] {
        simulation.press(code)?;
    }
    simulation.key_up(Code::ShiftLeft)?;
    simulation.wait_for_frame()
}
