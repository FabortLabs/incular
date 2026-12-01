//! Object-backed global key identities, interned only while referenced.

use std::{
    any::{Any, TypeId, type_name},
    cell::RefCell,
    collections::HashMap,
    fmt,
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
};

use incular_core::ObjectKey;

use super::GlobalKey;

type RegistryKey = (usize, Option<TypeId>, Option<TypeId>);

thread_local! {
    static OBJECT_KEYS: RefCell<HashMap<RegistryKey, Weak<Registration>>> =
        RefCell::new(HashMap::new());
}

struct Registration {
    registry_key: RegistryKey,
    object: ObjectKey,
    global: GlobalKey,
    object_type: &'static str,
    class: Option<&'static str>,
    state: Option<&'static str>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = OBJECT_KEYS.try_with(|registry| {
            let mut registry = registry.borrow_mut();
            if registry
                .get(&self.registry_key)
                .is_some_and(|current| std::ptr::eq(current.as_ptr(), self))
            {
                registry.remove(&self.registry_key);
            }
        });
    }
}

/// A global widget key derived from the identity of a shared object.
///
/// Two keys using the same allocation and marker types share a retained
/// identity. The keys keep the object alive and do not compare its data.
#[derive(Clone)]
pub struct GlobalObjectKey(Rc<Registration>);

impl GlobalObjectKey {
    #[must_use]
    pub fn new(value: Rc<impl Any>) -> Self {
        Self::resolve(value, None, None)
    }

    /// Uses a state type as an additional equality namespace.
    #[must_use]
    pub fn for_state<S: 'static>(value: Rc<impl Any>) -> Self {
        Self::resolve(value, None, Some(marker::<S>()))
    }

    /// Uses a class marker as the equivalent of a distinct Dart subclass.
    #[must_use]
    pub fn for_class<C: 'static>(value: Rc<impl Any>) -> Self {
        Self::resolve(value, Some(marker::<C>()), None)
    }

    /// Distinguishes both the class marker and the state type.
    #[must_use]
    pub fn for_class_and_state<C: 'static, S: 'static>(value: Rc<impl Any>) -> Self {
        Self::resolve(value, Some(marker::<C>()), Some(marker::<S>()))
    }

    #[must_use]
    pub fn value(&self) -> &Rc<dyn Any> {
        self.0.object.value()
    }

    pub(super) fn identity(&self) -> GlobalKey {
        self.0.global
    }

    fn resolve<T: Any>(
        value: Rc<T>,
        class: Option<(TypeId, &'static str)>,
        state: Option<(TypeId, &'static str)>,
    ) -> Self {
        let address = Rc::as_ptr(&value) as usize;
        let registry_key = (address, class.map(|(id, _)| id), state.map(|(id, _)| id));
        OBJECT_KEYS.with(|keys| {
            let mut keys = keys.borrow_mut();
            if let Some(current) = keys.get(&registry_key).and_then(Weak::upgrade) {
                return Self(current);
            }
            let current = Rc::new(Registration {
                registry_key,
                object: ObjectKey::new(value),
                global: GlobalKey::new(),
                object_type: short_type_name::<T>(),
                class: class.map(|(_, name)| name),
                state: state.map(|(_, name)| name),
            });
            keys.insert(registry_key, Rc::downgrade(&current));
            Self(current)
        })
    }
}

fn marker<T: 'static>() -> (TypeId, &'static str) {
    (TypeId::of::<T>(), short_type_name::<T>())
}

fn short_type_name<T>() -> &'static str {
    let name = type_name::<T>();
    let base = name.split('<').next().unwrap_or(name);
    base.rsplit("::").next().unwrap_or(base)
}

impl PartialEq for GlobalObjectKey {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for GlobalObjectKey {}

impl Hash for GlobalObjectKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

impl fmt::Debug for GlobalObjectKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.0.object.hash(&mut hash);
        write!(out, "[{}", self.0.class.unwrap_or("GlobalObjectKey"))?;
        if let Some(state) = self.0.state {
            write!(out, "<{state}>")?;
        }
        write!(
            out,
            " {}#{:05x}]",
            self.0.object_type,
            hash.finish() & 0xfffff
        )
    }
}

impl fmt::Display for GlobalObjectKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, out)
    }
}
