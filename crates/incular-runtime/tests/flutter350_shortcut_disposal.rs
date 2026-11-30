#![cfg(debug_assertions)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{
    Code, KeyboardEvent, KeyboardKey, Modifiers, Size,
    memory::allocations::{MemoryAllocations, ObjectEvent, ObjectEventKind},
};
use incular_runtime::Runtime;
use incular_widgets::{
    Focus, ShortcutBinding, ShortcutKey, ShortcutManager, ShortcutRegistrar, ShortcutRegistry,
    ShortcutRegistryError, ShortcutScope, Shortcuts, SingleActivator, SizedBox, Widget,
};

fn watch(class: &'static str) -> (Rc<RefCell<Vec<ObjectEvent>>>, impl Drop) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == class {
                events.borrow_mut().push(event);
            }
        }
    });
    (events, subscription)
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(30., 30.)))
        .unwrap();
    assert!(runtime.focused_element().is_some());
}

fn press(runtime: &mut Runtime) -> bool {
    let key = KeyboardKey::Character("a".into());
    let handled = runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key.clone(), Code::KeyA));
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(key, Code::KeyA));
    handled
}

fn assert_lifetime(events: &[ObjectEvent]) {
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].id, events[1].id);
    assert_eq!(events[0].class_name, events[1].class_name);
    assert_eq!(events[0].library, "widgets");
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
}

#[test]
fn a_shortcut_manager_dispatches_one_explicit_lifetime_and_stops_its_mounted_scope() {
    let (events, _subscription) = watch("ShortcutManager");
    let calls = Rc::new(Cell::new(0));
    let manager = ShortcutManager::new();
    let mut map = Shortcuts::new();
    map.register(ShortcutKey::new(Code::KeyA, Modifiers::empty()), {
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    manager.set_shortcuts(map);
    let clone = manager.clone();
    let scene: Widget = ShortcutScope::manager(
        manager.clone(),
        Focus::new(SizedBox::shrink()).autofocus(true),
    )
    .into();
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    assert!(press(&mut runtime));
    assert_eq!(calls.get(), 1);
    assert_eq!(events.borrow().len(), 1);

    assert!(manager.dispose());
    assert!(!clone.dispose());
    assert_lifetime(&events.borrow());
    assert!(!press(&mut runtime));
    assert_eq!(calls.get(), 1);
    drop(runtime);
    drop(manager);
    drop(clone);
    assert_lifetime(&events.borrow());
}

#[test]
fn a_shortcut_registry_dispatches_one_explicit_lifetime_and_invalidates_retained_tokens() {
    let (events, _subscription) = watch("ShortcutRegistry");
    let registry = ShortcutRegistry::new();
    let held = registry.clone();
    let calls = Rc::new(Cell::new(0));
    let binding = ShortcutBinding::new(
        SingleActivator::new(KeyboardKey::Character("a".into()), Modifiers::empty()),
        {
            let calls = calls.clone();
            move || calls.set(calls.get() + 1)
        },
    );
    let token = registry.try_add_all([binding.clone()]).unwrap();
    let scene: Widget = ShortcutRegistrar::with_registry(
        registry.clone(),
        Focus::new(SizedBox::shrink()).autofocus(true),
    )
    .into();
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    assert!(press(&mut runtime));
    assert_eq!(events.borrow().len(), 1);

    assert!(registry.dispose());
    assert_lifetime(&events.borrow());
    assert!(!held.dispose());
    assert_eq!(
        token.try_replace_all([binding.clone()]),
        Err(ShortcutRegistryError::DisposedRegistry)
    );
    assert!(matches!(
        held.try_add_all([binding]),
        Err(ShortcutRegistryError::DisposedRegistry)
    ));
    assert!(!press(&mut runtime));
    assert_eq!(calls.get(), 1);
    drop(token);
    drop(runtime);
    drop(registry);
    drop(held);
    assert_lifetime(&events.borrow());
}
