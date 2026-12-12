use std::{
    cell::RefCell,
    hash::{Hash, Hasher},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Action, ActionResult, ActionScope, Actions, Intent, SizedBox, Widget};

type Log = Rc<RefCell<Vec<&'static str>>>;

#[derive(Clone)]
struct Command {
    kind: u8,
    log: Log,
}

// Flutter dispatches this intent by its type, not by its output destination.
impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

impl Eq for Command {}

impl Hash for Command {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        self.kind.hash(hasher);
    }
}

fn log_intent(log: &Log) -> Intent<Command> {
    Intent::new(Command {
        kind: 1,
        log: log.clone(),
    })
}

fn mount(action: Action<Command>, child: impl Into<Widget>) -> ActionScope {
    let mut actions = Actions::typed();
    actions.register_action(action.overridable());
    ActionScope::new(Rc::new(actions), child)
}

#[test]
fn an_override_can_replace_the_intent_payload_for_the_rest_of_the_chain() {
    let original = Log::default();
    let new_log = Log::default();
    let key = log_intent(&Log::default());
    let one = Action::<Command>::new(key.clone(), || {
        unreachable!("outer scope handles as override")
    })
    .on_override(|call| {
        let log = &call.intent().command().log;
        log.borrow_mut().push("action1.invokeAsOverride-pre-super");
        let result = call.invoke_default();
        log.borrow_mut().push("action1.invokeAsOverride-post-super");
        result
    });
    let redirected = new_log.clone();
    let two = Action::<Command>::new(key.clone(), || {
        unreachable!("middle scope handles as override")
    })
    .on_override(move |call| {
        // Replacing the routing key would target an unrelated action.
        let unrelated: Intent<Command> = Intent::new(Command {
            kind: 2,
            log: redirected.clone(),
        });
        assert_eq!(
            call.invoke_default_with(&unrelated).result(),
            ActionResult::Ignored
        );
        redirected
            .borrow_mut()
            .push("action2.invokeAsOverride-pre-super");
        let result = call.invoke_default_with(&log_intent(&redirected));
        redirected
            .borrow_mut()
            .push("action2.invokeAsOverride-post-super");
        result
    });
    let three = Action::<Command>::with_handler(key, |intent| {
        intent.command().log.borrow_mut().push("action3.invoke");
        true
    });
    let caller = Widget::from(SizedBox::shrink()).with_key(44_u64);
    let mut runtime = Runtime::new(mount(one, mount(two, mount(three, caller))).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
    let caller = runtime.tree().element_with_key(&44_u64.into()).unwrap();
    assert_eq!(
        runtime.invoke_action_at(caller, &log_intent(&original)),
        Some(ActionResult::Handled)
    );
    assert_eq!(
        &*original.borrow(),
        &[
            "action1.invokeAsOverride-pre-super",
            "action1.invokeAsOverride-post-super"
        ]
    );
    assert_eq!(
        &*new_log.borrow(),
        &[
            "action2.invokeAsOverride-pre-super",
            "action3.invoke",
            "action2.invokeAsOverride-post-super"
        ]
    );
}
