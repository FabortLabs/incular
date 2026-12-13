//! Runtime registration of typed properties owned by one restoration state.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

use serde::{Serialize, de::DeserializeOwned};

use super::{
    Restorable, RestorableBinding, RestorableRegistration, RestorableSlot, RestorationKey,
    RestorationScope,
};

/// Why a property could not be registered in its widget's restoration scope.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestorationRegistrationError {
    #[error("restorable property is already registered")]
    PropertyAlreadyRegistered,
    #[error("restoration property id `{0}` is already registered")]
    IdAlreadyRegistered(RestorationKey),
    #[error("restorable property was already disposed")]
    Disposed,
}

/// Registers the restorable properties owned by one state in a restoration
/// scope. It rejects duplicate property objects and duplicate IDs without
/// changing the checkpoint. Dropping the registry releases registrations but
/// does not delete persisted data; that is the scope lease owner's decision.
#[derive(Clone)]
pub struct RestorationPropertyRegistry(Rc<RegistryInner>);

pub(super) struct RegistryInner {
    scope: Option<RestorationScope>,
    properties: RefCell<HashMap<RestorationKey, Weak<RestorableSlot>>>,
}

impl RegistryInner {
    pub(super) fn release(&self, key: &RestorationKey, property: &Rc<RestorableSlot>) {
        let mut properties = self.properties.borrow_mut();
        if properties
            .get(key)
            .is_some_and(|stored| std::ptr::eq(stored.as_ptr(), Rc::as_ptr(property)))
        {
            properties.remove(key);
        }
    }

    fn owns(&self, registration: &RestorableRegistration) -> bool {
        registration
            .registry
            .as_ref()
            .is_some_and(|owner| std::ptr::eq(owner.as_ptr(), self))
    }
}

impl Drop for RegistryInner {
    fn drop(&mut self) {
        for (id, entry) in std::mem::take(self.properties.get_mut()) {
            let Some(slot) = entry.upgrade() else {
                continue;
            };
            let released = {
                let mut binding = slot.binding.borrow_mut();
                if binding
                    .active()
                    .is_some_and(|registration| registration.key == id && self.owns(registration))
                {
                    binding.unregister()
                } else {
                    None
                }
            };
            drop(released);
        }
    }
}

impl RestorationPropertyRegistry {
    /// Creates the per-state registry at its already-owned scope.
    #[must_use]
    pub fn new(scope: RestorationScope) -> Self {
        Self::with_scope(Some(scope))
    }

    /// Registers local state for a mounted owner without a persistence
    /// bucket. The owner's lifetime still governs checked access.
    #[must_use]
    pub fn detached() -> Self {
        Self::with_scope(None)
    }

    fn with_scope(scope: Option<RestorationScope>) -> Self {
        Self(Rc::new(RegistryInner {
            scope,
            properties: RefCell::new(HashMap::new()),
        }))
    }

    /// Registers a detached property outside a pure widget build. A stored
    /// value wins over `default`; absent data is seeded only when enabled.
    /// An unregistered (but not disposed) property may be registered again.
    ///
    /// # Errors
    /// Rejects disposed properties, duplicate live properties or occupied IDs.
    pub fn register<T>(
        &self,
        property: &Restorable<T>,
        key: RestorationKey,
        default: T,
    ) -> Result<(), RestorationRegistrationError>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + 'static,
    {
        use RestorationRegistrationError as Error;

        let enabled = match &*property.registration.binding.borrow() {
            RestorableBinding::Disposed => return Err(Error::Disposed),
            RestorableBinding::Active(existing)
                if existing.scope.is_some() || existing.registry.is_some() =>
            {
                return Err(Error::PropertyAlreadyRegistered);
            }
            RestorableBinding::Active(existing) => existing.enabled,
            RestorableBinding::Unregistered => true,
        };
        {
            let mut entries = self.0.properties.borrow_mut();
            if entries
                .get(&key)
                .and_then(Weak::upgrade)
                .is_some_and(|slot| {
                    slot.binding.borrow().active().is_some_and(|registration| {
                        registration.key == key && self.0.owns(registration)
                    })
                })
            {
                return Err(Error::IdAlreadyRegistered(key));
            }
            *property.registration.binding.borrow_mut() =
                RestorableBinding::Active(RestorableRegistration {
                    key: key.clone(),
                    scope: self.0.scope.clone(),
                    enabled,
                    registry: Some(Rc::downgrade(&self.0)),
                });
            entries.insert(key.clone(), Rc::downgrade(&property.registration));
        }
        let existing = self
            .0
            .scope
            .as_ref()
            .and_then(|scope| Restorable::<T>::read(scope, &key));
        let needs_seed = existing.is_none();
        if Self::still_owns(&self.0, property, &key, false) {
            property.signal.set(existing.unwrap_or(default));
        }
        if needs_seed
            && let Some(scope) = &self.0.scope
            && Self::still_owns(&self.0, property, &key, true)
            && let Ok(value) = serde_json::to_value(property.get())
        {
            scope.set_json(&key, value);
        }
        Ok(())
    }

    fn still_owns<T>(
        owner: &RegistryInner,
        property: &Restorable<T>,
        key: &RestorationKey,
        must_be_enabled: bool,
    ) -> bool {
        property
            .registration
            .binding
            .borrow()
            .active()
            .is_some_and(|registration| {
                &registration.key == key
                    && owner.owns(registration)
                    && (!must_be_enabled || registration.enabled)
            })
    }
}
