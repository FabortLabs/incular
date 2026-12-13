use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, Size};
use incular_navigation::{Navigator, Page};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Column, Directionality, Focus, FocusNode, SizedBox};

pub fn check() {
    let a = FocusNode::new();
    let b = FocusNode::new();
    let navigator = Navigator::new();
    let layout = Constraints::tight(Size::new(800., 600.));
    let mut runtime =
        Runtime::new(Column::new([SizedBox::new().width(800.).height(600.)]).into()).unwrap();
    let scope = runtime.spawner().scope();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(&navigator, &scope)));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || {
                Column::new([SizedBox::from_dimensions(
                    Some(800.),
                    Some(600.),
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
        Column::new(
            [&a, &b].map(|node| {
                Focus::new(SizedBox::new().width(100.).height(100.)).node(node.clone())
            }),
        ),
    ));
    RouteOutlet::present_frame(&outlet, &mut runtime, layout).unwrap();

    let focus = || [a.has_primary_focus(), b.has_primary_focus()];
    a.request_focus();
    runtime.run_frame(layout).unwrap();
    assert_eq!(focus(), [true, false]);
    for (reverse, handled, expected) in [
        (false, true, [false, true]),
        (true, true, [true, false]),
        (false, true, [false, true]),
        (false, false, [false, false]),
    ] {
        let result = if reverse {
            runtime.previous_focus()
        } else {
            runtime.next_focus()
        };
        assert_eq!(result, handled);
        runtime.run_frame(layout).unwrap();
        assert_eq!(focus(), expected);
    }
    a.request_focus();
    runtime.run_frame(layout).unwrap();
    assert!(!runtime.previous_focus());
    runtime.run_frame(layout).unwrap();
    assert_eq!(focus(), [false, false]);

    // The web route also releases an unhandled Tab at its edge, rather
    // than consuming it in the retained keyboard dispatcher.
    b.request_focus();
    runtime.run_frame(layout).unwrap();
    let key = KeyboardKey::Named(NamedKey::Tab);
    assert!(!runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::Tab)));
    runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, Code::Tab));
    runtime.run_frame(layout).unwrap();
    assert_eq!(focus(), [false, false]);
}
