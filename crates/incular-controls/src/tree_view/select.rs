//! What a click, a tap or a key does to the selection.

use std::hash::Hash;

use super::{TreeSelection, view::View};

/// How picking a row changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// Moves the keyboard there and leaves the selection alone.
    None,
    Only,
    Toggle,
    /// Everything from the row picked last without Shift up to this one.
    Range,
}

impl<K, T> View<K, T>
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    /// Makes a row the active one and changes the selection as the user
    /// asked for.
    pub fn pick(&self, id: u32, pick: Pick) {
        let inner = &self.tree.0;
        inner.set_active(Some(id));
        let pick = match (inner.mode.get(), pick) {
            (TreeSelection::None, _) | (_, Pick::None) => return,
            (TreeSelection::Single, Pick::Range) => Pick::Only,
            (_, pick) => pick,
        };
        let ids = {
            let mut model = inner.model.borrow_mut();
            let anchor = model.anchor.and_then(|anchor| model.row(anchor));
            match (pick, anchor, model.row(id)) {
                (Pick::Range, Some(from), Some(to)) => {
                    model.rows()[from.min(to)..=from.max(to)].to_vec()
                }
                (Pick::Toggle, ..) => {
                    model.anchor = Some(id);
                    let mut ids = if inner.mode.get() == TreeSelection::Multiple {
                        model.selected.clone()
                    } else {
                        model
                            .selected
                            .iter()
                            .copied()
                            .filter(|&old| old == id)
                            .collect()
                    };
                    if !ids.remove(&id) {
                        ids.insert(id);
                    }
                    ids.into_iter().collect()
                }
                _ => {
                    model.anchor = Some(id);
                    vec![id]
                }
            }
        };
        self.change_selection(ids);
    }

    pub fn select_all(&self) {
        let rows = self.tree.0.model.borrow().rows().to_vec();
        self.change_selection(rows);
    }

    /// Selects these rows for the user and tells the application if that is
    /// a change.
    pub fn change_selection(&self, ids: Vec<u32>) {
        let same = {
            let model = self.tree.0.model.borrow();
            ids.len() == model.selected.len() && ids.iter().all(|id| model.selected.contains(id))
        };
        if same {
            return;
        }
        self.tree.0.set_selection(ids);
        if let Some(callback) = &self.on_selection_changed {
            callback(&self.tree.selected());
        }
    }

    /// Opens or closes a branch, and hands any row to the application.
    pub fn activate(&self, id: u32) {
        let (key, branch) = {
            let model = self.tree.0.model.borrow();
            let slot = model.slot(id);
            (slot.key.clone(), slot.is_branch())
        };
        if branch {
            self.tree.toggle_id(id);
        }
        if let Some(callback) = &self.on_activate {
            callback(&key);
        }
    }
}
