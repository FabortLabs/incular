use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_runtime::{RouteOutlet, Runtime};
use incular_semantics::{SemanticAction, SemanticNodeId};
use incular_widgets::{Semantics, SizedBox, Stack, Widget};

fn find_label(runtime: &Runtime, label: &str) -> Option<SemanticNodeId> {
    runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some(label))
        .map(|(id, _)| id)
}

#[test]
fn route_return_does_not_substitute_keyboard_focus_for_accessibility_focus() {
    let remembered_item_gains = Rc::new(Cell::new(0));
    let gains = remembered_item_gains.clone();
    let keyboard_focus = incular_widgets::FocusNode::new();
    let children: [Widget; 2] = [
        Semantics::new(SizedBox::expand())
            .container(true)
            .label("Remembered screen reader item")
            .on_did_gain_accessibility_focus(move || gains.set(gains.get() + 1))
            .into(),
        incular_widgets::Focus::new(SizedBox::new().width(10.).height(10.))
            .node(keyboard_focus.clone())
            .autofocus(true)
            .into(),
    ];
    let first = Stack::new(children);
    let navigator = Navigator::new();
    navigator.push(PageRouteBuilder::new("/", first).build());
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    runtime.set_text_target_platform(TargetPlatform::Ios);
    runtime.set_platform_semantics_enabled(true);
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let constraints = Constraints::tight(Size::new(320., 240.));
    let start = Instant::now();
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let present = |runtime: &mut Runtime, ms| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(ms),
        )
        .unwrap();
    };
    present(&mut runtime, 1);
    assert!(keyboard_focus.has_primary_focus());
    let original = find_label(&runtime, "Remembered screen reader item").unwrap();
    assert!(runtime.dispatch_semantic_action(original, SemanticAction::DidGainAccessibilityFocus));
    assert_eq!(remembered_item_gains.get(), 1);
    assert!(keyboard_focus.has_primary_focus());

    navigator.push(
        PageRouteBuilder::new(
            "/dialog",
            Semantics::new(SizedBox::expand())
                .container(true)
                .label("Dialog subtree"),
        )
        .build(),
    );
    present(&mut runtime, 10);
    present(&mut runtime, 400);
    assert!(find_label(&runtime, "Dialog subtree").is_some());
    assert!(!keyboard_focus.has_primary_focus());

    assert!(navigator.pop().is_some());
    present(&mut runtime, 500);
    present(&mut runtime, 900);
    assert!(find_label(&runtime, "Dialog subtree").is_none());
    assert!(find_label(&runtime, "Remembered screen reader item").is_some());
    assert!(keyboard_focus.has_primary_focus());
    // A platform request is neither a synthetic input-focus change nor
    // a second DidGain notification. It must be sent to the accessibility
    // host, which may independently acknowledge focus later.
    assert_eq!(remembered_item_gains.get(), 1);
}
