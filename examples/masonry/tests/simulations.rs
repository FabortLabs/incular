use super::example_support::{self, ExampleScenario};
use incular::testing::Simulation;

pub const SCENARIO: ExampleScenario =
    ExampleScenario::new("masonry", &[], &[], Some((0., 300.)), None);

pub fn run(simulation: Simulation) {
    example_support::run_smoke(simulation, SCENARIO);
}
