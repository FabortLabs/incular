use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_navigation::{Navigator, Page};
use incular_runtime::{Application, RouteOutlet, Runtime};
use incular_text::TextEditingController;
use incular_web::CanvasTarget;
use incular_widgets::{Column, Directionality, EditableText, Focus, FocusNode, SizedBox};
use wasm_bindgen::prelude::*;

thread_local! {
    static NODES: OnceCell<[FocusNode; 2]> = const { OnceCell::new() };
}

#[wasm_bindgen]
pub fn mount() -> Result<(), JsValue> {
    let a = FocusNode::new();
    let b = FocusNode::new();
    let navigator = Navigator::new();
    let layout = Constraints::tight(Size::new(320., 200.));
    let mut runtime = Runtime::new(Column::new([SizedBox::new().width(320.).height(200.)]).into())
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    let scope = runtime.spawner().scope();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(&navigator, &scope)));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || {
                Column::new([SizedBox::from_dimensions(
                    Some(320.),
                    Some(200.),
                    Some(Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    )),
                )])
                .into()
            }
        })
        .unwrap();
    runtime.run_frame(layout).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    navigator.push_page(Page::new(
        "home",
        Column::new([
            incular_widgets::Widget::from(
                Focus::new(SizedBox::new().width(100.).height(50.))
                    .node(a.clone())
                    .include_semantics(false),
            ),
            EditableText::new(TextEditingController::with_text("input"))
                .focus_node(b.clone())
                .text_direction(TextDirection::Ltr)
                .size(Size::new(180., 40.))
                .into(),
        ]),
    ));
    RouteOutlet::present_frame(&outlet, &mut runtime, layout).unwrap();
    NODES.with(|nodes| {
        let _ = nodes.set([a, b]);
    });
    incular_web::run_application_in(
        Application::from_runtime(runtime, |_| {}),
        CanvasTarget::Element("surface".into()),
    )
    .map_err(|error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn request_first() {
    NODES.with(|nodes| nodes.get().unwrap()[0].request_focus());
}

#[wasm_bindgen]
pub fn focused() -> String {
    NODES.with(|nodes| {
        let [a, b] = nodes.get().unwrap();
        match (a.has_primary_focus(), b.has_primary_focus()) {
            (true, false) => "first",
            (false, true) => "editor",
            (false, false) => "none",
            (true, true) => "both",
        }
        .into()
    })
}
