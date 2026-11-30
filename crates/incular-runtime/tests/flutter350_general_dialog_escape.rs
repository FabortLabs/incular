use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, Size};
use incular_navigation::{ModalBarrier, Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget};

fn verify_escape(dismissible: bool) {
    let navigator = Navigator::new();
    let home = navigator.push(Route::new("/home", SizedBox::expand()));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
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
    runtime.run_frame(constraints).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let draw = |runtime: &mut Runtime| {
        RouteOutlet::present_frame(&outlet, runtime, constraints).unwrap();
    };
    draw(&mut runtime);
    let id = navigator.push(
        Route::new(
            "/dialog",
            Widget::from(SizedBox::square(80.)).with_key("dialog"),
        )
        .modal(ModalBarrier {
            dismissible,
            label: Some("Dismiss".to_owned()),
            ..ModalBarrier::default()
        }),
    );
    draw(&mut runtime);
    let key = "dialog".into();
    let mounted = runtime.tree().element_with_key(&key).unwrap();

    for event in [
        KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
        KeyboardEvent::key_up(KeyboardKey::Named(NamedKey::Escape), Code::Escape),
    ] {
        let _ = runtime.dispatch_keyboard_event(event);
    }
    draw(&mut runtime);

    if dismissible {
        assert_eq!(navigator.current().unwrap().id, home);
        assert!(runtime.tree().element_with_key(&key).is_none());
    } else {
        assert_eq!(navigator.current().unwrap().id, id);
        assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    }
}

/// routes_test.dart:2580
#[test]
fn escape_dismisses_a_mounted_dialog_with_a_dismissible_barrier() {
    verify_escape(true);
}

/// routes_test.dart:2602, currently explicit pending the general-dialog defaults.
#[test]
fn escape_does_not_dismiss_a_mounted_dialog_with_an_undismissible_barrier() {
    verify_escape(false);
}
