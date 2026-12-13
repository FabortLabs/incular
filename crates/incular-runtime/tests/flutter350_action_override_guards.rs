use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Action, ActionOverrideIntentError, ActionResult, ActionScope, Actions, DoNothingAction, Intent,
    SizedBox, Widget, internal::ElementId,
};

const CALLER: u64 = 0xe836;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum LogCommand {
    Log,
    Foreign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct WrongType;

fn action<C: incular_widgets::CommandId>(
    binding: Action<C>,
    child: impl Into<Widget>,
) -> ActionScope {
    let mut actions = Actions::<C>::typed();
    actions.register_action(binding);
    ActionScope::new(Rc::new(actions), child)
}

fn caller() -> Widget {
    Widget::from(SizedBox::expand()).with_key(CALLER)
}

fn mount(scene: impl Into<Widget>) -> (Runtime, ElementId) {
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let caller = runtime.tree().element_with_key(&CALLER.into()).unwrap();
    runtime.tree().verify_invariants().unwrap();
    (runtime, caller)
}

fn counter(command: LogCommand, calls: &Rc<Cell<usize>>) -> Action<LogCommand> {
    let calls = calls.clone();
    Action::new(command, move || calls.set(calls.get() + 1))
}

#[cfg(debug_assertions)]
#[test]
fn a_mounted_recursive_override_reports_enablement_and_unwinds_without_sticking() {
    let cycles = Rc::new(Cell::new(true));
    let stored = Rc::new(RefCell::new(None::<Action<LogCommand>>));
    let outer_calls = Rc::new(Cell::new(0));
    let inner_calls = Rc::new(Cell::new(0));
    let outer = counter(LogCommand::Log, &outer_calls)
        .overridable()
        .enabled_when({
            let cycles = cycles.clone();
            let stored = Rc::downgrade(&stored);
            move || {
                !cycles.get()
                    || stored
                        .upgrade()
                        .unwrap()
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .is_enabled()
            }
        });
    *stored.borrow_mut() = Some(outer.clone());
    let inner = counter(LogCommand::Log, &inner_calls).overridable();
    let (mut runtime, element) = mount(action(outer, action(inner, caller())));
    let log = Intent::<LogCommand>::new(LogCommand::Log);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.invoke_action_at(element, &log)
    }))
    .unwrap_err();
    let diagnostic = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap();
    assert!(diagnostic.contains("debugAssertIsEnabledMutuallyRecursive"));
    assert_eq!((outer_calls.get(), inner_calls.get()), (0, 0));

    cycles.set(false);
    assert_eq!(
        runtime.invoke_action_at(element, &log),
        Some(ActionResult::Handled)
    );
    assert_eq!((outer_calls.get(), inner_calls.get()), (1, 0));
}

#[test]
fn an_override_cannot_delegate_a_foreign_intent_through_the_resolved_action_chain() {
    let rejected = Rc::new(Cell::new(false));
    let default = Rc::new(Cell::new(0));
    let foreign = Rc::new(Cell::new(0));
    let outer = Action::<LogCommand>::new(LogCommand::Log, || unreachable!()).on_override({
        let rejected = rejected.clone();
        move |invocation| {
            let result = invocation.try_invoke_default_with(&Intent::new(LogCommand::Foreign));
            assert!(matches!(result, Err(ActionOverrideIntentError)));
            let Err(error) = result else { unreachable!() };
            assert!(
                error
                    .to_string()
                    .contains("cannot be handled by this action override")
            );
            rejected.set(true);
            ActionResult::Ignored.into()
        }
    });
    let mut inner = Actions::<LogCommand>::typed();
    inner.register_action(counter(LogCommand::Log, &default).overridable());
    inner.register_action(counter(LogCommand::Foreign, &foreign));
    let (mut runtime, element) = mount(action(outer, ActionScope::new(Rc::new(inner), caller())));
    assert_eq!(
        runtime.invoke_action_at(element, &Intent::<LogCommand>::new(LogCommand::Log)),
        Some(ActionResult::Ignored)
    );
    assert!(rejected.get());
    assert_eq!((default.get(), foreign.get()), (0, 0));
}

#[test]
fn a_broad_do_nothing_behavior_can_override_a_more_specific_default() {
    let default = Rc::new(Cell::new(0));
    let outer = DoNothingAction::new(true).bind(LogCommand::Log);
    let inner = counter(LogCommand::Log, &default).overridable();
    let (mut runtime, element) = mount(action(outer, action(inner, caller())));
    assert_eq!(
        runtime.invoke_action_at(element, &Intent::<LogCommand>::new(LogCommand::Log)),
        Some(ActionResult::Handled)
    );
    assert_eq!(default.get(), 0);
}

#[test]
fn a_specific_ancestor_can_override_a_broad_do_nothing_default() {
    let outer_calls = Rc::new(Cell::new(0));
    let outer = counter(LogCommand::Log, &outer_calls).overridable();
    let inner = DoNothingAction::new(true)
        .bind(LogCommand::Log)
        .overridable();
    let (mut runtime, element) = mount(action(outer, action(inner, caller())));
    assert_eq!(
        runtime.invoke_action_at(element, &Intent::<LogCommand>::new(LogCommand::Log)),
        Some(ActionResult::Handled)
    );
    assert_eq!(outer_calls.get(), 1);
}

#[test]
fn an_incompatible_typed_action_lookup_does_not_attempt_a_cast_or_call_a_callback() {
    let calls = Rc::new(Cell::new(0));
    let (mut runtime, element) = mount(action(counter(LogCommand::Log, &calls), caller()));
    let other = Intent::<WrongType>::new(WrongType);
    assert!(
        runtime
            .tree()
            .maybe_find_action_at(element, &other)
            .is_none()
    );
    let error = runtime.tree().find_action_at(element, &other).unwrap_err();
    assert_eq!(error.command_type, std::any::type_name::<WrongType>());
    assert_eq!(runtime.invoke_action_at(element, &other), None);
    assert_eq!(calls.get(), 0);
}
