//! Snapshot configuration and invalidation shared by retained widgets.

use std::{cell::Cell, fmt, rc::Rc};

use incular_core::{ChangeNotifier, ChangeNotifierSubscription};

#[derive(Default)]
struct SnapshotControl {
    allow: Cell<bool>,
    revision: Cell<u64>,
    notifier: ChangeNotifier,
}

/// Controls whether a retained widget may present a snapshot instead of
/// painting live content. The default is disabled.
#[derive(Clone, Default)]
pub struct SnapshotController(Rc<SnapshotControl>);

impl SnapshotController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a controller with an explicit initial snapshot policy.
    #[must_use]
    pub fn with_allow_snapshotting(allow: bool) -> Self {
        Self(Rc::new(SnapshotControl {
            allow: Cell::new(allow),
            revision: Cell::new(0),
            notifier: ChangeNotifier::new(),
        }))
    }

    #[must_use]
    pub fn allow_snapshotting(&self) -> bool {
        self.0.allow.get()
    }

    /// Updates the policy and notifies only when the value changes.
    pub fn set_allow_snapshotting(&self, allow: bool) {
        if self.0.allow.replace(allow) != allow {
            self.changed();
        }
    }

    /// Requests a fresh snapshot on the next paint. Listeners are notified
    /// even while disabled; while disabled there is no raster to regenerate.
    pub fn clear(&self) {
        self.changed();
    }

    fn changed(&self) {
        let revision = &self.0.revision;
        revision.set(
            revision
                .get()
                .checked_add(1)
                .expect("snapshot revision exhausted"),
        );
        self.0.notifier.notify_listeners();
    }

    pub(crate) fn track_revision(&self) -> u64 {
        self.0.notifier.track();
        self.0.revision.get()
    }

    #[must_use]
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.0.notifier.add_listener(listener)
    }

    #[must_use]
    pub fn has_listeners(&self) -> bool {
        self.0.notifier.has_listeners()
    }

    /// Disposes the shared notifier and clears its registered listeners.
    pub fn dispose(&self) {
        self.0.notifier.dispose();
    }
}

impl PartialEq for SnapshotController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SnapshotController {}

impl fmt::Debug for SnapshotController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SnapshotController")
            .field("allow_snapshotting", &self.allow_snapshotting())
            .finish_non_exhaustive()
    }
}
