//! Debug-only build scopes for non-owning state setter handles.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use super::{ElementId, FastHashMap};
use crate::StateSetterError;

#[derive(Default)]
pub(crate) struct BuildInvalidation {
    // Mirrored only in debug builds, so an owned setter can check its
    // ancestry without borrowing a WidgetTree across user callbacks.
    parents: RefCell<FastHashMap<ElementId, ElementId>>,
    active: Cell<Option<ElementId>>,
    disposing: Cell<bool>,
}

impl BuildInvalidation {
    pub(super) fn set_parent(&self, element: ElementId, parent: Option<ElementId>) {
        if let Some(parent) = parent {
            self.parents.borrow_mut().insert(element, parent);
        } else {
            self.remove(element);
        }
    }

    pub(super) fn remove(&self, element: ElementId) {
        self.parents.borrow_mut().remove(&element);
    }

    pub(super) fn enter(&self, element: ElementId) -> ActiveBuild<'_> {
        ActiveBuild {
            active: &self.active,
            previous: self.active.replace(Some(element)),
        }
    }

    pub(super) fn enter_disposal(&self) -> ActiveDisposal<'_> {
        ActiveDisposal {
            disposing: &self.disposing,
            previous: self.disposing.replace(true),
        }
    }

    pub(super) fn setter(self: &Rc<Self>, owner: ElementId) -> SetterBuildLocation {
        SetterBuildLocation {
            tree: Rc::downgrade(self),
            owner,
        }
    }
}

pub(super) struct ActiveBuild<'a> {
    active: &'a Cell<Option<ElementId>>,
    previous: Option<ElementId>,
}

impl Drop for ActiveBuild<'_> {
    fn drop(&mut self) {
        self.active.set(self.previous);
    }
}

pub(super) struct ActiveDisposal<'a> {
    disposing: &'a Cell<bool>,
    previous: bool,
}

impl Drop for ActiveDisposal<'_> {
    fn drop(&mut self) {
        self.disposing.set(self.previous);
    }
}

pub(crate) struct SetterBuildLocation {
    tree: Weak<BuildInvalidation>,
    owner: ElementId,
}

impl SetterBuildLocation {
    pub(crate) fn rejection(&self) -> Option<StateSetterError> {
        let tree = self.tree.upgrade()?;
        if tree.disposing.get() {
            return Some(StateSetterError::DuringDisposal);
        }
        let active = tree.active.get()?;
        let parents = tree.parents.borrow();
        let mut current = Some(self.owner);
        while let Some(element) = current {
            if element == active {
                return None;
            }
            current = parents.get(&element).copied();
        }
        Some(StateSetterError::DuringBuild)
    }
}
