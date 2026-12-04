use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, CharacterActivator, Focus, LockState, ShortcutRegistrar, ShortcutRegistry,
    SingleActivator, SizedBox, Widget, WidgetsApp,
};

fn mount(child: Widget) -> Runtime {
    let mut runtime = Runtime::new(child).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(20.0, 20.0)))
        .unwrap();
    assert!(runtime.focused_element().is_some());
    runtime
}

fn child() -> Focus {
    Focus::new(SizedBox::shrink()).autofocus(true)
}

fn increment(count: &Rc<Cell<usize>>) -> impl Fn() + 'static {
    let count = count.clone();
    move || count.set(count.get() + 1)
}

fn send(runtime: &mut Runtime, key: KeyboardKey, code: Code, down: bool) -> bool {
    runtime.dispatch_keyboard_event(if down {
        KeyboardEvent::key_down(key, code)
    } else {
        KeyboardEvent::key_up(key, code)
    })
}

fn letter(runtime: &mut Runtime, letter: &str, code: Code, down: bool) -> bool {
    send(
        runtime,
        KeyboardKey::Character(letter.to_owned()),
        code,
        down,
    )
}

fn activator(letter: &str) -> SingleActivator {
    SingleActivator::new(
        KeyboardKey::Character(letter.to_owned()),
        Modifiers::empty(),
    )
}

#[test]
fn registered_shortcuts_fire_for_their_own_key_down_only() {
    let registry = ShortcutRegistry::new();
    let a = Rc::new(Cell::new(0));
    let b = Rc::new(Cell::new(0));
    let _a = registry.add(activator("a"), increment(&a));
    let _b = registry.add(activator("b"), increment(&b));
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry, child()).into());

    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!((a.get(), b.get()), (1, 0));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert_eq!((a.get(), b.get()), (1, 0));
    a.set(0);
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((a.get(), b.get()), (0, 1));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert_eq!((a.get(), b.get()), (0, 1));
}

#[test]
fn widgets_app_provides_a_live_registrar_to_its_home_route() {
    let a = Rc::new(Cell::new(0));
    let b = Rc::new(Cell::new(0));
    let registrations = Rc::new(RefCell::new(None));
    let home = Builder::new({
        let (a, b, registrations) = (a.clone(), b.clone(), registrations.clone());
        move |context| {
            let registry = ShortcutRegistry::maybe_of(context).expect("WidgetsApp owns a registry");
            let mut registrations = registrations.borrow_mut();
            if registrations.is_none() {
                *registrations = Some([
                    registry.add(activator("a"), increment(&a)),
                    registry.add(activator("b"), increment(&b)),
                ]);
            }
            child().into()
        }
    });
    let mut runtime = mount(WidgetsApp::new(home).into());
    assert!(registrations.borrow().is_some());

    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!((a.get(), b.get()), (1, 0));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert_eq!((a.get(), b.get()), (1, 0));
    a.set(0);
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((a.get(), b.get()), (0, 1));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert_eq!((a.get(), b.get()), (0, 1));
}

#[test]
fn nested_registrar_consumes_matching_keys_before_outer_registrar() {
    let outer = ShortcutRegistry::new();
    let inner = ShortcutRegistry::new();
    let outer_hits = Rc::new(Cell::new(0));
    let inner_hits = Rc::new(Cell::new(0));
    let _outer = outer.add(activator("a"), increment(&outer_hits));
    let _inner = inner.add(activator("a"), increment(&inner_hits));
    let nested = ShortcutRegistrar::with_registry(inner, child());
    let mut runtime = mount(ShortcutRegistrar::with_registry(outer, nested).into());

    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!((outer_hits.get(), inner_hits.get()), (0, 1));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert_eq!((outer_hits.get(), inner_hits.get()), (0, 1));
}

#[test]
fn nonoverlapping_nested_registrars_route_each_key_to_its_binding() {
    let outer = ShortcutRegistry::new();
    let inner = ShortcutRegistry::new();
    let outer_hits = Rc::new(Cell::new(0));
    let inner_hits = Rc::new(Cell::new(0));
    let _outer = outer.add(CharacterActivator::new("b"), increment(&outer_hits));
    let _inner = inner.add(CharacterActivator::new("a"), increment(&inner_hits));
    let nested = ShortcutRegistrar::with_registry(inner, child());
    let mut runtime = mount(ShortcutRegistrar::with_registry(outer, nested).into());

    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!((outer_hits.get(), inner_hits.get()), (0, 1));
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((outer_hits.get(), inner_hits.get()), (1, 1));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert_eq!((outer_hits.get(), inner_hits.get()), (1, 1));
}

#[test]
fn registrar_uses_hardware_num_lock_when_event_modifiers_do_not_include_it() {
    let registry = ShortcutRegistry::new();
    let hits = Rc::new(Cell::new(0));
    let _binding = registry.add(
        activator("4").with_num_lock(LockState::Locked),
        increment(&hits),
    );
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry.clone(), child()).into());

    let lock = KeyboardKey::Named(NamedKey::NumLock);
    for (step, expected) in [false, true, false].into_iter().enumerate() {
        assert_eq!(
            runtime
                .hardware_keyboard()
                .lock_modes_enabled()
                .contains(Modifiers::NUM_LOCK),
            expected
        );
        assert_eq!(letter(&mut runtime, "4", Code::Numpad4, true), expected);
        assert!(!letter(&mut runtime, "4", Code::Numpad4, false));
        if step < 2 {
            assert!(!send(&mut runtime, lock.clone(), Code::NumLock, true));
            assert!(!send(&mut runtime, lock.clone(), Code::NumLock, false));
        }
    }
    assert_eq!(hits.get(), 1);
    assert_eq!(registry.modifiers(), Modifiers::empty());
    assert!(
        runtime
            .hardware_keyboard()
            .logical_keys_pressed()
            .is_empty()
    );
}

#[test]
fn a_logical_trigger_wins_over_a_character_fallback_in_both_registration_orders() {
    for character_first in [false, true] {
        let registry = ShortcutRegistry::new();
        let keyed = Rc::new(Cell::new(0));
        let character = Rc::new(Cell::new(0));
        let key = || registry.add(activator("c"), increment(&keyed));
        let fallback = || registry.add(CharacterActivator::new("c"), increment(&character));
        let (_character, single) = if character_first {
            let c = fallback();
            (c, key())
        } else {
            let k = key();
            (fallback(), k)
        };

        let mut runtime = mount(ShortcutRegistrar::with_registry(registry, child()).into());
        assert!(letter(&mut runtime, "c", Code::KeyC, true));
        assert_eq!((keyed.get(), character.get()), (1, 0));
        let _ = letter(&mut runtime, "c", Code::KeyC, false);

        drop(single);
        assert!(letter(&mut runtime, "c", Code::KeyC, true));
        assert_eq!((keyed.get(), character.get()), (1, 1));
    }
}

#[test]
fn a_newer_registration_still_wins_within_the_same_tier() {
    let registry = ShortcutRegistry::new();
    let old = Rc::new(Cell::new(0));
    let newer = Rc::new(Cell::new(0));
    let _old = registry.add(activator("c"), increment(&old));
    let newer_handle = registry.add(activator("c"), increment(&newer));
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry, child()).into());
    assert!(letter(&mut runtime, "c", Code::KeyC, true));
    assert_eq!((old.get(), newer.get()), (0, 1));
    let _ = letter(&mut runtime, "c", Code::KeyC, false);
    drop(newer_handle);
    assert!(letter(&mut runtime, "c", Code::KeyC, true));
    assert_eq!((old.get(), newer.get()), (1, 1));
}

#[test]
fn an_inner_registrar_precedes_typed_actions_which_precede_an_outer_registrar() {
    use incular_widgets::{ActionScope, Actions, ShortcutScope, Shortcuts};

    let callback_a = Rc::new(Cell::new(0));
    let callback_b = Rc::new(Cell::new(0));
    let action_a = Rc::new(Cell::new(0));
    let action_b = Rc::new(Cell::new(0));

    let outer = ShortcutRegistry::new();
    let inner = ShortcutRegistry::new();
    let _outer = outer.add(CharacterActivator::new("b"), increment(&callback_b));
    let _inner = inner.add(CharacterActivator::new("a"), increment(&callback_a));

    let mut actions = Actions::<char>::typed();
    actions.register('a', increment(&action_a));
    actions.register('b', increment(&action_b));
    let mut shortcuts = Shortcuts::<char>::typed();
    shortcuts.bind_activator(activator("a"), 'a');
    shortcuts.bind_activator(activator("b"), 'b');
    let mut runtime = mount(
        ActionScope::new(
            Rc::new(actions),
            ShortcutRegistrar::with_registry(
                outer,
                ShortcutScope::new(
                    Rc::new(shortcuts),
                    ShortcutRegistrar::with_registry(inner, child()),
                ),
            ),
        )
        .into(),
    );
    let counts = || {
        (
            callback_a.get(),
            callback_b.get(),
            action_a.get(),
            action_b.get(),
        )
    };

    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!(counts(), (1, 0, 0, 0));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert_eq!(counts(), (1, 0, 0, 0));

    callback_a.set(0);
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!(counts(), (0, 0, 0, 1));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert_eq!(counts(), (0, 0, 0, 1));
}

#[test]
fn registrar_logical_key_sets_require_the_actual_set_and_precede_character_fallbacks() {
    use incular_widgets::LogicalKeySet;

    let registry = ShortcutRegistry::new();
    let chords = Rc::new(Cell::new(0));
    let characters = Rc::new(Cell::new(0));
    let binding = registry.add(
        LogicalKeySet::new([
            KeyboardKey::Character("a".into()),
            KeyboardKey::Character("b".into()),
        ]),
        increment(&chords),
    );
    let _character = registry.add(CharacterActivator::new("b"), increment(&characters));
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry, child()).into());

    assert!(!letter(&mut runtime, "a", Code::KeyA, true));
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((chords.get(), characters.get()), (1, 0));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert_eq!((chords.get(), characters.get()), (1, 0));

    assert!(!letter(&mut runtime, "c", Code::KeyC, true));
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((chords.get(), characters.get()), (1, 1));
    assert!(!letter(&mut runtime, "c", Code::KeyC, false));
    assert_eq!((chords.get(), characters.get()), (1, 1));

    let repeat = |runtime: &mut Runtime| {
        runtime.dispatch_keyboard_event(KeyboardEvent {
            repeat: true,
            ..KeyboardEvent::key_down(KeyboardKey::Character("b".into()), Code::KeyB)
        })
    };
    assert!(repeat(&mut runtime));
    assert_eq!((chords.get(), characters.get()), (2, 1));
    drop(binding);
    runtime
        .run_frame(Constraints::tight(Size::new(20., 20.)))
        .unwrap();
    assert!(repeat(&mut runtime));
    assert_eq!((chords.get(), characters.get()), (2, 2));
    assert!(!letter(&mut runtime, "b", Code::KeyB, false));
    assert!(!letter(&mut runtime, "a", Code::KeyA, false));
    assert_eq!((chords.get(), characters.get()), (2, 2));
    assert!(
        runtime
            .hardware_keyboard()
            .logical_keys_pressed()
            .is_empty()
    );
}

#[test]
fn a_registered_control_a_does_not_override_the_focused_editors_select_all() {
    use incular_config::TextDirection;
    use incular_text::TextEditingController;
    use incular_widgets::{EditableText, FocusNode, ShortcutBinding};

    let text = TextEditingController::new();
    let focus = FocusNode::new();
    let called = Rc::new(Cell::new(0));
    let registry = ShortcutRegistry::new();
    let _handle = registry
        .try_add_all([
            ShortcutBinding::new(
                SingleActivator::new(KeyboardKey::Character("a".into()), Modifiers::CONTROL),
                increment(&called),
            ),
            ShortcutBinding::new(activator("b"), increment(&called)),
        ])
        .unwrap();
    let editor = EditableText::new(text.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .autofocus(true)
        .size(Size::new(180., 40.));
    let mut runtime =
        mount(WidgetsApp::new(ShortcutRegistrar::with_registry(registry, editor)).into());
    assert!(focus.has_primary_focus());
    text.set_text("Testing");
    text.set_selection(incular_text::TextSelection::collapsed(7));
    runtime
        .run_frame(Constraints::tight(Size::new(220., 80.)))
        .unwrap();

    assert_eq!(text.selection(), incular_text::TextSelection::collapsed(7));
    let control = KeyboardKey::Named(NamedKey::Control);
    let _ = send(&mut runtime, control.clone(), Code::ControlLeft, true);
    for down in [true, false] {
        let a = KeyboardKey::Character("a".into());
        let mut event = if down {
            KeyboardEvent::key_down(a, Code::KeyA)
        } else {
            KeyboardEvent::key_up(a, Code::KeyA)
        };
        event.modifiers = Modifiers::CONTROL;
        let _ = runtime.dispatch_keyboard_event(event);
    }
    let _ = send(&mut runtime, control, Code::ControlLeft, false);
    runtime
        .run_frame(Constraints::tight(Size::new(220., 80.)))
        .unwrap();
    let selection = text.selection();
    assert_eq!(selection.base, 0);
    assert_eq!(selection.extent, 7);
    assert_eq!(text.text(), "Testing");
    assert!(focus.has_primary_focus());
    assert_eq!(
        called.get(),
        0,
        "the app registry must not steal the editor's key"
    );
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!(
        called.get(),
        1,
        "unreserved application shortcuts stay live"
    );
}

#[test]
fn replacing_a_registration_group_rebuilds_a_mounted_dependent_with_the_new_keys() {
    use incular_widgets::ShortcutBinding;
    let registry = ShortcutRegistry::new();
    let hits_a = Rc::new(Cell::new(0));
    let hits_b = Rc::new(Cell::new(0));
    let a = ShortcutBinding::new(activator("a"), increment(&hits_a));
    let b = ShortcutBinding::new(activator("b"), increment(&hits_b));
    let token = registry.try_add_all([a.clone(), b.clone()]).unwrap();
    let snapshots = Rc::new(RefCell::new(Vec::new()));
    let probe = Builder::new({
        let snapshots = snapshots.clone();
        move |cx| {
            let registry = ShortcutRegistry::maybe_of(cx).unwrap();
            snapshots.borrow_mut().push(registry.bindings());
            child().into()
        }
    });
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry.clone(), probe).into());
    let limits = Constraints::tight(Size::new(20., 20.));
    let both = vec![activator("a").into(), activator("b").into()];
    assert_eq!(*snapshots.borrow(), std::slice::from_ref(&both));

    token.try_replace_all([a.clone()]).unwrap();
    for _ in 0..2 {
        runtime.run_frame(limits).unwrap();
    }
    assert_eq!(
        *snapshots.borrow(),
        [both.clone(), vec![activator("a").into()]]
    );
    assert!(!letter(&mut runtime, "b", Code::KeyB, true));
    let _ = letter(&mut runtime, "b", Code::KeyB, false);
    assert_eq!(hits_b.get(), 0);

    token.try_replace_all([a.clone(), b.clone()]).unwrap();
    for _ in 0..2 {
        runtime.run_frame(limits).unwrap();
    }
    assert_eq!(
        &*snapshots.borrow(),
        &[both.clone(), vec![activator("a").into()], both]
    );
    assert!(letter(&mut runtime, "b", Code::KeyB, true));
    let _ = letter(&mut runtime, "b", Code::KeyB, false);
    assert_eq!(hits_b.get(), 1);

    token.try_replace_all([a, b]).unwrap();
    for _ in 0..2 {
        runtime.run_frame(limits).unwrap();
    }
    assert_eq!(
        snapshots.borrow().len(),
        3,
        "identical replacements should not add a frame"
    );
}

#[test]
fn a_disposed_registration_token_cannot_replace_or_readmit_bindings() {
    use incular_widgets::{ShortcutBinding, ShortcutRegistryError};
    let registry = ShortcutRegistry::new();
    let hits = Rc::new(Cell::new(0));
    let token = registry
        .try_add_all([ShortcutBinding::new(activator("a"), increment(&hits))])
        .unwrap();
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry.clone(), child()).into());
    assert!(token.dispose());
    assert!(!token.dispose());
    assert_eq!(
        token.try_replace_all([]),
        Err(ShortcutRegistryError::DisposedEntry)
    );
    assert_eq!(
        token.try_replace_all([ShortcutBinding::new(activator("a"), increment(&hits))]),
        Err(ShortcutRegistryError::DisposedEntry)
    );
    assert!(registry.is_empty());
    assert!(!letter(&mut runtime, "a", Code::KeyA, true));
    assert_eq!(hits.get(), 0);
}

#[test]
fn duplicate_registrations_are_rejected_atomically_without_displacing_the_original() {
    use incular_widgets::{ShortcutBinding, ShortcutRegistryError};
    let registry = ShortcutRegistry::new();
    let original = Rc::new(Cell::new(0));
    let rejected = Rc::new(Cell::new(0));
    let a = || ShortcutBinding::new(activator("a"), increment(&rejected));
    let b = || ShortcutBinding::new(activator("b"), increment(&rejected));
    let _outline = registry
        .try_add_all([ShortcutBinding::new(activator("a"), increment(&original))])
        .unwrap();
    assert!(
        matches!(registry.try_add_all([b(), a()]), Err(ShortcutRegistryError::DuplicateBinding(key)) if key == activator("a").into())
    );
    assert!(
        matches!(registry.try_add_all([b(), b()]), Err(ShortcutRegistryError::DuplicateBinding(key)) if key == activator("b").into())
    );
    assert_eq!(registry.bindings(), [activator("a").into()]);
    let mut runtime = mount(ShortcutRegistrar::with_registry(registry, child()).into());
    assert!(letter(&mut runtime, "a", Code::KeyA, true));
    let _ = letter(&mut runtime, "a", Code::KeyA, false);
    assert!(!letter(&mut runtime, "b", Code::KeyB, true));
    assert_eq!((original.get(), rejected.get()), (1, 0));
}
