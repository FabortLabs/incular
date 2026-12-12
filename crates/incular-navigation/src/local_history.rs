use std::{cell::RefCell, rc::Rc};

use crate::{Navigator, RouteId, navigator::WeakNavigator};

#[derive(Default)]
struct EntryState {
    owner: RefCell<Option<(WeakNavigator, RouteId)>>,
    on_remove: Option<Rc<dyn Fn()>>,
}

/// One piece of route-local back history, such as an open panel.
/// Removing it invokes its callback without removing the route.
#[derive(Clone, Default)]
pub struct LocalHistoryEntry {
    state: Rc<EntryState>,
}

impl LocalHistoryEntry {
    #[must_use]
    pub fn new(on_remove: impl Fn() + 'static) -> Self {
        Self {
            state: Rc::new(EntryState {
                owner: RefCell::new(None),
                on_remove: Some(Rc::new(on_remove)),
            }),
        }
    }

    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.state.owner.borrow().is_some()
    }

    /// Removes this entry from its route now. Returns false if it was
    /// already removed or its route was retired.
    pub fn remove(&self) -> bool {
        let owner = self.state.owner.borrow().clone();
        let Some((navigator, route)) = owner else {
            return false;
        };
        let Some(navigator) = navigator.upgrade() else {
            self.detach();
            return false;
        };
        navigator.remove_local_history_entry(route, self)
    }

    pub(super) fn attach(&self, navigator: &Navigator, route: RouteId) -> bool {
        let mut owner = self.state.owner.borrow_mut();
        if owner.is_some() {
            return false;
        }
        *owner = Some((navigator.downgrade(), route));
        true
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    pub(super) fn detach(&self) {
        self.state.owner.borrow_mut().take();
    }

    pub(super) fn notify_removed(&self) {
        self.detach();
        if let Some(callback) = &self.state.on_remove {
            callback();
        }
    }
}
