//! Date restoration keeps live microseconds but checkpoints whole milliseconds.

#[cfg(debug_assertions)]
use std::{cell::RefCell, rc::Rc};

#[cfg(debug_assertions)]
use incular_core::memory::allocations::ObjectLifetime;
use incular_core::{
    RestorationKey, RestorationScope,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Restorable, RestorablePropertyDisposed, RestorableValueAccessError};

/// An instant is outside the date domain representable by Flutter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("the date is outside 100 million days of the Unix epoch")]
pub struct RestorationDateOutOfRange;

/// A signed UTC instant. The live value retains microseconds, but the
/// persisted primitive is a signed whole millisecond count. As in Flutter,
/// negative fractional milliseconds round down.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct RestorationDateTime(i64);

impl RestorationDateTime {
    const LIMIT_MICROS: i64 = 8_640_000_000_000_000_000;

    pub const fn from_unix_micros(micros: i64) -> Result<Self, RestorationDateOutOfRange> {
        if micros < -Self::LIMIT_MICROS || micros > Self::LIMIT_MICROS {
            return Err(RestorationDateOutOfRange);
        }
        Ok(Self(micros))
    }

    pub const fn from_unix_millis(millis: i64) -> Result<Self, RestorationDateOutOfRange> {
        match millis.checked_mul(1000) {
            Some(micros) => Self::from_unix_micros(micros),
            None => Err(RestorationDateOutOfRange),
        }
    }

    #[must_use]
    pub const fn unix_micros(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn unix_millis(self) -> i64 {
        self.0.div_euclid(1000)
    }

    pub fn from_system_time(time: SystemTime) -> Result<Self, RestorationDateOutOfRange> {
        let nanos = match time.duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_nanos() as i128,
            Err(before) => -(before.duration().as_nanos() as i128),
        };
        i64::try_from(nanos.div_euclid(1000))
            .map_err(|_| RestorationDateOutOfRange)
            .and_then(Self::from_unix_micros)
    }

    #[must_use]
    pub fn to_system_time(self) -> Option<SystemTime> {
        let offset = Duration::from_micros(self.0.unsigned_abs());
        if self.0 < 0 {
            UNIX_EPOCH.checked_sub(offset)
        } else {
            UNIX_EPOCH.checked_add(offset)
        }
    }
}

impl TryFrom<i64> for RestorationDateTime {
    type Error = RestorationDateOutOfRange;

    fn try_from(millis: i64) -> Result<Self, Self::Error> {
        Self::from_unix_millis(millis)
    }
}

impl From<RestorationDateTime> for i64 {
    fn from(value: RestorationDateTime) -> Self {
        value.unix_millis()
    }
}

#[derive(Clone)]
struct DateProperty<T> {
    value: Restorable<T>,
    #[cfg(debug_assertions)]
    allocation: Option<Rc<RefCell<Option<ObjectLifetime>>>>,
}

impl<T: Clone + PartialEq + Serialize + DeserializeOwned + 'static> DateProperty<T> {
    fn new(value: Restorable<T>, _class_name: &'static str) -> Self {
        Self {
            value,
            #[cfg(debug_assertions)]
            allocation: ObjectLifetime::new_if_observed("widgets", _class_name)
                .map(|allocation| Rc::new(RefCell::new(Some(allocation)))),
        }
    }

    fn in_scope(
        scope: RestorationScope,
        key: RestorationKey,
        default: T,
        class_name: &'static str,
    ) -> Self {
        let initial = Restorable::<T>::read(&scope, &key).unwrap_or_else(|| {
            if let Ok(saved) = serde_json::to_value(&default) {
                scope.set_json(&key, saved);
            }
            default
        });
        Self::new(
            Restorable::from_scoped_value(scope, key, initial),
            class_name,
        )
    }

    fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
        self.value.dispose()?;
        #[cfg(debug_assertions)]
        if let Some(allocation) = &self.allocation {
            let released = allocation.borrow_mut().take();
            drop(released);
        }
        Ok(())
    }
}

macro_rules! date_property {
    ($(#[$doc:meta])* $name:ident, $value:ty) => {
        $(#[$doc])*
        #[derive(Clone)]
        pub struct $name(DateProperty<$value>);

        impl $name {
            /// Starts with a local date and no persistence.
            #[must_use]
            pub fn detached(key: RestorationKey, default: $value) -> Self {
                Self(DateProperty::new(Restorable::detached(key, default), stringify!($name)))
            }

            /// Restores a persisted date or seeds the supplied default.
            /// Use outside pure builds because it may write the default.
            #[must_use]
            pub fn from_scope(scope: RestorationScope, key: RestorationKey, default: $value) -> Self {
                Self(DateProperty::in_scope(scope, key, default, stringify!($name)))
            }

            /// Reads the live date and registers a reactive dependency.
            #[must_use]
            pub fn get(&self) -> $value {
                self.0.value.get()
            }

            /// Reads the date only while it has a live registration.
            pub fn get_registered(&self) -> Result<$value, RestorableValueAccessError> {
                self.0.value.get_registered()
            }

            /// Updates the live date, persisting whole milliseconds if enabled.
            pub fn set(&self, value: $value) -> bool {
                self.0.value.set(value)
            }

            /// Observes changes made by assignments, not checkpoint loads.
            pub fn observe(&self, listener: impl Fn() + 'static) -> incular_core::reactivity::Subscription {
                self.0.value.observe(listener)
            }

            /// Attaches to a new scope, loading a saved value if available.
            /// Passing None leaves the live date usable without persistence.
            pub fn rebind_scope(&self, next: Option<RestorationScope>) -> bool {
                self.0.value.rebind_scope(next)
            }

            /// Replaces the live date with the saved date or the supplied
            /// default. A nullable property's saved null is not missing.
            pub fn restore_checkpoint(&self, scope: RestorationScope, default: $value) -> bool {
                self.0.value.restore_checkpoint(scope, default)
            }

            /// Releases the shared property lifetime and keeps the checkpoint.
            pub fn dispose(&self) -> Result<(), RestorablePropertyDisposed> {
                self.0.dispose()
            }
        }
    };
}

date_property!(
    /// Flutter-style restorable date backed by signed Unix milliseconds.
    RestorableDateTime,
    RestorationDateTime
);

date_property!(
    /// Restorable date which also preserves explicit null.
    RestorableDateTimeN,
    Option<RestorationDateTime>
);
