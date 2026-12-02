//! A replaceable shortcut map, shared by mounted shortcut scopes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_core::{KeyboardEvent, reactivity::DependencySource};

use super::{Command, CommandId, ErasedShortcutScope, Shortcuts};

type KeyObserver = dyn Fn(&KeyboardEvent);

struct Inner<C: CommandId> {
    shortcuts: RefCell<Rc<Shortcuts<C>>>,
    modal: Cell<bool>,
    observer: RefCell<Option<Rc<KeyObserver>>>,
    changes: DependencySource,
    disposed: Cell<bool>,
    #[cfg(debug_assertions)]
    allocation: RefCell<Option<incular_core::memory::allocations::ObjectLifetime>>,
}

/// Controls a mounted scope's bindings without replacing its focus node.
#[derive(Clone)]
pub struct ShortcutManager<C: CommandId = Command>(Rc<Inner<C>>);

impl ShortcutManager<Command> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl<C: CommandId> Default for ShortcutManager<C> {
    fn default() -> Self {
        Self::with_shortcuts(Shortcuts::<C>::typed())
    }
}

impl<C: CommandId> ShortcutManager<C> {
    #[must_use]
    pub fn with_shortcuts(shortcuts: impl Into<Rc<Shortcuts<C>>>) -> Self {
        Self(Rc::new(Inner {
            shortcuts: RefCell::new(shortcuts.into()),
            modal: Cell::new(false),
            observer: RefCell::new(None),
            changes: DependencySource::default(),
            disposed: Cell::new(false),
            #[cfg(debug_assertions)]
            allocation: RefCell::new(Some(
                incular_core::memory::allocations::ObjectLifetime::new(
                    "widgets",
                    "ShortcutManager",
                ),
            )),
        }))
    }

    /// Releases this manager's bindings and listener exactly once, even
    /// when an obsolete mounted scope still holds a clone.
    pub fn dispose(&self) -> bool {
        if self.0.disposed.replace(true) {
            return false;
        }
        let old_shortcuts = self.0.shortcuts.replace(Rc::new(Shortcuts::typed()));
        let old_observer = self.0.observer.take();
        self.0.modal.set(false);
        self.0.changes.notify();
        drop(old_shortcuts);
        drop(old_observer);
        #[cfg(debug_assertions)]
        {
            let allocation = self.0.allocation.borrow_mut().take();
            drop(allocation);
        }
        true
    }

    /// Inspector snapshot without adding a build dependency.
    #[doc(hidden)]
    #[must_use]
    pub fn describe_bindings(&self) -> (usize, Vec<super::ShortcutBindingDiagnostic>) {
        let bindings = self.0.shortcuts.borrow().clone();
        (
            Rc::as_ptr(&self.0) as usize,
            bindings.describe_activator_bindings(),
        )
    }

    #[must_use]
    pub fn shortcuts(&self) -> Rc<Shortcuts<C>> {
        self.0.changes.track();
        self.0.shortcuts.borrow().clone()
    }

    pub fn set_shortcuts(&self, shortcuts: impl Into<Rc<Shortcuts<C>>>) {
        let shortcuts = shortcuts.into();
        if self.0.disposed.get() || Rc::ptr_eq(&self.0.shortcuts.borrow(), &shortcuts) {
            return;
        }
        self.0.shortcuts.replace(shortcuts);
        self.0.changes.notify();
    }

    #[must_use]
    pub fn is_modal(&self) -> bool {
        self.0.changes.track();
        self.0.modal.get()
    }

    /// An ignored key stops at this scope but remains available to the host.
    pub fn set_modal(&self, modal: bool) {
        if !self.0.disposed.get() && self.0.modal.replace(modal) != modal {
            self.0.changes.notify();
        }
    }

    /// Observes the key that actually reached this mounted manager.
    pub fn set_key_observer(&self, observer: Option<Rc<dyn Fn(&KeyboardEvent)>>) {
        if !self.0.disposed.get() {
            self.0.observer.replace(observer);
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn erased_scope(&self) -> Rc<ErasedShortcutScope> {
        let manager = self.clone();
        let modal = self.clone();
        Rc::new(ErasedShortcutScope {
            finder: Rc::new(move |event, keyboard, raw| {
                if manager.0.disposed.get() {
                    return None;
                }
                let observer = manager.0.observer.borrow().clone();
                if let Some(observer) = observer {
                    observer(event);
                }
                let bindings = manager.0.shortcuts.borrow().clone();
                bindings.find_match(event, keyboard, raw)
            }),
            modal: Some(Rc::new(move || modal.0.modal.get())),
        })
    }
}
