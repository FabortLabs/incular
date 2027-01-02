use super::example_support::{self, ExampleScenario};
use incular::testing::Simulation;

pub const SCENARIO: ExampleScenario = ExampleScenario::new(
    "dock",
    &[
        "theme.rs",
        "Notes",
        "Hide Outline",
        "Save layout",
        "Hide Files",
        "Restore layout",
        "Show Outline",
    ],
    &[(500., 200.), (400., 60.)],
    None,
    None,
);

pub fn run(simulation: Simulation) {
    example_support::run_smoke(simulation, SCENARIO);
}
