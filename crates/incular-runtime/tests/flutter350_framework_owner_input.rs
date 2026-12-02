//! Flutter 3.50.0 framework_test.dart:1684.
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::SizedBox;

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn creating_a_secondary_build_owner_preserves_the_live_input_routes() {
    use incular_core::{
        Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, time::Instant,
    };
    use incular_widgets::FocusManager;
    use std::{cell::Cell, rc::Rc};

    let mut live = Runtime::new(SizedBox::expand().into()).unwrap();
    frame(&mut live);
    let router = live.pointer_router();
    let original_routes = router.global_route_count();
    let pointer_count = Rc::new(Cell::new(0));
    let key_count = Rc::new(Cell::new(0));
    let hook = router.add_global_route(None, {
        let pointer_count = pointer_count.clone();
        move |_| pointer_count.set(pointer_count.get() + 1)
    });
    let _key_handler = live.add_hardware_key_handler({
        let key_count = key_count.clone();
        move |_| {
            key_count.set(key_count.get() + 1);
            false
        }
    });

    let _other_focus_manager = FocusManager::new();
    let mut secondary = Runtime::new(SizedBox::expand().into()).unwrap();
    frame(&mut secondary);
    assert!(secondary.pointer_router().global_route_count() <= original_routes);
    assert_eq!(router.global_route_count(), original_routes + 1);

    fn send(runtime: &mut Runtime) {
        let now = Instant::now();
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input_at(
                InputEvent::Pointer {
                    position: Offset::new(30., 40.),
                    phase,
                },
                now,
            );
        }
        let key = KeyboardKey::Named(NamedKey::Tab);
        runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::Tab));
        runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, Code::Tab));
    }

    send(&mut secondary);
    assert_eq!((pointer_count.get(), key_count.get()), (0, 0));
    send(&mut live);
    assert_eq!((pointer_count.get(), key_count.get()), (2, 2));
    drop(secondary);
    send(&mut live);
    assert_eq!((pointer_count.get(), key_count.get()), (4, 4));
    assert!(router.remove_global_route(hook));
    assert_eq!(router.global_route_count(), original_routes);
}
