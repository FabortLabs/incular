//! Input must not allocate diagnostic labels or duplicate user text.

use incular_tests::alloc::ALLOCATIONS;
use std::cell::Cell;

use incular_core::{
    Offset,
    input::{InputEvent, PointerPhase},
};
use incular_runtime::Runtime;
use incular_widgets::{PointerDeviceKind, RawPointerEvent, SizedBox};

fn allocations_during(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    f();
    ALLOCATIONS.with(Cell::get) - before
}

const EVENTS: usize = 200;

fn move_to(index: usize) -> InputEvent {
    InputEvent::Pointer {
        phase: PointerPhase::Move,
        position: Offset::new(index as f32 * 0.5, 3.0),
    }
}

#[test]
fn pointer_moves_do_not_allocate_a_trigger_label() {
    let mut runtime = Runtime::new(SizedBox::shrink().into()).expect("runtime");
    for index in 0..8 {
        let _ = runtime.handle_input(move_to(index));
    }
    let events: Vec<InputEvent> = (0..EVENTS).map(move_to).collect();
    let after = allocations_during(|| {
        for event in events.iter().cloned() {
            let _ = runtime.handle_input(event);
        }
    });

    // Previous behaviour: every event formatted its label into a new String.
    let events: Vec<InputEvent> = (0..EVENTS).map(move_to).collect();
    let before = allocations_during(|| {
        for event in events.iter().cloned() {
            if let InputEvent::Pointer { phase, position } = &event {
                runtime.set_diagnostic_trigger(format!(
                    "pointer({phase:?}, {:.1}, {:.1})",
                    position.x, position.y
                ));
            }
            let _ = runtime.handle_input(event);
        }
    });
    println!("allocations over {EVENTS} moves: lazy={after}, formatted label added={before}");
    assert!(
        before >= after + EVENTS,
        "label formatting should add at least one allocation per event"
    );
    assert_eq!(after, 0, "pointer move allocated {after} times");
}

#[test]
fn raw_moves_also_defer_diagnostic_labels() {
    let mut runtime = Runtime::new(SizedBox::shrink().into()).expect("runtime");
    let start = std::time::Instant::now();
    let raw = |index| RawPointerEvent {
        synthesized: index % 2 == 0,
        ..RawPointerEvent::new(
            1,
            2,
            PointerDeviceKind::Mouse,
            0,
            Offset::new(index as f32 * 0.5, 3.0),
            PointerPhase::Move,
            start + std::time::Duration::from_millis(index as u64),
        )
    };
    for index in 0..8 {
        let _ = runtime.handle_raw_pointer_event(raw(index));
    }
    let allocations = allocations_during(|| {
        for index in 0..EVENTS {
            let _ = runtime.handle_raw_pointer_event(raw(index));
        }
    });
    assert_eq!(allocations, 0, "raw pointer move diagnostic allocated");
}

#[test]
fn text_and_ime_triggers_do_not_clone_payloads() {
    use incular_core::ImeEvent;

    // No editor: any allocation here belongs to dispatch, not to editing.
    let mut runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
    let _ = runtime.handle_input(InputEvent::Ime(ImeEvent::End));
    let text = "a\u{301}測🙂".repeat(4096);
    let events = [
        InputEvent::Text(text.clone()),
        InputEvent::Ime(ImeEvent::Preedit {
            selection: Some((0, text.len())),
            text: text.clone(),
        }),
        InputEvent::Ime(ImeEvent::Commit(text)),
        InputEvent::Ime(ImeEvent::End),
    ];
    let count = allocations_during(|| {
        for event in events {
            let _ = runtime.handle_input(event);
        }
    });
    assert_eq!(count, 0);
}

#[test]
fn character_key_triggers_add_no_allocations_to_keyboard_dispatch() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey};

    let mut runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
    let pair = || {
        let key = KeyboardKey::Character("é".to_owned());
        [
            KeyboardEvent::key_down(key.clone(), Code::KeyE),
            KeyboardEvent::key_up(key, Code::KeyE),
        ]
    };
    for event in pair() {
        let _ = runtime.handle_input(InputEvent::Key(event));
    }
    // Keyboard state itself may clone the logical character. Only compare
    // the additional work from going through the diagnostic ingress.
    let keys = pair();
    let dispatch = allocations_during(|| {
        for event in keys {
            runtime.dispatch_keyboard_event(event);
        }
    });
    let keys = pair();
    let input = allocations_during(|| {
        for event in keys {
            let _ = runtime.handle_input(InputEvent::Key(event));
        }
    });
    assert_eq!(input, dispatch);
}
