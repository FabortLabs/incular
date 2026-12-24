//! Observer subscriptions to retained scene publication.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use crate::LayerId;
use incular_core::fast_hash::{FastHashMap, remove_rare};

struct Callback {
    active: Cell<bool>,
    notify: Box<dyn Fn(LayerId)>,
}

/// Keeps a retained layer's composition observer active.
///
/// Cancel explicitly or drop this subscription to unregister the observer.
/// Destroying the layer also cancels its subscriptions.
pub struct CompositionCallbackSubscription(Rc<Callback>);

impl CompositionCallbackSubscription {
    /// Cancels the observer. Repeated cancellation has no effect.
    pub fn cancel(&self) {
        self.0.active.set(false);
    }

    /// Whether the observer is still registered.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.0.active.get()
    }
}

impl Drop for CompositionCallbackSubscription {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// A Flutter-style explicit remover. Dropping the remover does not
/// unregister the observer. Removing it twice while the layer is live
/// returns an error; removing it after the layer is disposed succeeds.
pub struct FlutterCompositionCallbackRemover {
    owner: Weak<FlutterCallbacks>,
    id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompositionCallbackAlreadyRemoved;

impl std::fmt::Display for CompositionCallbackAlreadyRemoved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("composition callback was already removed")
    }
}

impl std::error::Error for CompositionCallbackAlreadyRemoved {}

impl FlutterCompositionCallbackRemover {
    pub fn remove(&self) -> Result<(), CompositionCallbackAlreadyRemoved> {
        let Some(owner) = self.owner.upgrade() else {
            return Ok(());
        };
        let callback = owner.entries.borrow_mut().remove(&self.id);
        let callback = callback.ok_or(CompositionCallbackAlreadyRemoved)?;
        callback.active.set(false);
        Ok(())
    }
}

#[derive(Default)]
struct FlutterCallbacks {
    next_id: Cell<u64>,
    entries: RefCell<FastHashMap<u64, Rc<Callback>>>,
}

#[derive(Default)]
pub(crate) struct CompositionObservers {
    entries: FastHashMap<LayerId, Vec<Weak<Callback>>>,
    // Allocate the extra ownership table only for the explicit API.
    flutter: FastHashMap<LayerId, Rc<FlutterCallbacks>>,
}

impl CompositionObservers {
    pub(crate) fn add(
        &mut self,
        layer: LayerId,
        callback: impl Fn(LayerId) + 'static,
    ) -> CompositionCallbackSubscription {
        CompositionCallbackSubscription(self.insert(layer, callback))
    }

    pub(crate) fn add_flutter(
        &mut self,
        layer: LayerId,
        callback: impl Fn(LayerId) + 'static,
    ) -> FlutterCompositionCallbackRemover {
        let entry = self.insert(layer, callback);
        let owner = self.flutter.entry(layer).or_default();
        let id = owner.next_id.get();
        owner
            .next_id
            .set(id.checked_add(1).expect("composition observer id overflow"));
        owner.entries.borrow_mut().insert(id, entry);
        FlutterCompositionCallbackRemover {
            owner: Rc::downgrade(owner),
            id,
        }
    }

    fn insert(&mut self, layer: LayerId, callback: impl Fn(LayerId) + 'static) -> Rc<Callback> {
        let entry = Rc::new(Callback {
            active: Cell::new(true),
            notify: Box::new(callback),
        });
        self.entries
            .entry(layer)
            .or_default()
            .push(Rc::downgrade(&entry));
        entry
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn has_on(&self, layer: LayerId) -> bool {
        self.entries.get(&layer).is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.upgrade().is_some_and(|entry| entry.active.get()))
        })
    }

    pub(crate) fn observed_layers(&self) -> impl Iterator<Item = LayerId> + '_ {
        self.entries
            .keys()
            .copied()
            .filter(|layer| self.has_on(*layer))
    }

    pub(crate) fn prune(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.entries.retain(|_, entries| {
            entries.retain(|entry| entry.upgrade().is_some_and(|entry| entry.active.get()));
            !entries.is_empty()
        });
        !self.entries.is_empty()
    }

    pub(crate) fn clear_layer(&mut self, layer: LayerId) {
        if let Some(entries) = remove_rare(&mut self.entries, &layer) {
            for entry in entries.iter().filter_map(Weak::upgrade) {
                entry.active.set(false);
            }
        }
        remove_rare(&mut self.flutter, &layer);
    }

    pub(crate) fn notify(&self, layer: LayerId) {
        let Some(entries) = self.entries.get(&layer) else {
            return;
        };
        let snapshot: Vec<_> = entries
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|entry| entry.active.get())
            .collect();
        for entry in snapshot {
            (entry.notify)(layer);
        }
    }
}

impl Drop for CompositionObservers {
    fn drop(&mut self) {
        for callback in self.entries.values().flatten().filter_map(Weak::upgrade) {
            callback.active.set(false);
        }
    }
}
