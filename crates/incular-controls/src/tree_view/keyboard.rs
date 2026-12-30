//! The keys of a tree, after the ARIA tree view pattern.

use std::{hash::Hash, time::Duration};

use incular_core::{KeyboardEvent, KeyboardKey, Modifiers, NamedKey, time::Instant};

use super::{TreeSelection, drag, model::Model, select::Pick, view::View};

/// How long a pause ends the word that type-ahead looks for.
const TYPING_PAUSE: Duration = Duration::from_secs(1);

/// What has been typed to find a row.
#[derive(Default)]
pub(crate) struct Typed {
    text: String,
    last: Option<Instant>,
}

impl Typed {
    fn is_open(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) < TYPING_PAUSE)
    }

    /// Adds typed text. Returns the prefix to look for and whether the row
    /// that matches now may stay.
    fn push(&mut self, text: &str, now: Instant) -> (String, bool) {
        if !self.is_open(now) {
            self.text.clear();
        }
        self.last = Some(now);
        self.text.push_str(&text.to_lowercase());
        // The same letter again steps through the rows that start with it.
        let mut letters = self.text.chars();
        let first = letters.next();
        if letters.clone().all(|letter| Some(letter) == first) {
            return (first.into_iter().collect(), false);
        }
        (self.text.clone(), true)
    }
}

/// Handles a key and returns whether the tree took it.
///
/// Any key it takes also makes the focus ring show.
pub(super) fn handle<K, T>(view: &View<K, T>, event: &KeyboardEvent, rtl: bool) -> bool
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let inner = &view.tree.0;
    let shown = inner.keyboard.replace(true);
    let taken = take(view, event, rtl);
    if !taken {
        inner.keyboard.set(shown);
    } else if !shown {
        inner.changed_marked_rows();
    }
    taken
}

fn take<K, T>(view: &View<K, T>, event: &KeyboardEvent, rtl: bool) -> bool
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    if !event.state.is_down() || event.is_composing {
        return false;
    }
    let tree = &view.tree;
    // Keys for a text field or a button in a row pass through here too.
    if !tree.0.focus.has_primary_focus() {
        return false;
    }
    let held = event.modifiers;
    let command = held.intersects(Modifiers::CONTROL | Modifiers::META);
    let shift = held.contains(Modifiers::SHIFT);
    if held.contains(Modifiers::ALT) {
        return !command && !shift && view.reorder && drag::move_by_key(view, &event.key, rtl);
    }
    let (row, count) = {
        let model = tree.0.model.borrow();
        let row = model.active.and_then(|id| model.row(id));
        (row, model.rows().len())
    };
    if count == 0 {
        return false;
    }
    let last = count - 1;
    let page = (tree.0.scroll.viewport_extent() / tree.0.row_height.get().max(1.)) as usize;
    let page = page.saturating_sub(1).max(1);
    let go = |row: usize| {
        let id = tree.0.model.borrow().rows()[row.min(last)];
        let pick = match tree.0.mode.get() {
            TreeSelection::Multiple if shift => Pick::Range,
            TreeSelection::Multiple if command => Pick::None,
            _ => Pick::Only,
        };
        tree.0.scroll_to(id, false);
        view.pick(id, pick);
        true
    };
    // The arrows point the other way where rows are indented from the right.
    let key = match &event.key {
        KeyboardKey::Named(NamedKey::ArrowLeft) if rtl => &KeyboardKey::Named(NamedKey::ArrowRight),
        KeyboardKey::Named(NamedKey::ArrowRight) if rtl => &KeyboardKey::Named(NamedKey::ArrowLeft),
        key => key,
    };
    match key {
        KeyboardKey::Named(NamedKey::ArrowDown) => go(row.map_or(0, |row| row + 1)),
        KeyboardKey::Named(NamedKey::ArrowUp) => go(row.map_or(last, |row| row.saturating_sub(1))),
        KeyboardKey::Named(NamedKey::Home) => go(0),
        KeyboardKey::Named(NamedKey::End) => go(last),
        KeyboardKey::Named(NamedKey::PageDown) => go(row.map_or(0, |row| row + page)),
        KeyboardKey::Named(NamedKey::PageUp) => go(row.map_or(0, |row| row.saturating_sub(page))),
        KeyboardKey::Named(NamedKey::ArrowRight) if !command => {
            let Some(row) = row else { return go(0) };
            let (id, branch, expanded, children) = {
                let model = tree.0.model.borrow();
                let id = model.rows()[row];
                let slot = model.slot(id);
                (id, slot.is_branch(), slot.expanded, slot.children.len())
            };
            if branch && !expanded {
                tree.set_expanded(id, true);
            } else if children > 0 {
                go(row + 1);
            }
            true
        }
        KeyboardKey::Named(NamedKey::ArrowLeft) if !command => {
            let Some(row) = row else { return go(0) };
            let (id, expanded, parent) = {
                let model = tree.0.model.borrow();
                let id = model.rows()[row];
                let parent = model.parent(id).and_then(|parent| model.row(parent));
                (id, model.slot(id).expanded, parent)
            };
            if expanded {
                tree.set_expanded(id, false);
            } else if let Some(parent) = parent {
                go(parent);
            }
            true
        }
        KeyboardKey::Named(NamedKey::Enter) if !command => {
            let id = tree.0.model.borrow().active;
            if let Some(id) = id {
                view.activate(id);
            }
            id.is_some()
        }
        KeyboardKey::Character(text) if command => {
            if !text.eq_ignore_ascii_case("a") || tree.0.mode.get() != TreeSelection::Multiple {
                return false;
            }
            view.select_all();
            true
        }
        KeyboardKey::Character(text) => {
            let now = Instant::now();
            let typing = tree.0.typed.borrow().is_open(now);
            if text == " " && !typing {
                let Some(row) = row else { return go(0) };
                let id = tree.0.model.borrow().rows()[row];
                match tree.0.mode.get() {
                    TreeSelection::None => view.activate(id),
                    TreeSelection::Single => view.pick(id, Pick::Only),
                    TreeSelection::Multiple if shift => view.pick(id, Pick::Range),
                    TreeSelection::Multiple => view.pick(id, Pick::Toggle),
                }
                return true;
            }
            if text == "*" {
                expand_siblings(view, row);
                return true;
            }
            let (prefix, stay) = tree.0.typed.borrow_mut().push(text, now);
            if let Some(found) = find(view, &prefix, row, stay) {
                go(found);
            }
            true
        }
        _ => false,
    }
}

/// Opens every branch beside the active row.
fn expand_siblings<K, T>(view: &View<K, T>, row: Option<usize>)
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let siblings = {
        let model = view.tree.0.model.borrow();
        let parent = row.and_then(|row| model.parent(model.rows()[row]));
        model.siblings(parent).to_vec()
    };
    for id in siblings {
        // Loading the children of one may change the others.
        if view.tree.0.model.borrow().get(id).is_some() {
            view.tree.set_expanded(id, true);
        }
    }
}

/// The next row whose label starts with `prefix`, going around the end.
fn find<K, T>(view: &View<K, T>, prefix: &str, row: Option<usize>, stay: bool) -> Option<usize>
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let count = view.tree.0.model.borrow().rows().len();
    let start = row.map_or(0, |row| if stay { row } else { row + 1 });
    let value_at = |model: &Model<K, T>, row: usize| model.slot(model.rows()[row]).value.clone();
    (0..count).map(|step| (start + step) % count).find(|&row| {
        let value = value_at(&view.tree.0.model.borrow(), row);
        (view.label)(&value).to_lowercase().starts_with(prefix)
    })
}
