//! Flutter's `CharacterActivator`, `ShortcutRegistry` and
//! `ShortcutRegistrar`: application-wide shortcuts that widgets anywhere in
//! the tree add and remove while they are mounted, such as menu accelerators.

use crate::{BuildContext, Widget, focus_keyboard::passive_shortcut_boundary};
use incular_core::{
    HardwareKeyboardState, KeyboardEvent, KeyboardKey, Modifiers, reactivity::DependencySource,
};
pub use incular_gestures::CharacterActivator;
use incular_gestures::{LogicalKeySet, SingleActivator};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fmt,
    rc::{Rc, Weak},
};

/// An activator a [`ShortcutRegistry`] entry responds to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RegistryActivator {
    Single(SingleActivator),
    Character(CharacterActivator),
    LogicalSet(LogicalKeySet),
}

impl RegistryActivator {
    #[must_use]
    pub fn accepts(&self, event: &KeyboardEvent) -> bool {
        self.accepts_with_keyboard_state(event, event.modifiers, None)
    }

    fn accepts_with_keyboard_state(
        &self,
        event: &KeyboardEvent,
        lock_modes: Modifiers,
        keyboard: Option<&HardwareKeyboardState>,
    ) -> bool {
        match self {
            Self::Single(activator) => activator.accepts_with_lock_modes(event, lock_modes),
            Self::Character(activator) => activator.accepts(event),
            Self::LogicalSet(activator) => keyboard.map_or_else(
                || activator.accepts(event),
                |keyboard| activator.accepts_with_keyboard_state(event, keyboard),
            ),
        }
    }
}

impl From<SingleActivator> for RegistryActivator {
    fn from(value: SingleActivator) -> Self {
        Self::Single(value)
    }
}

impl From<CharacterActivator> for RegistryActivator {
    fn from(value: CharacterActivator) -> Self {
        Self::Character(value)
    }
}

impl From<LogicalKeySet> for RegistryActivator {
    fn from(value: LogicalKeySet) -> Self {
        Self::LogicalSet(value)
    }
}

/// An activator paired with a callback a registry dispatches on key down.
#[derive(Clone)]
pub struct ShortcutBinding {
    activator: RegistryActivator,
    callback: Rc<dyn Fn()>,
}

impl ShortcutBinding {
    /// Prepares one binding for a registration group.
    pub fn new(activator: impl Into<RegistryActivator>, callback: impl Fn() + 'static) -> Self {
        Self {
            activator: activator.into(),
            callback: Rc::new(callback),
        }
    }
}

/// Why a strict shortcut registration or replacement was rejected.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShortcutRegistryError {
    #[error("Cannot register an empty collection of shortcuts.")]
    EmptyBindings,
    #[error("The shortcut is already registered: {0:?}.")]
    DuplicateBinding(RegistryActivator),
    #[error("Cannot use a disposed ShortcutRegistryEntry.")]
    DisposedEntry,
    #[error("Cannot register shortcuts on a disposed ShortcutRegistry.")]
    DisposedRegistry,
    #[error("A modifier listener token does not own shortcut bindings.")]
    NotBindingEntry,
}

type Listener = Rc<dyn Fn(Modifiers)>;
type RegistryEntry = (u64, RegistryActivator, Rc<dyn Fn()>);

#[derive(Default)]
struct RegistryInner {
    entries: RefCell<Vec<RegistryEntry>>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next_id: Cell<u64>,
    modifiers: Cell<Modifiers>,
    changes: DependencySource,
    notification_scheduled: Cell<bool>,
    disposed: Cell<bool>,
    #[cfg(debug_assertions)]
    allocation: RefCell<Option<incular_core::memory::allocations::ObjectLifetime>>,
}

impl RegistryInner {
    fn next(&self) -> u64 {
        let id = self
            .next_id
            .get()
            .checked_add(1)
            .expect("shortcut registration IDs exhausted");
        self.next_id.set(id);
        id
    }

    fn schedule_change(self: &Rc<Self>) {
        if self.changes.subscriber_count() == 0 || self.notification_scheduled.replace(true) {
            return;
        }
        let registry = Rc::downgrade(self);
        incular_animation::scheduler::add_post_frame_callback(move |_| {
            if let Some(registry) = registry.upgrade() {
                registry.notification_scheduled.set(false);
                if !registry.disposed.get() {
                    registry.changes.notify();
                }
            }
        });
        incular_animation::scheduler::schedule_frame();
    }

    fn validate(
        entries: &[RegistryEntry],
        exclude: Option<u64>,
        proposed: &[ShortcutBinding],
    ) -> Result<(), ShortcutRegistryError> {
        let mut seen = HashSet::with_capacity(proposed.len());
        for binding in proposed {
            if !seen.insert(&binding.activator)
                || entries.iter().any(|(id, activator, _)| {
                    Some(*id) != exclude && *activator == binding.activator
                })
            {
                return Err(ShortcutRegistryError::DuplicateBinding(
                    binding.activator.clone(),
                ));
            }
        }
        Ok(())
    }
}

/// Flutter's `ShortcutRegistry`: shortcuts added from anywhere below a
/// [`ShortcutRegistrar`], active while their [`ShortcutRegistryEntry`] lives.
///
/// The registry also tracks the modifier keys the last key event reported,
/// Incular's counterpart of reading `HardwareKeyboard.logicalKeysPressed`
/// for menu accelerators.
#[derive(Clone)]
pub struct ShortcutRegistry {
    inner: Rc<RegistryInner>,
}

impl Default for ShortcutRegistry {
    fn default() -> Self {
        let inner = Rc::new(RegistryInner::default());
        #[cfg(debug_assertions)]
        {
            *inner.allocation.borrow_mut() =
                Some(incular_core::memory::allocations::ObjectLifetime::new(
                    "widgets",
                    "ShortcutRegistry",
                ));
        }
        Self { inner }
    }
}

impl fmt::Debug for ShortcutRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShortcutRegistry")
            .field("entries", &self.inner.entries.borrow().len())
            .finish()
    }
}

impl PartialEq for ShortcutRegistry {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl ShortcutRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Disables all registered callbacks and ends this registry's lifetime.
    /// Clones and old tokens do not reactivate a disposed registry.
    pub fn dispose(&self) -> bool {
        if self.inner.disposed.replace(true) {
            return false;
        }
        let old_entries = self.inner.entries.take();
        let old_listeners = self.inner.listeners.take();
        drop(old_entries);
        drop(old_listeners);
        #[cfg(debug_assertions)]
        {
            let allocation = self.inner.allocation.borrow_mut().take();
            drop(allocation);
        }
        true
    }

    /// The registry of the nearest [`ShortcutRegistrar`].
    #[must_use]
    pub fn maybe_of(context: &BuildContext<'_>) -> Option<Self> {
        context.find::<Self>()
    }

    /// Adds a shortcut; it stays registered until the entry is dropped.
    pub fn add(
        &self,
        activator: impl Into<RegistryActivator>,
        callback: impl Fn() + 'static,
    ) -> ShortcutRegistryEntry {
        assert!(
            !self.inner.disposed.get(),
            "Cannot register shortcuts on a disposed ShortcutRegistry."
        );
        let id = self.inner.next();
        self.inner
            .entries
            .borrow_mut()
            .push((id, activator.into(), Rc::new(callback)));
        self.inner.schedule_change();
        ShortcutRegistryEntry::new(&self.inner, id, true)
    }

    /// Registers a batch atomically. A repeated activator, including one
    /// already owned by another token, leaves the registry untouched.
    pub fn try_add_all(
        &self,
        bindings: impl IntoIterator<Item = ShortcutBinding>,
    ) -> Result<ShortcutRegistryEntry, ShortcutRegistryError> {
        if self.inner.disposed.get() {
            return Err(ShortcutRegistryError::DisposedRegistry);
        }
        let bindings: Vec<_> = bindings.into_iter().collect();
        if self.inner.disposed.get() {
            return Err(ShortcutRegistryError::DisposedRegistry);
        }
        if bindings.is_empty() {
            return Err(ShortcutRegistryError::EmptyBindings);
        }
        let id = {
            let mut entries = self.inner.entries.borrow_mut();
            RegistryInner::validate(&entries, None, &bindings)?;
            let id = self.inner.next();
            entries.extend(
                bindings
                    .into_iter()
                    .map(|binding| (id, binding.activator, binding.callback)),
            );
            id
        };
        self.inner.schedule_change();
        Ok(ShortcutRegistryEntry::new(&self.inner, id, true))
    }

    /// Reads active activators in registration order. Mounted callers that
    /// read this list rebuild after a coalesced post-frame registry change.
    #[must_use]
    pub fn bindings(&self) -> Vec<RegistryActivator> {
        let _ = self.inner.changes.track();
        self.inner
            .entries
            .borrow()
            .iter()
            .map(|(_, activator, _)| activator.clone())
            .collect()
    }

    /// The number of registered shortcuts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.entries.borrow().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The modifier keys held as of the latest key event.
    #[must_use]
    pub fn modifiers(&self) -> Modifiers {
        self.inner.modifiers.get()
    }

    /// Calls `listener` whenever the held modifiers change, until the
    /// returned handle is dropped.
    pub fn add_modifier_listener(
        &self,
        listener: impl Fn(Modifiers) + 'static,
    ) -> ShortcutRegistryEntry {
        assert!(
            !self.inner.disposed.get(),
            "Cannot add a modifier listener to a disposed ShortcutRegistry."
        );
        let id = self.inner.next();
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener)));
        ShortcutRegistryEntry::new(&self.inner, id, false)
    }

    /// Records modifiers and runs the best matching shortcut.
    /// Keyed triggers precede character fallbacks; the newest matching
    /// registration within the same tier wins.
    pub fn handle_key(&self, event: &KeyboardEvent) -> bool {
        self.handle_key_with_keyboard_state(event, event.modifiers, None)
    }

    /// Routes an event after the host has updated its hardware snapshot.
    pub fn handle_key_with_keyboard_state(
        &self,
        event: &KeyboardEvent,
        lock_modes: Modifiers,
        keyboard: Option<&HardwareKeyboardState>,
    ) -> bool {
        if self.inner.disposed.get() {
            return false;
        }
        let mut modifiers = event.modifiers;
        let alt_key = matches!(event.key, KeyboardKey::Named(incular_core::NamedKey::Alt));
        if alt_key {
            modifiers.set(Modifiers::ALT, event.state.is_down());
        }
        if modifiers != self.inner.modifiers.get() {
            self.inner.modifiers.set(modifiers);
            let listeners = self
                .inner
                .listeners
                .borrow()
                .iter()
                .map(|(_, listener)| listener.clone())
                .collect::<Vec<_>>();
            for listener in listeners {
                listener(modifiers);
            }
        }
        let callback = {
            let entries = self.inner.entries.borrow();
            let mut character_fallback = None;
            let keyed = entries
                .iter()
                .rev()
                .find_map(|(_, activator, callback)| match activator {
                    RegistryActivator::Single(_) | RegistryActivator::LogicalSet(_) => activator
                        .accepts_with_keyboard_state(event, lock_modes, keyboard)
                        .then(|| callback.clone()),
                    RegistryActivator::Character(_) => {
                        if character_fallback.is_none()
                            && activator.accepts_with_keyboard_state(event, lock_modes, keyboard)
                        {
                            character_fallback = Some(callback.clone());
                        }
                        None
                    }
                });
            keyed.or(character_fallback)
        };
        callback.is_some_and(|callback| {
            callback();
            true
        })
    }
}

/// Keeps a [`ShortcutRegistry`] shortcut or listener registered; dropping it
/// removes the registration (Flutter's `ShortcutRegistryEntry.dispose`).
pub struct ShortcutRegistryEntry {
    registry: Weak<RegistryInner>,
    id: u64,
    binding: bool,
    disposed: Cell<bool>,
}

impl fmt::Debug for ShortcutRegistryEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ShortcutRegistryEntry")
            .field(&self.id)
            .finish()
    }
}

impl ShortcutRegistryEntry {
    fn new(registry: &Rc<RegistryInner>, id: u64, binding: bool) -> Self {
        Self {
            registry: Rc::downgrade(registry),
            id,
            binding,
            disposed: Cell::new(false),
        }
    }

    /// Replaces this token's group in place without creating a new token.
    /// An empty replacement temporarily reserves no activators; a disposed
    /// token is distinct and can never be reused.
    pub fn try_replace_all(
        &self,
        bindings: impl IntoIterator<Item = ShortcutBinding>,
    ) -> Result<(), ShortcutRegistryError> {
        let registry = self
            .registry
            .upgrade()
            .filter(|_| !self.disposed.get())
            .ok_or(ShortcutRegistryError::DisposedEntry)?;
        if registry.disposed.get() {
            return Err(ShortcutRegistryError::DisposedRegistry);
        }
        if !self.binding {
            return Err(ShortcutRegistryError::NotBindingEntry);
        }
        let bindings: Vec<_> = bindings.into_iter().collect();
        if self.disposed.get() {
            return Err(ShortcutRegistryError::DisposedEntry);
        }
        if registry.disposed.get() {
            return Err(ShortcutRegistryError::DisposedRegistry);
        }
        let retired = {
            let mut entries = registry.entries.borrow_mut();
            RegistryInner::validate(&entries, Some(self.id), &bindings)?;
            let mut current = entries.iter().filter(|(id, _, _)| *id == self.id);
            let proposed_matches = bindings.iter().all(|binding| {
                current.next().is_some_and(|(_, activator, callback)| {
                    *activator == binding.activator && Rc::ptr_eq(callback, &binding.callback)
                })
            }) && current.next().is_none();
            // Same callback identity and activator set leaves the host quiet.
            if proposed_matches {
                return Ok(());
            }
            let index = entries
                .iter()
                .position(|(id, _, _)| *id >= self.id)
                .unwrap_or(entries.len());
            let retired: Vec<_> = entries
                .extract_if(.., |(id, _, _)| *id == self.id)
                .collect();
            entries.splice(
                index..index,
                bindings
                    .into_iter()
                    .map(|binding| (self.id, binding.activator, binding.callback)),
            );
            retired
        };
        drop(retired);
        registry.schedule_change();
        Ok(())
    }

    /// Unregisters this handle now. Returns false on subsequent calls.
    pub fn dispose(&self) -> bool {
        if self.disposed.replace(true) {
            return false;
        }
        let Some(inner) = self.registry.upgrade() else {
            return true;
        };
        if self.binding {
            let retired: Vec<_> = inner
                .entries
                .borrow_mut()
                .extract_if(.., |(id, _, _)| *id == self.id)
                .collect();
            if !retired.is_empty() {
                inner.schedule_change();
            }
            drop(retired);
        } else {
            let retired: Vec<_> = inner
                .listeners
                .borrow_mut()
                .extract_if(.., |(id, _)| *id == self.id)
                .collect();
            drop(retired);
        }
        true
    }
}

impl Drop for ShortcutRegistryEntry {
    fn drop(&mut self) {
        let _ = self.dispose();
    }
}

/// Flutter's `ShortcutRegistrar`: owns a [`ShortcutRegistry`] for its
/// subtree and runs its shortcuts for key events that reach it.
#[derive(Clone)]
pub struct ShortcutRegistrar {
    registry: Option<ShortcutRegistry>,
    include_semantics: bool,
    child: Widget,
}

impl ShortcutRegistrar {
    /// A registrar whose registry lives as long as the registrar's element,
    /// across rebuilds.
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            registry: None,
            include_semantics: true,
            child: child.into(),
        }
    }

    /// A registrar over an application-owned registry.
    #[must_use]
    pub fn with_registry(registry: ShortcutRegistry, child: impl Into<Widget>) -> Self {
        Self {
            registry: Some(registry),
            include_semantics: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub(crate) fn include_semantics(mut self, include: bool) -> Self {
        self.include_semantics = include;
        self
    }
}

struct RegistrarState(ShortcutRegistry);

impl crate::tree::RetainedState for RegistrarState {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

fn registrar(registry: ShortcutRegistry, child: Widget, include_semantics: bool) -> Widget {
    let handler = registry.clone();
    let callbacks = incular_gestures::GestureCallbacks {
        application_shortcut_registrar: true,
        on_shortcut_with_keyboard_state: Some(Rc::new(move |event, lock_modes, keyboard| {
            handler.handle_key_with_keyboard_state(&event, lock_modes, keyboard)
        })),
        ..incular_gestures::GestureCallbacks::default()
    };
    Widget::environment_scope(
        registry,
        passive_shortcut_boundary(
            child,
            callbacks,
            Some(Rc::from("Shortcuts: <Shortcut Registrar>")),
            false,
            include_semantics,
        ),
    )
}

impl From<ShortcutRegistrar> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: ShortcutRegistrar) -> Self {
        match value.registry {
            Some(registry) => registrar(registry, value.child, value.include_semantics),
            None => {
                let child = value.child;
                let include_semantics = value.include_semantics;
                Widget::retained_builder(
                    |_| RegistrarState(ShortcutRegistry::new()),
                    move |state, _, _| registrar(state.0.clone(), child.clone(), include_semantics),
                    false,
                )
            }
        }
    }
}
