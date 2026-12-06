#![allow(dead_code)]

#[path = "../main.rs"]
mod example;

#[test]
fn scenario_contract_is_valid() {
    example::example_support::assert_scenario(example::simulations::SCENARIO);
}
