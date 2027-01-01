#![allow(dead_code)]

#[path = "../main.rs"]
mod example;
#[test]
fn scenario_contract_is_valid() {
    example::example_support::assert_scenario(example::simulations::SCENARIO);
}

#[test]
fn the_invoice_has_two_pages() {
    let invoice = example::invoice();
    assert_eq!(invoice.title(), "Invoice 42");
    assert_eq!(invoice.page_count(), 2);
}
