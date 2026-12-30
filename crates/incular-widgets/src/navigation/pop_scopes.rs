//! Pop scopes, nested navigator handoff, and retained back listeners.

use super::back_dispatch::{
    BackButtonDispatcher, BackDispatchReport, BackHandlerResult, BackRegistration, PopAttempt,
    WillPopCallback,
};
use crate::app_shell::RouterScope;
use crate::{
    BackButtonDispatcher as RouterBackDispatcher, BackCallbackSubscription,
    ChildBackButtonDispatcher, Widget,
};
use incular_core::reactivity::DependencySource;
use serde_json::Value;
use std::{
    any::Any,
    cell::{Cell, OnceCell, RefCell},
    future::Future,
    rc::Rc,
};

type PopCallback = Rc<dyn Fn(bool, Option<Value>)>;
type AnyPopCallback = Rc<dyn Fn(bool, Option<&dyn Any>)>;
type ResultCallback = Rc<dyn Fn(Option<Value>)>;
type AnyResultCallback = Rc<dyn Fn(Option<&dyn Any>)>;
type PopHandler = Rc<dyn Fn() -> PopAttempt>;

type BackCallback = Rc<dyn Fn() -> bool>;
type InstallBackRegistration = Rc<dyn Fn(&BackButtonDispatcher) -> Option<BackRegistration>>;

/// A retained legacy async veto for ordinary back navigation. Use PopScope
/// when a synchronous decision is needed before a predictive gesture.
#[derive(Clone)]
pub struct WillPopScope {
    child: Widget,
    install: InstallBackRegistration,
}

impl WillPopScope {
    #[must_use]
    pub fn new<F>(on_will_pop: impl Fn() -> F + 'static, child: impl Into<Widget>) -> Self
    where
        F: Future<Output = bool> + 'static,
    {
        let on_will_pop: WillPopCallback = Rc::new(move || Box::pin(on_will_pop()));
        Self {
            child: child.into(),
            install: Rc::new(move |dispatcher| {
                Some(dispatcher.register_will_pop(on_will_pop.clone()))
            }),
        }
    }

    /// Retains the same scope widget without registering a veto.
    #[must_use]
    pub fn without_veto(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            install: Rc::new(|_| None),
        }
    }

    /// Replaces the child without changing the callback registration.
    #[must_use]
    pub fn child(mut self, child: impl Into<Widget>) -> Self {
        self.child = child.into();
        self
    }
}

impl From<WillPopScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(scope: WillPopScope) -> Self {
        mount_back_registration(None, scope.install, None, scope.child)
    }
}

struct MountedBackRegistration {
    binding: RefCell<Option<BackBinding>>,
    routed: RefCell<Option<RouterBackBinding>>,
    /// Set while no route and no router is around the scope.
    own: OnceCell<Rc<BackButtonDispatcher>>,
}

impl MountedBackRegistration {
    /// Stands for the home route of an app that has no routes, as long as this
    /// scope is mounted. Scopes and listeners below it use it too.
    fn own_dispatcher(&self) -> Rc<BackButtonDispatcher> {
        let dispatcher = || BackButtonDispatcher::for_mounted_route(|| true, PopAttempt::unhandled);
        self.own.get_or_init(|| Rc::new(dispatcher())).clone()
    }
}

struct RouterBackBinding {
    parent: RouterBackDispatcher,
    callback: BackCallback,
    _lease: BackCallbackSubscription,
    _child: ChildBackButtonDispatcher,
}

struct BackBinding {
    dispatcher: BackButtonDispatcher,
    installer: InstallBackRegistration,
    _token: Option<BackRegistration>,
}

impl crate::tree::RetainedState for MountedBackRegistration {
    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

/// A reusable Widget descriptor may be cloned into multiple mounted
/// positions or survive removal. Each mount owns its own guard or
/// callback token, and changing its ambient dispatcher moves the token.
fn mount_back_registration(
    explicit_dispatcher: Option<BackButtonDispatcher>,
    install: InstallBackRegistration,
    routed_callback: Option<BackCallback>,
    child: Widget,
) -> Widget {
    Widget::mount_scoped_builder(
        |_| MountedBackRegistration {
            binding: RefCell::new(None),
            routed: RefCell::new(None),
            own: OnceCell::new(),
        },
        move |state, context| {
            if let (Some(callback), None) = (&routed_callback, &explicit_dispatcher)
                && let Some(parent) = context
                    .depend_on_shared::<RouterScope>()
                    .and_then(|scope| scope.back_dispatcher.clone())
            {
                drop(state.binding.take());
                let unchanged = state.routed.borrow().as_ref().is_some_and(|old| {
                    old.parent.same_dispatcher(&parent) && Rc::ptr_eq(&old.callback, callback)
                });
                if !unchanged {
                    drop(state.routed.take());
                    let dispatcher = parent.create_child();
                    let listen = callback.clone();
                    let lease = dispatcher.add_callback(move || listen());
                    dispatcher.take_priority();
                    state.routed.replace(Some(RouterBackBinding {
                        parent,
                        callback: callback.clone(),
                        _lease: lease,
                        _child: dispatcher,
                    }));
                }
                return child.clone();
            }
            drop(state.routed.take());
            let around = explicit_dispatcher
                .clone()
                .or_else(|| context.depend_on::<BackButtonDispatcher>());
            let (dispatcher, content) = match around {
                Some(dispatcher) => (dispatcher, child.clone()),
                None => {
                    let own = state.own_dispatcher();
                    let content = Widget::shared_environment_scope(own.clone(), child.clone());
                    ((*own).clone(), content)
                }
            };
            let mut binding = state.binding.borrow_mut();
            let unchanged = binding.as_ref().is_some_and(|old| {
                old.dispatcher.same_dispatcher(&dispatcher) && Rc::ptr_eq(&old.installer, &install)
            });
            if !unchanged {
                *binding = None;
                let token = install(&dispatcher);
                *binding = Some(BackBinding {
                    dispatcher,
                    installer: install.clone(),
                    _token: token,
                });
            }
            content
        },
    )
}

/// A declarative form chooses exactly one route guard family.
#[derive(Clone, Default)]
pub(crate) enum FormPopConfiguration {
    #[default]
    None,
    Modern {
        can_pop: bool,
        callback: Option<(bool, AnyPopCallback)>,
    },
    Legacy(WillPopCallback),
}

impl FormPopConfiguration {
    fn modern(&mut self) -> (&mut bool, &mut Option<(bool, AnyPopCallback)>) {
        if matches!(self, Self::None) {
            *self = Self::Modern {
                can_pop: true,
                callback: None,
            };
        }
        match self {
            Self::Modern { can_pop, callback } => (can_pop, callback),
            _ => panic!("Form on_will_pop cannot be combined with can_pop or a pop notification"),
        }
    }

    pub(crate) fn set_can_pop(&mut self, value: bool) {
        *self.modern().0 = value;
    }

    pub(crate) fn set_callback(&mut self, legacy_signature: bool, callback: AnyPopCallback) {
        let slot = self.modern().1;
        assert!(
            slot.as_ref()
                .is_none_or(|(old, _)| *old == legacy_signature),
            "Form on_pop_invoked cannot be combined with a result-aware callback",
        );
        *slot = Some((legacy_signature, callback));
    }

    pub(crate) fn set_legacy<F>(&mut self, callback: impl Fn() -> F + 'static)
    where
        F: Future<Output = bool> + 'static,
    {
        assert!(
            !matches!(self, Self::Modern { .. }),
            "Form on_will_pop cannot be combined with can_pop or a pop notification",
        );
        *self = Self::Legacy(Rc::new(move || Box::pin(callback())));
    }
}

enum FormPopMode {
    Modern(PopScopeController),
    Legacy(WillPopCallback),
}

struct FormPopBinding {
    dispatcher: BackButtonDispatcher,
    mode: FormPopMode,
    _registration: BackRegistration,
}

#[derive(Default)]
pub(crate) struct MountedFormPop(RefCell<Option<FormPopBinding>>);

impl MountedFormPop {
    pub(crate) fn clear(&self) {
        drop(self.0.take());
    }

    pub(crate) fn update(&self, context: &crate::BuildContext<'_>, config: &FormPopConfiguration) {
        if matches!(config, FormPopConfiguration::None) {
            self.clear();
            return;
        }
        let Some(dispatcher) = context.depend_on::<BackButtonDispatcher>() else {
            self.clear();
            return;
        };
        let old = self.0.take();
        if let Some(old) = old {
            let retained = old.dispatcher.same_dispatcher(&dispatcher)
                && match (&old.mode, config) {
                    (
                        FormPopMode::Modern(controller),
                        FormPopConfiguration::Modern { can_pop, callback },
                    ) => {
                        controller.replace_any_result_callback(
                            callback.as_ref().map(|(_, callback)| callback.clone()),
                        );
                        controller.set_can_pop(*can_pop);
                        true
                    }
                    (FormPopMode::Legacy(current), FormPopConfiguration::Legacy(next)) => {
                        Rc::ptr_eq(current, next)
                    }
                    _ => false,
                };
            if retained {
                self.0.replace(Some(old));
                return;
            }
            drop(old);
        }
        let (mode, registration) = match config {
            FormPopConfiguration::Modern { can_pop, callback } => {
                let controller = PopScopeController::new();
                controller.replace_any_result_callback(
                    callback.as_ref().map(|(_, callback)| callback.clone()),
                );
                controller.set_can_pop(*can_pop);
                let registration = controller.register(&dispatcher);
                (FormPopMode::Modern(controller), registration)
            }
            FormPopConfiguration::Legacy(callback) => (
                FormPopMode::Legacy(callback.clone()),
                dispatcher.register_will_pop(callback.clone()),
            ),
            FormPopConfiguration::None => unreachable!("unconfigured forms have no route guard"),
        };
        self.0.replace(Some(FormPopBinding {
            dispatcher,
            mode,
            _registration: registration,
        }));
    }
}

#[derive(Default)]
struct PopScopeState {
    can_pop: bool,
    callback: Option<PopCallback>,
    any_callback: Option<AnyPopCallback>,
}

/// Retained state owner for [`PopScope`].
#[derive(Clone)]
pub struct PopScopeController {
    state: Rc<RefCell<PopScopeState>>,
    can_pop_changes: DependencySource,
}

impl Default for PopScopeController {
    /// A fresh scope may pop, matching the constructor contract, the
    /// sibling nested handler, and the platform convention: blocking is
    /// opt-in through [`Self::set_can_pop`], never the silent default.
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(PopScopeState {
                can_pop: true,
                callback: None,
                any_callback: None,
            })),
            can_pop_changes: DependencySource::default(),
        }
    }
}

impl PopScopeController {
    /// Creates a controller whose route may initially pop.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current pop permission.
    #[must_use]
    pub fn can_pop(&self) -> bool {
        self.state.borrow().can_pop
    }

    /// Updates the pop permission without replacing the retained widget.
    pub fn set_can_pop(&self, can_pop: bool) {
        let changed = std::mem::replace(&mut self.state.borrow_mut().can_pop, can_pop) != can_pop;
        if changed {
            self.can_pop_changes.notify();
        }
    }

    /// Installs a callback receiving the final did-pop bit and JSON result.
    pub fn set_on_pop_invoked_with_result(&self, callback: impl Fn(bool, Option<Value>) + 'static) {
        let mut state = self.state.borrow_mut();
        state.callback = Some(Rc::new(callback));
        state.any_callback = None;
    }

    /// Installs an observer of the original programmatic result. The result
    /// can be downcast without cloning or JSON encoding it.
    pub fn set_on_pop_invoked_with_any_result(
        &self,
        callback: impl Fn(bool, Option<&dyn Any>) + 'static,
    ) {
        self.replace_any_result_callback(Some(Rc::new(callback)));
    }

    fn replace_any_result_callback(&self, callback: Option<AnyPopCallback>) {
        let mut state = self.state.borrow_mut();
        state.any_callback = callback;
        state.callback = None;
    }

    /// Installs the compatibility callback that ignores the route result.
    pub fn set_on_pop_invoked(&self, callback: impl Fn(bool) + 'static) {
        self.set_on_pop_invoked_with_result(move |did_pop, _| callback(did_pop));
    }

    /// Invokes the registered callback after a portable pop attempt.
    pub fn invoke_pop(&self, did_pop: bool, result: Option<Value>) {
        self.invoke_result(did_pop, result.as_ref().map(|value| value as &dyn Any));
    }

    fn invoke_result(&self, did_pop: bool, result: Option<&dyn Any>) {
        let (legacy, typed) = {
            let state = self.state.borrow();
            (state.callback.clone(), state.any_callback.clone())
        };
        if let Some(typed) = typed {
            typed(did_pop, result);
        } else if let Some(legacy) = legacy {
            legacy(
                did_pop,
                result
                    .and_then(|value| value.downcast_ref::<Value>())
                    .cloned(),
            );
        }
    }

    /// Registers the controller as a pop guard in the supplied dispatcher.
    pub fn register(&self, dispatcher: &BackButtonDispatcher) -> BackRegistration {
        let can_pop = self.clone();
        let portable = self.clone();
        let typed = self.clone();
        dispatcher.register_typed_pop_scope(
            move || can_pop.can_pop(),
            move |attempt| portable.invoke_pop(attempt.did_pop, attempt.result),
            move |did_pop, result| typed.invoke_result(did_pop, result),
            &self.can_pop_changes,
        )
    }
}

/// Reports attempted route pops and can block the route stack before the
/// navigation fallback runs. Around content without a route, it guards the
/// app's only page: while it blocks, Android's Back does not leave the app.
#[derive(Clone)]
pub struct PopScope {
    controller: PopScopeController,
    dispatcher: Option<BackButtonDispatcher>,
    child: Widget,
}

impl PopScope {
    /// Creates a pop scope around `child`.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            controller: PopScopeController::new(),
            dispatcher: None,
            child: child.into(),
        }
    }

    /// Reuses an externally owned retained controller.
    #[must_use]
    pub fn with_controller(controller: PopScopeController, child: impl Into<Widget>) -> Self {
        Self {
            controller,
            dispatcher: None,
            child: child.into(),
        }
    }

    /// Sets whether the enclosing route may pop.
    #[must_use]
    pub fn can_pop(self, can_pop: bool) -> Self {
        self.controller.set_can_pop(can_pop);
        self
    }

    /// Installs Flutter's legacy did-pop callback shape.
    #[must_use]
    pub fn on_pop_invoked(self, callback: impl Fn(bool) + 'static) -> Self {
        self.controller.set_on_pop_invoked(callback);
        self
    }

    /// Installs the result-aware pop callback.
    #[must_use]
    pub fn on_pop_invoked_with_result(
        self,
        callback: impl Fn(bool, Option<Value>) + 'static,
    ) -> Self {
        self.controller.set_on_pop_invoked_with_result(callback);
        self
    }

    /// Receives the original type-erased result of a programmatic attempt,
    /// including an opaque result supplied to a rejected pop.
    #[must_use]
    pub fn on_pop_invoked_with_any_result(
        self,
        callback: impl Fn(bool, Option<&dyn Any>) + 'static,
    ) -> Self {
        self.controller.set_on_pop_invoked_with_any_result(callback);
        self
    }

    /// Supplies the dispatcher used by this retained scope.  When omitted,
    /// conversion looks up the nearest ambient `BackButtonDispatcher`.
    #[must_use]
    pub fn dispatcher(mut self, dispatcher: BackButtonDispatcher) -> Self {
        self.dispatcher = Some(dispatcher);
        self
    }

    /// Returns the retained controller.
    #[must_use]
    pub fn controller(&self) -> PopScopeController {
        self.controller.clone()
    }

    /// Registers this scope manually and returns its lifecycle token.
    pub fn register(&self, dispatcher: &BackButtonDispatcher) -> BackRegistration {
        self.controller.register(dispatcher)
    }
}

impl From<PopScope> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: PopScope) -> Self {
        let controller = value.controller;
        mount_back_registration(
            value.dispatcher,
            Rc::new(move |dispatcher| Some(controller.register(dispatcher))),
            None,
            value.child,
        )
    }
}

#[derive(Default)]
struct NavigatorPopHandlerState {
    enabled: bool,
    can_pop: bool,
    on_pop: Option<ResultCallback>,
    on_any_pop: Option<AnyResultCallback>,
    pop_handler: Option<PopHandler>,
}

/// Retained state owner for [`NavigatorPopHandler`].
#[derive(Clone)]
pub struct NavigatorPopHandlerController {
    state: Rc<RefCell<NavigatorPopHandlerState>>,
    can_pop_changes: DependencySource,
}

impl Default for NavigatorPopHandlerController {
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(NavigatorPopHandlerState {
                enabled: true,
                can_pop: true,
                ..NavigatorPopHandlerState::default()
            })),
            can_pop_changes: DependencySource::default(),
        }
    }
}

impl NavigatorPopHandlerController {
    /// Creates an enabled handler that initially claims nested-pop ownership.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets whether this nested handler participates in back dispatch.
    pub fn set_enabled(&self, enabled: bool) {
        let changed = {
            let mut state = self.state.borrow_mut();
            std::mem::replace(&mut state.enabled, enabled) != enabled
        };
        if changed {
            self.can_pop_changes.notify();
        }
    }

    /// Returns whether this handler is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.state.borrow().enabled
    }

    /// Updates whether the nested navigator currently owns a pop.
    pub fn set_can_pop(&self, can_pop: bool) {
        let changed = {
            let mut state = self.state.borrow_mut();
            std::mem::replace(&mut state.can_pop, can_pop) != can_pop
        };
        if changed {
            self.can_pop_changes.notify();
        }
    }

    /// Returns the nested navigator's current pop ownership.
    #[must_use]
    pub fn can_pop(&self) -> bool {
        self.state.borrow().can_pop
    }

    /// Installs a callback that receives a nested navigator's pop result.
    pub fn set_on_pop_with_result(&self, callback: impl Fn(Option<Value>) + 'static) {
        let mut state = self.state.borrow_mut();
        state.on_pop = Some(Rc::new(callback));
        state.on_any_pop = None;
    }

    /// Installs a callback that borrows the caller's original result.
    pub fn set_on_typed_pop_with_result<T: 'static>(
        &self,
        callback: impl Fn(Option<&T>) + 'static,
    ) {
        let mut state = self.state.borrow_mut();
        state.on_any_pop = Some(Rc::new(move |value| {
            callback(value.and_then(|value| value.downcast_ref::<T>()))
        }));
        state.on_pop = None;
    }

    fn owns_pop(&self) -> bool {
        let state = self.state.borrow();
        state.enabled && state.can_pop
    }

    fn notify_result(&self, result: Option<&dyn Any>) {
        let (portable, typed) = {
            let state = self.state.borrow();
            (state.on_pop.clone(), state.on_any_pop.clone())
        };
        if let Some(typed) = typed {
            typed(result);
        } else if let Some(portable) = portable {
            portable(result.and_then(|value| {
                value
                    .downcast_ref::<Value>()
                    .cloned()
                    .or_else(|| value.downcast_ref::<String>().cloned().map(Value::String))
                    .or_else(|| {
                        value
                            .downcast_ref::<&str>()
                            .map(|text| Value::String((*text).to_owned()))
                    })
            }));
        }
    }

    fn register_parent_guard(&self, dispatcher: &BackButtonDispatcher) -> BackRegistration {
        let (guard, portable, typed) = (self.clone(), self.clone(), self.clone());
        dispatcher.register_typed_pop_scope(
            move || !guard.owns_pop(),
            move |attempt| {
                if !attempt.did_pop && attempt.handled && portable.owns_pop() {
                    portable.notify_result(attempt.result.as_ref().map(|value| value as &dyn Any));
                }
            },
            move |did_pop, result| {
                if !did_pop && typed.owns_pop() {
                    typed.notify_result(result);
                }
            },
            &self.can_pop_changes,
        )
    }

    /// Installs the compatibility callback that ignores the nested result.
    pub fn set_on_pop(&self, callback: impl Fn() + 'static) {
        self.set_on_pop_with_result(move |_| callback());
    }

    /// Supplies the actual nested pop operation.
    pub fn set_pop_handler(&self, handler: impl Fn() -> PopAttempt + 'static) {
        self.state.borrow_mut().pop_handler = Some(Rc::new(handler));
    }

    /// Uses a nested widget dispatcher as the actual pop operation.
    pub fn set_nested_dispatcher(&self, dispatcher: BackButtonDispatcher) {
        self.set_pop_handler(move || pop_attempt_from_report(dispatcher.dispatch_back()));
    }

    /// Attempts the nested pop.  A handler that claims ownership consumes the
    /// platform action even when its result reports `did_pop == false`.
    #[must_use]
    pub fn handle_back(&self) -> BackHandlerResult {
        let (enabled, can_pop, handler) = {
            let state = self.state.borrow();
            (state.enabled, state.can_pop, state.pop_handler.clone())
        };
        if !enabled || !can_pop {
            return BackHandlerResult::unhandled();
        }
        let attempt = handler.map_or_else(PopAttempt::unhandled, |handler| handler());
        if !attempt.handled {
            return BackHandlerResult::unhandled();
        }
        self.notify_result(attempt.result.as_ref().map(|value| value as &dyn Any));
        BackHandlerResult::from_pop(attempt)
    }

    /// Registers this nested handler in a parent dispatcher.
    pub fn register(&self, dispatcher: &BackButtonDispatcher) -> BackRegistration {
        let controller = self.clone();
        dispatcher.add_handler(move || controller.handle_back())
    }
}

/// Gives a nested navigator first refusal of platform back actions.
#[derive(Clone)]
pub struct NavigatorPopHandler {
    controller: NavigatorPopHandlerController,
    dispatcher: Option<BackButtonDispatcher>,
    observe_child_navigation: bool,
    child: Widget,
}

impl NavigatorPopHandler {
    /// Creates a nested navigator pop handler around `child`.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        let controller = NavigatorPopHandlerController::new();
        controller.set_can_pop(false);
        Self {
            controller,
            dispatcher: None,
            observe_child_navigation: true,
            child: child.into(),
        }
    }

    /// Reuses an externally owned nested-handler controller.
    #[must_use]
    pub fn with_controller(
        controller: NavigatorPopHandlerController,
        child: impl Into<Widget>,
    ) -> Self {
        Self {
            controller,
            dispatcher: None,
            observe_child_navigation: false,
            child: child.into(),
        }
    }

    /// Enables or disables nested pop ownership.
    #[must_use]
    pub fn enabled(self, enabled: bool) -> Self {
        self.controller.set_enabled(enabled);
        self
    }

    /// Sets the nested navigator's current pop state.
    #[must_use]
    pub fn can_pop(mut self, can_pop: bool) -> Self {
        self.observe_child_navigation = false;
        self.controller.set_can_pop(can_pop);
        self
    }

    /// Installs the legacy callback shape.
    #[must_use]
    pub fn on_pop(self, callback: impl Fn() + 'static) -> Self {
        self.controller.set_on_pop(callback);
        self
    }

    /// Installs the result-aware nested callback.
    #[must_use]
    pub fn on_pop_with_result(self, callback: impl Fn(Option<Value>) + 'static) -> Self {
        self.controller.set_on_pop_with_result(callback);
        self
    }

    /// Receives a borrowed typed result that a parent pop passed to this handler.
    #[must_use]
    pub fn on_typed_pop_with_result<T: 'static>(
        self,
        callback: impl Fn(Option<&T>) + 'static,
    ) -> Self {
        self.controller.set_on_typed_pop_with_result(callback);
        self
    }

    /// Installs the nested widget dispatcher that performs the actual pop.
    #[must_use]
    pub fn nested_dispatcher(self, dispatcher: BackButtonDispatcher) -> Self {
        self.controller.set_nested_dispatcher(dispatcher);
        self
    }

    /// Supplies the parent dispatcher used by this retained handler.  When
    /// omitted, conversion looks up the nearest ambient dispatcher.
    #[must_use]
    pub fn dispatcher(mut self, dispatcher: BackButtonDispatcher) -> Self {
        self.dispatcher = Some(dispatcher);
        self
    }

    /// Returns the retained nested-handler controller.
    #[must_use]
    pub fn controller(&self) -> NavigatorPopHandlerController {
        self.controller.clone()
    }

    /// Registers the handler manually and returns its lifecycle token.
    pub fn register(&self, dispatcher: &BackButtonDispatcher) -> BackRegistration {
        self.controller.register(dispatcher)
    }
}

impl From<NavigatorPopHandler> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: NavigatorPopHandler) -> Self {
        let controller = value.controller;
        let child = if value.observe_child_navigation {
            crate::NotificationListener::new(value.child)
                .on::<crate::NavigationNotification>({
                    let controller = controller.clone();
                    move |notice| {
                        controller.set_can_pop(notice.can_handle_pop);
                        false
                    }
                })
                .into()
        } else {
            value.child
        };
        let guard = mount_back_registration(
            value.dispatcher.clone(),
            Rc::new({
                let controller = controller.clone();
                move |dispatcher| Some(controller.register_parent_guard(dispatcher))
            }),
            None,
            child,
        );
        mount_back_registration(
            value.dispatcher,
            Rc::new(move |dispatcher| Some(controller.register(dispatcher))),
            None,
            guard,
        )
    }
}

/// Converts a nested dispatcher report to a pop attempt for an enclosing
/// handler.
fn pop_attempt_from_report(report: BackDispatchReport) -> PopAttempt {
    report.pop.unwrap_or_else(|| {
        if report.blocked {
            PopAttempt::blocked()
        } else if report.handled {
            PopAttempt::rejected()
        } else {
            PopAttempt::unhandled()
        }
    })
}

/// Listens for a platform/system back button at a retained widget boundary.
#[derive(Clone)]
pub struct BackButtonListener {
    callback: Option<BackCallback>,
    dispatcher: Option<BackButtonDispatcher>,
    child: Widget,
}

impl BackButtonListener {
    /// Creates a listener around `child`.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            callback: None,
            dispatcher: None,
            child: child.into(),
        }
    }

    /// Installs the callback.  Returning `true` consumes the back action;
    /// returning `false` lets older/parent handlers continue.
    #[must_use]
    pub fn on_back_button_pressed(mut self, callback: impl Fn() -> bool + 'static) -> Self {
        self.callback = Some(Rc::new(callback));
        self
    }

    /// Supplies the dispatcher used by this listener.  When omitted,
    /// the listener uses its nearest Router's dispatcher or the ambient
    /// Navigator dispatcher when not inside a configured Router.
    #[must_use]
    pub fn dispatcher(mut self, dispatcher: BackButtonDispatcher) -> Self {
        self.dispatcher = Some(dispatcher);
        self
    }

    /// Registers the callback manually and returns its lifecycle token.
    pub fn register(&self, dispatcher: &BackButtonDispatcher) -> Option<BackRegistration> {
        self.callback
            .clone()
            .map(|callback| dispatcher.add_callback(move || callback()))
    }
}

impl From<BackButtonListener> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: BackButtonListener) -> Self {
        let Some(callback) = value.callback else {
            // Removing the callback releases the mounted registration at
            // update time, even before the replacement child is laid out.
            return Widget::layout_builder(move |_, _| value.child.clone());
        };
        mount_back_registration(
            value.dispatcher,
            Rc::new({
                let callback = callback.clone();
                move |dispatcher| {
                    let callback = callback.clone();
                    Some(dispatcher.add_callback(move || callback()))
                }
            }),
            Some(callback),
            value.child,
        )
    }
}
