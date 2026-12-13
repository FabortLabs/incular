//! Value and command notifications for Flutter's widget undo controller.

use std::{cell::Cell, fmt, rc::Rc};

use incular_core::{ChangeNotifier, ChangeNotifierSubscription};

/// The undo and redo actions currently available to the widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UndoHistoryValue {
    pub can_undo: bool,
    pub can_redo: bool,
}

impl UndoHistoryValue {
    pub const EMPTY: Self = Self {
        can_undo: false,
        can_redo: false,
    };
}

impl fmt::Display for UndoHistoryValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "UndoHistoryValue(canUndo: {}, canRedo: {})",
            self.can_undo, self.can_redo
        )
    }
}

struct Inner {
    value: Cell<UndoHistoryValue>,
    changed: ChangeNotifier,
    undo: ChangeNotifier,
    redo: ChangeNotifier,
}

/// Flutter's widget-level controller: reports availability and requests an
/// operation, but does not itself store values or move a history stack.
///
/// This differs from `incular_runtime::UndoHistoryController`, which owns
/// the actual retained text history for an editing controller.
#[derive(Clone)]
pub struct UndoHistoryController(Rc<Inner>);

impl PartialEq for UndoHistoryController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for UndoHistoryController {}

impl fmt::Debug for UndoHistoryController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UndoHistoryController")
            .field("value", &self.value())
            .finish()
    }
}

impl Default for UndoHistoryController {
    fn default() -> Self {
        Self::new(UndoHistoryValue::EMPTY)
    }
}

impl UndoHistoryController {
    #[must_use]
    pub fn new(value: UndoHistoryValue) -> Self {
        Self(Rc::new(Inner {
            value: Cell::new(value),
            changed: ChangeNotifier::new(),
            undo: ChangeNotifier::new(),
            redo: ChangeNotifier::new(),
        }))
    }

    #[must_use]
    pub fn value(&self) -> UndoHistoryValue {
        self.0.value.get()
    }

    pub fn set_value(&self, value: UndoHistoryValue) -> bool {
        if self.0.value.replace(value) == value {
            return false;
        }
        self.0.changed.notify_listeners();
        true
    }

    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.0.changed.add_listener(listener)
    }

    #[must_use]
    pub fn on_undo(&self) -> &ChangeNotifier {
        &self.0.undo
    }

    #[must_use]
    pub fn on_redo(&self) -> &ChangeNotifier {
        &self.0.redo
    }

    pub fn undo(&self) -> bool {
        if !self.value().can_undo {
            return false;
        }
        self.0.undo.notify_listeners();
        true
    }

    pub fn redo(&self) -> bool {
        if !self.value().can_redo {
            return false;
        }
        self.0.redo.notify_listeners();
        true
    }

    /// Clones share their subscriptions and disposal.
    pub fn dispose(&self) {
        self.0.undo.dispose();
        self.0.redo.dispose();
        self.0.changed.dispose();
    }
}
