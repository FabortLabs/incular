#![cfg(debug_assertions)]

use std::{cell::Cell, rc::Rc};

use incular_core::DiagnosticLevel;
use incular_widgets::{Action, ActionScope, Actions, Intent, ScopedActionDispatcher, SizedBox};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TestIntent;

fn displayed(scope: &ActionScope) -> Vec<String> {
    scope
        .debug_properties()
        .into_iter()
        .map(|node| {
            let rendered = node.to_string_deep(DiagnosticLevel::Info);
            let mut output = String::new();
            let mut chars = rendered.chars();
            while let Some(ch) = chars.next() {
                output.push(ch);
                if ch == '#' {
                    for _ in 0..5 {
                        assert!(chars.next().is_some_and(|c| c.is_ascii_hexdigit()));
                        output.push('0');
                    }
                }
            }
            output.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect()
}

fn dispatcher() -> Rc<ScopedActionDispatcher> {
    Rc::new(|invocation| invocation.invoke())
}

#[test]
fn a_default_intent_has_no_extra_diagnostic_properties() {
    let intent = Intent::<TestIntent>::new(TestIntent);
    assert!(intent.debug_properties().is_empty());
}

#[test]
fn empty_actions_can_report_an_explicit_dispatcher_and_an_empty_map() {
    let scope = ActionScope::new(Rc::new(Actions::<TestIntent>::typed()), SizedBox::shrink())
        .dispatcher(dispatcher());
    assert_eq!(
        displayed(&scope),
        ["dispatcher: ActionDispatcher#00000", "actions: {}"]
    );
}

#[test]
fn action_scope_reports_the_actual_typed_registration_without_invoking_it() {
    let invocations = Rc::new(Cell::new(0));
    let mut actions = Actions::<TestIntent>::typed();
    actions.register_action(
        Action::new(TestIntent, {
            let invocations = invocations.clone();
            move || invocations.set(invocations.get() + 1)
        })
        .debug_label("TestAction"),
    );
    let scope = ActionScope::new(Rc::new(actions), SizedBox::shrink()).dispatcher(dispatcher());
    assert_eq!(
        displayed(&scope),
        [
            "dispatcher: ActionDispatcher#00000",
            "actions: {TestIntent: TestAction#00000}",
        ]
    );
    assert_eq!(invocations.get(), 0);
}
