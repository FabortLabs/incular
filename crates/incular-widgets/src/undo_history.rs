//! Mount-owned undo/redo history for a typed, observable value.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    fmt,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_animation::scheduler::{
    FrameDeadlineHandle, current_frame_time, current_system_frame_time, schedule_frame,
    schedule_frame_deadline,
};
use incular_core::{
    ChangeNotifierSubscription, ValueNotifier, reactivity::Subscription, time::Instant,
};
use incular_gestures::FocusNodeSubscription;
use incular_platform::UndoDirection;

use crate::{FocusNode, UndoHistoryController, UndoHistoryValue, Widget, tree::RetainedState};

type Separator<T> = Rc<dyn Fn(Option<&T>, &T) -> bool>;
type Modifier<T> = Rc<dyn Fn(T) -> T>;

/// Optional policy for a value-backed undo history.
#[derive(Clone)]
pub struct UndoHistoryOptions<T> {
    controller: Option<UndoHistoryController>,
    should_record: Option<Separator<T>>,
    modifier: Option<Modifier<T>>,
}

impl<T> Default for UndoHistoryOptions<T> {
    fn default() -> Self {
        Self {
            controller: None,
            should_record: None,
            modifier: None,
        }
    }
}

impl<T> UndoHistoryOptions<T> {
    #[must_use]
    pub fn controller(mut self, controller: UndoHistoryController) -> Self {
        self.controller = Some(controller);
        self
    }

    #[must_use]
    pub fn should_change_undo_stack(
        mut self,
        callback: impl Fn(Option<&T>, &T) -> bool + 'static,
    ) -> Self {
        self.should_record = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn undo_stack_modifier(mut self, callback: impl Fn(T) -> T + 'static) -> Self {
        self.modifier = Some(Rc::new(callback));
        self
    }
}

#[derive(Clone)]
struct Tracked<T> {
    value: ValueNotifier<T>,
    focus: FocusNode,
    on_triggered: Rc<dyn Fn(T)>,
    options: UndoHistoryOptions<T>,
}

/// Tracks a typed value's history over time. The older editor-only constructor
/// remains available as a convenience for capping an EditableText history.
#[derive(Clone)]
pub struct UndoHistory<T = ()> {
    child: Widget,
    tracked: Option<Tracked<T>>,
    max_entries: Option<usize>,
}

impl<T> fmt::Debug for UndoHistory<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UndoHistory")
            .field("child", &self.child)
            .field("tracks_value", &self.tracked.is_some())
            .field("max_entries", &self.max_entries)
            .finish()
    }
}

impl<T> PartialEq for UndoHistory<T> {
    fn eq(&self, other: &Self) -> bool {
        self.child == other.child
            && self.max_entries == other.max_entries
            && match (&self.tracked, &other.tracked) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.value.dependency_source().id() == b.value.dependency_source().id()
                        && a.focus == b.focus
                        && Rc::ptr_eq(&a.on_triggered, &b.on_triggered)
                        && a.options.controller == b.options.controller
                        && same_callback(&a.options.should_record, &b.options.should_record)
                        && same_callback(&a.options.modifier, &b.options.modifier)
                }
                _ => false,
            }
    }
}

fn same_callback<T: ?Sized>(a: &Option<Rc<T>>, b: &Option<Rc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

impl UndoHistory<()> {
    /// Sets the editor history capacity to its default of 100 entries.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            tracked: None,
            max_entries: Some(100),
        }
    }
}

impl<T: Clone + PartialEq + 'static> UndoHistory<T> {
    /// Begins recording the supplied notifier when mounted. The child owns
    /// the supplied focus node. When triggered, write the restored value back
    /// to the notifier in the callback; that write is not recorded again.
    #[must_use]
    pub fn track(
        value: ValueNotifier<T>,
        focus_node: FocusNode,
        on_triggered: impl Fn(T) + 'static,
        child: impl Into<Widget>,
    ) -> Self {
        Self::track_with_options(
            value,
            focus_node,
            on_triggered,
            child,
            UndoHistoryOptions::default(),
        )
    }

    /// Tracks a value with an explicit controller or recording policy.
    #[must_use]
    pub fn track_with_options(
        value: ValueNotifier<T>,
        focus_node: FocusNode,
        on_triggered: impl Fn(T) + 'static,
        child: impl Into<Widget>,
        options: UndoHistoryOptions<T>,
    ) -> Self {
        Self {
            child: child.into(),
            tracked: Some(Tracked {
                value,
                focus: focus_node,
                on_triggered: Rc::new(on_triggered),
                options,
            }),
            max_entries: None,
        }
    }

    /// Limits how many earlier committed values undo can reach. Zero keeps
    /// the current value without storing an earlier one.
    #[must_use]
    pub fn max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = Some(max_entries);
        self
    }
}

impl<T: Clone + PartialEq + 'static> From<UndoHistory<T>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(widget: UndoHistory<T>) -> Self {
        let Some(tracked) = widget.tracked else {
            return widget
                .child
                .with_undo_history_max_entries(widget.max_entries.unwrap_or(100));
        };
        Widget::mount_scoped_builder(
            |_| MountedHistory::<T>::new(),
            move |state, _| {
                state.configure(&tracked, widget.max_entries);
                let scope = state.undo_scope.get_or_init(|| {
                    let client: Rc<dyn ValueUndoClient> = state.clone();
                    Rc::new(ValueUndoScope(Rc::downgrade(&client)))
                });
                Widget::shared_environment_scope(scope.clone(), widget.child.clone())
            },
        )
    }
}

struct History<T> {
    entries: VecDeque<T>,
    at: usize,
    last_observed: Option<T>,
    pending: Option<(T, FrameDeadlineHandle)>,
}

impl<T: PartialEq> History<T> {
    fn commit(&mut self, value: T, max_entries: Option<usize>) {
        if self.entries.get(self.at) == Some(&value) {
            return;
        }
        self.entries.truncate(self.at + 1);
        self.entries.push_back(value);
        while max_entries.is_some_and(|limit| self.entries.len() - 1 > limit) {
            self.entries.pop_front();
        }
        self.at = self.entries.len() - 1;
    }

    fn availability(&self) -> UndoHistoryValue {
        UndoHistoryValue {
            can_undo: self.at > 0,
            can_redo: self.at + 1 < self.entries.len(),
        }
    }
}

struct MountedHistory<T> {
    config: RefCell<Option<Tracked<T>>>,
    history: RefCell<History<T>>,
    capacity: Cell<Option<usize>>,
    publication_revision: Cell<u64>,
    internal_controller: UndoHistoryController,
    undo_scope: OnceCell<Rc<ValueUndoScope>>,
    value_subscription: RefCell<Option<Subscription>>,
    focus_subscription: RefCell<Option<FocusNodeSubscription>>,
    command_subscriptions:
        RefCell<Option<(ChangeNotifierSubscription, ChangeNotifierSubscription)>>,
    triggering: Cell<bool>,
}

impl<T: Clone + PartialEq + 'static> RetainedState for MountedHistory<T> {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.value_subscription.borrow_mut().take();
        self.focus_subscription.borrow_mut().take();
        self.command_subscriptions.borrow_mut().take();
        self.history.borrow_mut().pending.take();
        self.config.borrow_mut().take();
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl<T: Clone + PartialEq + 'static> MountedHistory<T> {
    fn new() -> Self {
        Self {
            config: RefCell::new(None),
            history: RefCell::new(History {
                entries: VecDeque::new(),
                at: 0,
                last_observed: None,
                pending: None,
            }),
            capacity: Cell::new(None),
            publication_revision: Cell::new(0),
            internal_controller: UndoHistoryController::default(),
            undo_scope: OnceCell::new(),
            value_subscription: RefCell::new(None),
            focus_subscription: RefCell::new(None),
            command_subscriptions: RefCell::new(None),
            triggering: Cell::new(false),
        }
    }

    fn configure(self: &Rc<Self>, config: &Tracked<T>, capacity: Option<usize>) {
        let previous = self.config.replace(Some(config.clone()));
        self.capacity.set(capacity);
        let value_id = config.value.dependency_source().id();
        if previous
            .as_ref()
            .is_none_or(|p| p.value.dependency_source().id() != value_id)
        {
            self.history.borrow_mut().entries.clear();
            self.history.borrow_mut().at = 0;
            let weak = Rc::downgrade(self);
            self.value_subscription
                .replace(Some(config.value.add_listener(move || {
                    if let Some(state) = weak.upgrade() {
                        state.record();
                    }
                })));
        }
        if previous
            .as_ref()
            .is_none_or(|p| p.options.controller != config.options.controller)
        {
            let controller = self.controller(config);
            let weak = Rc::downgrade(self);
            let undo = controller.on_undo().add_listener(move || {
                if let Some(state) = weak.upgrade() {
                    state.apply(UndoDirection::Undo);
                }
            });
            let weak = Rc::downgrade(self);
            let redo = controller.on_redo().add_listener(move || {
                if let Some(state) = weak.upgrade() {
                    state.apply(UndoDirection::Redo);
                }
            });
            self.command_subscriptions.replace(Some((undo, redo)));
        }
        if previous.as_ref().is_none_or(|p| p.focus != config.focus) {
            let weak = Rc::downgrade(self);
            self.focus_subscription
                .replace(Some(config.focus.observe(move || {
                    if let Some(state) = weak.upgrade() {
                        let config = state.config.borrow().clone();
                        if let Some(config) = config.filter(|config| config.focus.has_focus()) {
                            state.publish(&config);
                        }
                    }
                })));
        }
        if previous.is_none() {
            self.record();
            if config.focus.has_focus() {
                self.publish(config);
            }
        }
    }

    fn controller(&self, config: &Tracked<T>) -> UndoHistoryController {
        config
            .options
            .controller
            .clone()
            .unwrap_or_else(|| self.internal_controller.clone())
    }

    fn publish(&self, config: &Tracked<T>) {
        let status = self.history.borrow().availability();
        self.publication_revision
            .set(self.publication_revision.get().wrapping_add(1));
        self.controller(config).set_value(status);
        if config.focus.has_focus() {
            schedule_frame();
        }
    }

    fn record(self: &Rc<Self>) {
        if self.triggering.get() {
            return;
        }
        let Some(config) = self.config.borrow().clone() else {
            return;
        };
        let value = config.value.value_untracked();
        let last = self.history.borrow().last_observed.clone();
        if last.as_ref() == Some(&value)
            || config
                .options
                .should_record
                .as_ref()
                .is_some_and(|accept| !accept(last.as_ref(), &value))
        {
            return;
        }
        let value = match &config.options.modifier {
            Some(modify) => modify(value),
            None => value,
        };
        let mut history = self.history.borrow_mut();
        if history.last_observed.as_ref() == Some(&value) {
            return;
        }
        history.last_observed = Some(value.clone());
        if let Some((pending, _)) = &mut history.pending {
            *pending = value;
            return;
        }
        let now = current_frame_time()
            .and_then(|_| current_system_frame_time())
            .unwrap_or_else(Instant::now);
        let weak = Rc::downgrade(self);
        let timer = schedule_frame_deadline(now + Duration::from_millis(500), move |_| {
            if let Some(state) = weak.upgrade() {
                state.flush();
            }
        });
        history.pending = Some((value, timer));
    }

    fn flush(&self) {
        let Some(config) = self.config.borrow().clone() else {
            return;
        };
        {
            let mut history = self.history.borrow_mut();
            let Some((value, _)) = history.pending.take() else {
                return;
            };
            history.commit(value, self.capacity.get());
        }
        self.publish(&config);
    }

    fn apply(&self, direction: UndoDirection) -> bool {
        let Some(config) = self.config.borrow().clone() else {
            return false;
        };
        let next = {
            let mut history = self.history.borrow_mut();
            if history.entries.is_empty() {
                return false;
            }
            match direction {
                UndoDirection::Undo => {
                    if history.pending.take().is_none() {
                        history.at = history.at.saturating_sub(1);
                    }
                }
                UndoDirection::Redo => history.at = (history.at + 1).min(history.entries.len() - 1),
            }
            let next = history.entries[history.at].clone();
            if history.last_observed.as_ref() == Some(&next) {
                None
            } else {
                history.last_observed = Some(next.clone());
                Some(next)
            }
        };
        let changed = next.is_some();
        if let Some(next) = next {
            struct Trigger<'a>(&'a Cell<bool>, bool);
            impl Drop for Trigger<'_> {
                fn drop(&mut self) {
                    self.0.set(self.1);
                }
            }
            let _trigger = Trigger(&self.triggering, self.triggering.replace(true));
            (config.on_triggered)(next.clone());
            debug_assert!(
                config.value.value_untracked() == next,
                "write the restored value to its notifier"
            );
        }
        self.publish(&config);
        changed
    }
}

pub(crate) trait ValueUndoClient {
    fn has_focus(&self) -> bool;
    fn publication(&self) -> (UndoHistoryValue, u64);
    fn handle(&self, direction: UndoDirection) -> bool;
}

pub(crate) struct ValueUndoScope(pub(crate) Weak<dyn ValueUndoClient>);

impl<T: Clone + PartialEq + 'static> ValueUndoClient for MountedHistory<T> {
    fn has_focus(&self) -> bool {
        self.config
            .borrow()
            .as_ref()
            .is_some_and(|config| config.focus.has_focus())
    }

    fn publication(&self) -> (UndoHistoryValue, u64) {
        (
            self.history.borrow().availability(),
            self.publication_revision.get(),
        )
    }

    fn handle(&self, direction: UndoDirection) -> bool {
        self.apply(direction)
    }
}
