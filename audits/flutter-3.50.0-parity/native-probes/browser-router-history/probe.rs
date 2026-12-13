use std::cell::RefCell;

use incular_web::{BrowserRouteInformationProvider, UrlStrategy};
use incular_widgets::{RouteInformation, RouteInformationProvider, RouteInformationReportingType};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

thread_local! {
    static PROVIDER: RefCell<Option<BrowserRouteInformationProvider>> = const { RefCell::new(None) };
}

#[wasm_bindgen]
pub fn setup() {
    PROVIDER.set(Some(BrowserRouteInformationProvider::with_strategy(
        UrlStrategy::Hash,
    )));
}

#[wasm_bindgen]
pub fn route_report(location: &str, state: i32, mode: &str) -> Result<(), JsValue> {
    let mode = match mode {
        "implicit" => RouteInformationReportingType::None,
        "neglect" => RouteInformationReportingType::Neglect,
        "navigate" => RouteInformationReportingType::Navigate,
        _ => return Err(JsValue::from_str("invalid route history mode")),
    };
    PROVIDER.with_borrow(|provider| {
        provider
            .as_ref()
            .unwrap()
            .router_reports_new_route_information(
                RouteInformation::with_state(location, Some(json!(state))),
                mode,
            )
            .map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn current() -> String {
    PROVIDER.with_borrow(|provider| {
        let information = provider.as_ref().unwrap().value();
        json!([
            information.location(),
            information.state().unwrap_or(&Value::Null)
        ])
        .to_string()
    })
}
