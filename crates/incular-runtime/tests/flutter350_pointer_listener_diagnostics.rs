use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_runtime::Runtime;
use incular_widgets::{HitTestBehavior, Listener, Padding, SizedBox, Widget, internal::Key};

#[test]
fn unmounted_listener_defaults_report_missing_geometry_and_no_callbacks() {
    assert_eq!(
        Listener::without_child().render_diagnostics().properties(),
        [
            "parentData: MISSING",
            "constraints: MISSING",
            "size: MISSING",
            "behavior: deferToChild",
            "listeners: <none>",
        ]
    );
}

#[test]
fn configured_listener_reports_real_callbacks_before_and_after_layout() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = |label| {
        let seen = seen.clone();
        move |_| seen.borrow_mut().push(label)
    };
    let listener = Listener::new(SizedBox::expand())
        .on_pointer_up(record("up"))
        .on_pointer_hover(record("hover"))
        .on_pointer_signal(record("signal"))
        .on_pointer_cancel(record("cancel"))
        .on_pointer_down(record("down"))
        .on_pointer_move(record("move"))
        .behavior(HitTestBehavior::Opaque);
    assert_eq!(
        listener.render_diagnostics().properties(),
        [
            "parentData: MISSING",
            "constraints: MISSING",
            "size: MISSING",
            "behavior: opaque",
            "listeners: down, move, up, hover, cancel, signal",
        ]
    );

    let key = Key::from("diagnosed listener");
    let listener = Widget::from(listener).with_key(key.clone());
    let mut runtime = Runtime::new(Padding::all(5., listener).into()).unwrap();
    let outer = Constraints::tight(Size::new(200., 40.));
    runtime.run_frame(outer).unwrap();
    {
        let tree = runtime.tree();
        let id = tree.element_with_key(&key).unwrap();
        let diagnostics = tree.pointer_listener_diagnostics(id).unwrap();
        let size = Size::new(190., 30.);
        assert_eq!(diagnostics.parent_offset, Some(Offset::new(5., 5.)));
        assert_eq!(diagnostics.constraints, Some(Constraints::tight(size)));
        assert_eq!(diagnostics.size, Some(size));
        assert_eq!(diagnostics.behavior, HitTestBehavior::Opaque);
        assert_eq!(
            diagnostics.listeners,
            ["down", "move", "up", "hover", "cancel", "signal"]
        );
        assert!(
            tree.pointer_listener_diagnostics(tree.root().unwrap())
                .is_none()
        );
    }
    for phase in [PointerPhase::Down, PointerPhase::Move, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(23., 14.),
        });
    }
    assert_eq!(*seen.borrow(), ["down", "move", "up"]);
}
