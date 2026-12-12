use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Action, ActionResult, ActionScope, Actions, Command, Focus, Intent, LogicalShortcutKey,
    ShortcutScope, Shortcuts, SizedBox, Widget, internal::ElementAddress,
};

type Calls = Rc<RefCell<Vec<String>>>;
type SeenContext = Rc<std::cell::Cell<Option<ElementAddress>>>;

const NORMAL_CHAIN: &[&str] = &[
    "action1.invokeAsOverride-pre-super",
    "action2.invokeAsOverride-pre-super",
    "action3.invoke",
    "action2.invokeAsOverride-post-super",
    "action1.invokeAsOverride-post-super",
];

fn intent() -> Intent {
    Intent::new(Command::new("log"))
}

fn logger(name: &'static str, calls: &Calls) -> Action {
    logger_with_context(name, calls, None)
}

fn logger_with_context(name: &'static str, calls: &Calls, seen: Option<SeenContext>) -> Action {
    let defaults = calls.clone();
    let overrides = calls.clone();
    Action::<Command>::new(Command::new("log"), move || {
        defaults.borrow_mut().push(format!("{name}.invoke"));
    })
    .on_override(move |invocation| {
        assert_eq!(invocation.intent().command(), intent().command());
        assert!(invocation.context().is_some());
        if let Some(seen) = &seen {
            seen.set(
                invocation
                    .context()
                    .unwrap()
                    .origin::<ElementAddress>()
                    .copied(),
            );
        }
        overrides
            .borrow_mut()
            .push(format!("{name}.invokeAsOverride-pre-super"));
        let result = invocation.invoke_default();
        overrides
            .borrow_mut()
            .push(format!("{name}.invokeAsOverride-post-super"));
        result
    })
}

fn scope(action: Action, child: impl Into<Widget>) -> Widget {
    let mut actions = Actions::new();
    actions.register_action(action);
    ActionScope::new(Rc::new(actions), child).into()
}

fn scene(actions: [Action; 3]) -> Widget {
    let [one, two, three] = actions;
    let caller = Widget::from(SizedBox::shrink()).with_key(4_u64);
    let above_three =
        Widget::from(SizedBox::square(100.).child(scope(three, caller))).with_key(3_u64);
    let above_two =
        Widget::from(SizedBox::square(100.).child(scope(two, above_three))).with_key(2_u64);
    scope(one, above_two)
}

fn mount(widget: Widget) -> Runtime {
    let mut runtime = Runtime::new(widget).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    runtime
}

fn invoke(runtime: &mut Runtime, key: u64) -> ActionResult {
    let caller = runtime.tree().element_with_key(&key.into()).unwrap();
    runtime.invoke_action_at(caller, &intent()).unwrap()
}

fn loggers(calls: &Calls) -> [Action; 3] {
    ["action1", "action2", "action3"].map(|name| logger(name, calls).overridable())
}

#[test]
fn nested_actions_wrap_defaults_from_each_calling_scope() {
    let calls = Calls::default();
    let mut runtime = mount(scene(loggers(&calls)));
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
    calls.borrow_mut().clear();
    // Invoke from the neutral entry immediately above the third mapping.
    assert_eq!(invoke(&mut runtime, 3), ActionResult::Handled);
    assert_eq!(
        &*calls.borrow(),
        &[
            "action1.invokeAsOverride-pre-super",
            "action2.invoke",
            "action1.invokeAsOverride-post-super"
        ]
    );
    calls.borrow_mut().clear();
    assert_eq!(invoke(&mut runtime, 2), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), &["action1.invoke"]);
}

#[test]
fn repeated_calls_from_different_depths_do_not_leave_a_calling_action() {
    let calls = Calls::default();
    let mut runtime = mount(scene(loggers(&calls)));
    for key in [4, 2, 4, 3, 3, 3, 2] {
        assert_eq!(invoke(&mut runtime, key), ActionResult::Handled);
    }
    calls.borrow_mut().clear();
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
}

#[test]
fn a_plain_middle_action_overrides_but_stops_the_ancestor_search() {
    let calls = Calls::default();
    let [one, _, three] = loggers(&calls);
    let mut runtime = mount(scene([one, logger("action2", &calls), three]));
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(
        &*calls.borrow(),
        &[
            "action2.invokeAsOverride-pre-super",
            "action3.invoke",
            "action2.invokeAsOverride-post-super"
        ]
    );
}

#[test]
fn only_the_outermost_override_controls_whether_the_chain_starts() {
    let calls = Calls::default();
    let [one, two, three] = loggers(&calls);
    let mut runtime = mount(scene([one.clone(), two.clone(), three]));
    two.set_enabled(false);
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
    calls.borrow_mut().clear();
    one.set_enabled(false);
    two.set_enabled(true);
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Ignored);
    assert!(calls.borrow().is_empty());
}

#[test]
fn an_override_can_defer_its_enablement_to_the_next_action() {
    let calls = Calls::default();
    let [one, two, three] = loggers(&calls);
    two.set_enabled(false);
    let mut runtime = mount(scene([one.defer_enablement_to_overridden(), two, three]));
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Ignored);
    assert!(calls.borrow().is_empty());

    let [one, two, three] = loggers(&calls);
    three.set_enabled(false);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            scene([one, two.defer_enablement_to_overridden(), three]),
        )
        .unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
}

#[test]
fn making_an_overridable_action_overridable_again_does_not_duplicate_the_chain() {
    let calls = Calls::default();
    let [one, two, three] = loggers(&calls);
    let mut runtime = mount(scene([one, two, three.overridable().overridable()]));
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
}

fn preserves_invoking_context_at(depth: usize) {
    let calls = Calls::default();
    let seen = SeenContext::default();
    let mut chain = loggers(&calls);
    chain[depth] = logger_with_context(["action1", "action2"][depth], &calls, Some(seen.clone()))
        .overridable();
    chain[1].set_enabled(false);
    let mut runtime = mount(scene(chain));
    let caller = runtime.tree().element_with_key(&4_u64.into()).unwrap();
    let address = runtime.tree().element_address(caller).unwrap();
    assert_eq!(invoke(&mut runtime, 4), ActionResult::Handled);
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
    assert_eq!(seen.get(), Some(address));
}

#[test]
fn contextual_outer_override_receives_the_original_invoking_element() {
    preserves_invoking_context_at(0);
}

#[test]
fn contextual_middle_override_keeps_the_caller_through_a_regular_override() {
    preserves_invoking_context_at(1);
}

#[test]
fn a_shortcut_uses_the_resolved_chain_and_the_outer_action_key_policy() {
    let calls = Calls::default();
    let [one, two, three] = loggers(&calls);
    let mut shortcuts = Shortcuts::<Command>::typed();
    let enter = KeyboardKey::Named(NamedKey::Enter);
    shortcuts.bind_logical(
        LogicalShortcutKey::new(enter.clone(), Modifiers::empty()),
        Command::new("log"),
    );
    let child = Focus::new(SizedBox::shrink()).autofocus(true);
    let ancestor = one.with_key_consumption(false);
    let mut runtime = mount(scope(
        ancestor,
        scope(
            two,
            scope(three, ShortcutScope::new(Rc::new(shortcuts), child)),
        ),
    ));
    assert!(runtime.focused_element().is_some());
    assert!(!runtime.dispatch_keyboard_event(KeyboardEvent::key_down(enter, Code::Enter)));
    assert_eq!(&*calls.borrow(), NORMAL_CHAIN);
}
