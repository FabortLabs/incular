//! Grouped object references for Flutter-style inspection without retaining app state.

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    fmt,
    rc::{Rc, Weak},
    str::FromStr,
};

use incular_core::IdGenerator;

/// An opaque object-reference token in the Flutter inspector wire form.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FlutterInspectorObjectId(u64);

impl fmt::Display for FlutterInspectorObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "inspector-{}", self.0)
    }
}

impl FromStr for FlutterInspectorObjectId {
    type Err = FlutterInspectorObjectError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .strip_prefix("inspector-")
            .filter(|number| {
                !number.is_empty()
                    && (number.len() == 1 || !number.starts_with('0'))
                    && number.bytes().all(|byte| byte.is_ascii_digit())
            })
            .and_then(|number| number.parse().ok())
            .map(Self)
            .ok_or(FlutterInspectorObjectError::UnknownId)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum FlutterInspectorObjectError {
    #[error("Id does not exist.")]
    UnknownId,
    #[error("Id is not in group")]
    NotInGroup,
}

struct Reference<T: ?Sized> {
    object: Weak<T>,
    groups: usize,
}

/// Shared identities for inspector tools which request the same object in
/// multiple groups. Only caller-owned `Rc` values keep objects alive.
///
/// An ID addressed by a group is still known after the object has died;
/// only the last group removal makes the token invalid. The registry does
/// not manage widget mounting or take ownership of a runtime's tree.
pub struct FlutterInspectorObjects<T: ?Sized = dyn Any> {
    by_object: HashMap<*const (), FlutterInspectorObjectId>,
    references: HashMap<FlutterInspectorObjectId, Reference<T>>,
    groups: HashMap<String, HashSet<FlutterInspectorObjectId>>,
}

impl<T: ?Sized> Default for FlutterInspectorObjects<T> {
    fn default() -> Self {
        Self {
            by_object: HashMap::new(),
            references: HashMap::new(),
            groups: HashMap::new(),
        }
    }
}

impl<T: ?Sized> FlutterInspectorObjects<T> {
    /// Issues or reuses an object token in the selected group. Repeated
    /// references from the same group are idempotent.
    pub fn to_id(
        &mut self,
        object: Option<&Rc<T>>,
        group: &str,
    ) -> Option<FlutterInspectorObjectId> {
        static IDS: IdGenerator = IdGenerator::new();
        let object = object?;
        let address = Rc::as_ptr(object).cast::<()>();
        // The retained Weak control block keeps this allocation address
        // reserved even if the object itself is no longer alive.
        let id = *self.by_object.entry(address).or_insert_with(|| {
            let id = FlutterInspectorObjectId(IDS.next());
            self.references.insert(
                id,
                Reference {
                    object: Rc::downgrade(object),
                    groups: 0,
                },
            );
            id
        });
        if self.groups.entry(group.to_owned()).or_default().insert(id) {
            self.references
                .get_mut(&id)
                .expect("registered inspector reference")
                .groups += 1;
        }
        Some(id)
    }

    /// Returns an active object if it is still alive, or `None` if it
    /// has been dropped. A null ID is also `None`; an expired token is
    /// reported separately as an error.
    pub fn to_object(
        &self,
        id: Option<FlutterInspectorObjectId>,
    ) -> Result<Option<Rc<T>>, FlutterInspectorObjectError> {
        let Some(id) = id else {
            return Ok(None);
        };
        let reference = self
            .references
            .get(&id)
            .ok_or(FlutterInspectorObjectError::UnknownId)?;
        Ok(reference.object.upgrade())
    }

    /// Releases this group's ownership of a token, leaving other groups
    /// alone. A null ID is an idempotent no-op.
    pub fn dispose_id(
        &mut self,
        id: Option<FlutterInspectorObjectId>,
        group: &str,
    ) -> Result<(), FlutterInspectorObjectError> {
        let Some(id) = id else {
            return Ok(());
        };
        if !self.references.contains_key(&id) {
            return Err(FlutterInspectorObjectError::UnknownId);
        }
        let group_entries = self
            .groups
            .get_mut(group)
            .ok_or(FlutterInspectorObjectError::NotInGroup)?;
        if !group_entries.remove(&id) {
            return Err(FlutterInspectorObjectError::NotInGroup);
        }
        if group_entries.is_empty() {
            self.groups.remove(group);
        }
        self.release(id);
        Ok(())
    }

    /// Drops all references made by this group. Unknown groups are no-ops.
    pub fn dispose_group(&mut self, group: &str) {
        if let Some(removed) = self.groups.remove(group) {
            for id in removed {
                self.release(id);
            }
        }
    }

    /// Invalidates every outstanding token. A later registration always
    /// receives a new token, even when another registry owns the object.
    pub fn dispose_all_groups(&mut self) {
        self.groups.clear();
        self.by_object.clear();
        self.references.clear();
    }

    fn release(&mut self, id: FlutterInspectorObjectId) {
        let reference = self
            .references
            .get_mut(&id)
            .expect("group owns inspector reference");
        reference.groups -= 1;
        if reference.groups == 0 {
            let address = reference.object.as_ptr().cast::<()>();
            self.by_object.remove(&address);
            self.references.remove(&id);
        }
    }
}
