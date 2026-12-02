//! Named restoration choices with an explicit allowed set.

use std::rc::Rc;

use incular_core::{RestorationKey, RestorationScope};
use serde_json::Value;

use super::{Restorable, RestorablePropertyDisposed, RestorableValueAccessError};

/// Why an enum restoration property could not initialize or change.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum RestorableEnumError {
    /// Each entry must have a unique value and a unique nonempty name.
    #[error("restoration enum values and nonempty names must be unique")]
    AmbiguousChoices,
    /// The default is not part of the supplied set.
    #[error("the default enum value is not allowed")]
    DefaultNotAllowed,
    /// The assigned value is not part of the supplied set.
    #[error("the assigned enum value is not allowed")]
    ValueNotAllowed,
    /// The checkpoint contains a name outside the set or an invalid value.
    #[error("the saved enum value is not allowed")]
    SavedValueNotAllowed,
}

type EnumWire = Option<String>;

#[derive(Clone)]
struct EnumProperty<T> {
    choices: Rc<[(T, &'static str)]>,
    wire: Restorable<EnumWire>,
}

impl<T: Clone + PartialEq + 'static> EnumProperty<T> {
    fn create(
        scope: Option<RestorationScope>,
        key: RestorationKey,
        default: Option<T>,
        choices: impl IntoIterator<Item = (T, &'static str)>,
        nullable: bool,
    ) -> Result<Self, RestorableEnumError> {
        use RestorableEnumError as Error;

        let choices: Rc<[_]> = choices.into_iter().collect::<Vec<_>>().into();
        for (index, (value, name)) in choices.iter().enumerate() {
            if name.is_empty()
                || choices[..index]
                    .iter()
                    .any(|(other, label)| other == value || label == name)
            {
                return Err(Error::AmbiguousChoices);
            }
        }
        let default = Self::name_for(&choices, default.as_ref(), nullable)
            .map_err(|_| Error::DefaultNotAllowed)?
            .map(str::to_owned);
        let wire = match scope {
            Some(scope) => {
                let value = match scope.get_json(&key) {
                    Some(Value::String(name))
                        if choices.iter().any(|(_, label)| *label == name) =>
                    {
                        Some(name)
                    }
                    Some(Value::Null) if nullable => None,
                    Some(_) => return Err(Error::SavedValueNotAllowed),
                    None => {
                        let raw = default.clone().map_or(Value::Null, Value::String);
                        scope.set_json(&key, raw);
                        default
                    }
                };
                Restorable::from_scoped_value(scope, key, value)
            }
            None => Restorable::detached(key, default),
        };
        Ok(Self { choices, wire })
    }

    fn name_for(
        choices: &[(T, &'static str)],
        value: Option<&T>,
        nullable: bool,
    ) -> Result<Option<&'static str>, RestorableEnumError> {
        match value {
            Some(candidate) => choices
                .iter()
                .find_map(|(choice, name)| (choice == candidate).then_some(Some(*name)))
                .ok_or(RestorableEnumError::ValueNotAllowed),
            None if nullable => Ok(None),
            None => Err(RestorableEnumError::ValueNotAllowed),
        }
    }

    fn get(&self) -> Option<T> {
        let name = self.wire.get()?;
        self.choices
            .iter()
            .find_map(|(value, label)| (*label == name).then(|| value.clone()))
    }

    fn set(&self, value: Option<&T>, nullable: bool) -> Result<bool, RestorableEnumError> {
        let name = Self::name_for(&self.choices, value, nullable)?;
        if self
            .wire
            .signal
            .with_untracked(|current| current.as_deref() == name)
        {
            return Ok(false);
        }
        Ok(self.wire.set(name.map(str::to_owned)))
    }

    fn restore_checkpoint(
        &self,
        scope: RestorationScope,
        default: Option<&T>,
        nullable: bool,
    ) -> Result<bool, RestorableEnumError> {
        use RestorableEnumError as Error;
        self.wire.restore_checkpoint_with(scope, |key, scope| {
            let default = Self::name_for(&self.choices, default, nullable)
                .map_err(|_| Error::DefaultNotAllowed)?;
            match scope.get_json(key) {
                None => Ok((default.map(str::to_owned), true)),
                Some(Value::String(name))
                    if self.choices.iter().any(|(_, label)| *label == name) =>
                {
                    Ok((Some(name), false))
                }
                Some(Value::Null) if nullable => Ok((None, false)),
                Some(_) => Err(Error::SavedValueNotAllowed),
            }
        })
    }
}

/// A non-nullable enum property with an explicit set of allowed variants
/// and stable names. Names alone are stored in the restoration snapshot.
#[derive(Clone)]
pub struct RestorableEnum<T>(EnumProperty<T>);

impl<T: Clone + PartialEq + 'static> RestorableEnum<T> {
    /// The allowed variants, in the caller's declaration order.
    pub fn values(&self) -> impl ExactSizeIterator<Item = &T> {
        self.0.choices.iter().map(|(value, _)| value)
    }

    /// Releases persistence shared by all clones without deleting saved data.
    pub fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
        self.0.wire.dispose()
    }

    /// Creates a local property without a persistence scope.
    pub fn detached(
        key: RestorationKey,
        default: T,
        choices: impl IntoIterator<Item = (T, &'static str)>,
    ) -> Result<Self, RestorableEnumError> {
        EnumProperty::create(None, key, Some(default), choices, false).map(Self)
    }

    /// Restores a known name, or writes the default when the entry is
    /// absent. A malformed or unknown entry is rejected without writing.
    /// Create this outside pure builds because it may write the default.
    pub fn from_scope(
        scope: RestorationScope,
        key: RestorationKey,
        default: T,
        choices: impl IntoIterator<Item = (T, &'static str)>,
    ) -> Result<Self, RestorableEnumError> {
        EnumProperty::create(Some(scope), key, Some(default), choices, false).map(Self)
    }

    /// Reads the active typed value and records a reactive dependency.
    #[must_use]
    pub fn get(&self) -> T {
        self.0
            .get()
            .expect("a validated non-nullable enum has an active name")
    }

    /// Reads the validated choice only while registered.
    pub fn get_registered(&self) -> Result<T, RestorableValueAccessError> {
        self.0.wire.require_registered_value()?;
        Ok(self.get())
    }

    /// Changes to an allowed variant; an equal value does not write again.
    pub fn set(&self, value: T) -> Result<bool, RestorableEnumError> {
        self.0.set(Some(&value), false)
    }

    /// Observes changed assignments, not failed, equal or restored values.
    pub fn observe(&self, listener: impl Fn() + 'static) -> incular_core::reactivity::Subscription {
        self.0.wire.observe(listener)
    }

    /// Loads the saved name into the mounted property. Missing data uses
    /// the default; an unknown name keeps both the live value and binding.
    pub fn restore_checkpoint(
        &self,
        scope: RestorationScope,
        default: T,
    ) -> Result<bool, RestorableEnumError> {
        self.0.restore_checkpoint(scope, Some(&default), false)
    }
}

/// An enum restoration property which also permits an explicit null.
#[derive(Clone)]
pub struct RestorableEnumN<T>(EnumProperty<T>);

impl<T: Clone + PartialEq + 'static> RestorableEnumN<T> {
    /// The allowed non-null variants. Null is allowed separately.
    pub fn values(&self) -> impl ExactSizeIterator<Item = &T> {
        self.0.choices.iter().map(|(value, _)| value)
    }

    /// Releases persistence shared by all clones without deleting saved data.
    pub fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
        self.0.wire.dispose()
    }

    /// Creates a local property without a persistence scope.
    pub fn detached(
        key: RestorationKey,
        default: Option<T>,
        choices: impl IntoIterator<Item = (T, &'static str)>,
    ) -> Result<Self, RestorableEnumError> {
        EnumProperty::create(None, key, default, choices, true).map(Self)
    }

    /// Restores a known name or explicit null. A missing entry writes the
    /// default; a malformed or unknown entry is rejected without writing.
    /// Create this outside pure builds because it may write the default.
    pub fn from_scope(
        scope: RestorationScope,
        key: RestorationKey,
        default: Option<T>,
        choices: impl IntoIterator<Item = (T, &'static str)>,
    ) -> Result<Self, RestorableEnumError> {
        EnumProperty::create(Some(scope), key, default, choices, true).map(Self)
    }

    /// Reads the active typed value and records a reactive dependency.
    #[must_use]
    pub fn get(&self) -> Option<T> {
        self.0.get()
    }

    /// Reads the validated choice only while registered.
    pub fn get_registered(&self) -> Result<Option<T>, RestorableValueAccessError> {
        self.0.wire.require_registered_value()?;
        Ok(self.get())
    }

    /// Changes to an allowed variant or null and suppresses equal writes.
    pub fn set(&self, value: Option<T>) -> Result<bool, RestorableEnumError> {
        self.0.set(value.as_ref(), true)
    }

    /// Observes changed assignments, not failed, equal or restored values.
    pub fn observe(&self, listener: impl Fn() + 'static) -> incular_core::reactivity::Subscription {
        self.0.wire.observe(listener)
    }

    /// Loads a saved name or explicit null. Missing data uses the default;
    /// invalid data leaves the live value and binding unchanged.
    pub fn restore_checkpoint(
        &self,
        scope: RestorationScope,
        default: Option<T>,
    ) -> Result<bool, RestorableEnumError> {
        self.0.restore_checkpoint(scope, default.as_ref(), true)
    }
}
