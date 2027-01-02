use super::example_support::{self, ExampleScenario};
use incular::testing::Simulation;

pub const SCENARIO: ExampleScenario = ExampleScenario::new(
    "routes",
    &[
        "Notes",
        "Oldest first",
        "Travel",
        "Back",
        "Broken link",
        "Home",
        "Pick",
        "Books",
    ],
    &[(24., 24.), (400., 160.)],
    None,
    None,
);

pub fn run(simulation: Simulation) {
    example_support::run_smoke(simulation, SCENARIO);
}
