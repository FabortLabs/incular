//! Moving nodes by dragging them, or with Alt and the arrow keys.

use std::{
    cell::{Cell, RefCell},
    fmt,
    hash::Hash,
    rc::{Rc, Weak},
    time::Duration,
};

use incular_core::{KeyboardKey, NamedKey, Offset, reactivity::DependencySource, time::Instant};
use incular_widgets::{DragDropContext, DragTargetMove, Ticker};

use super::{TreeController, TreeMove, TreePlace, controller::Inner, model::Model, view::View};

/// How long a drag rests on a closed branch before it opens.
const OPEN_AFTER: Duration = Duration::from_millis(600);
/// How close to the top or bottom a drag scrolls the tree.
const SCROLL_EDGE: f32 = 32.;
/// Logical pixels per second right at the edge.
const SCROLL_SPEED: f32 = 900.;

/// What the user drags out of a [`TreeView`](super::TreeView).
///
/// Give a [`TreeView::drag_group`](super::TreeView::drag_group) to your own
/// `DragTarget` to take nodes somewhere other than a tree.
pub struct TreeDrag<K, T> {
    /// The tree that the nodes come from.
    pub tree: TreeController<K, T>,
    pub(super) id: u32,
    pub(super) key: K,
}

impl<K: Clone, T> Clone for TreeDrag<K, T> {
    fn clone(&self) -> Self {
        Self {
            tree: self.tree.clone(),
            id: self.id,
            key: self.key.clone(),
        }
    }
}

impl<K, T> fmt::Debug for TreeDrag<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TreeDrag").finish_non_exhaustive()
    }
}

impl<K: Clone + Eq + Hash + 'static, T: 'static> TreeDrag<K, T> {
    /// The keys that move, from top to bottom: every selected node if the
    /// user took hold of one of them, else the one under the pointer. Nodes
    /// under another of these are left out, since they move along.
    #[must_use]
    pub fn keys(&self) -> Vec<K> {
        self.shared_keys().to_vec()
    }

    fn shared_keys(&self) -> Rc<[K]> {
        if self.tree.id(&self.key) != Some(self.id) {
            // The node went away during the drag.
            return Rc::from([]);
        }
        self.tree.grabbed_keys(self.id)
    }
}

/// The connection between trees that exchange nodes.
pub type TreeDragGroup<K, T> = DragDropContext<TreeDrag<K, T>>;

/// Where the drop mark shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// A line above the row, from this depth on.
    Above(u16),
    /// A line below the row, from this depth on.
    Below(u16),
    /// A box around the row.
    Around,
}

/// What a drag is over.
#[derive(Default)]
pub(super) struct DragOver {
    pub mark: Cell<Option<(u32, Mark)>>,
    /// Whether a drop would go into a tree without rows, which has no row to
    /// mark.
    pub into_empty: Cell<bool>,
    pub into_empty_changed: DependencySource,
    pointer: Cell<Offset>,
    /// The width of the tree, for right-to-left indentation.
    pub width: Cell<f32>,
    /// The closed branch under the drag, and since when.
    resting: Cell<Option<(u32, Instant)>>,
    ticked: Cell<Option<Instant>>,
    /// Opens branches and scrolls while the pointer stays still.
    ticker: RefCell<Option<Rc<Ticker>>>,
}

/// A drop that the tree would take.
struct Drop<K> {
    change: TreeMove<K>,
    mark: Option<(u32, Mark)>,
    /// The branch it would go into.
    inside: Option<u32>,
}

impl<K, T> View<K, T>
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    /// Follows a drag over the tree.
    pub fn drag_moved(self: &Rc<Self>, over: &DragTargetMove<TreeDrag<K, T>>) {
        let state = &self.tree.0.drag;
        state.pointer.set(over.local_position);
        self.update_drop(&over.data);
        if state.ticker.borrow().is_none() {
            let ticker = self.drag_ticker(&over.data);
            state.ticker.replace(Some(ticker));
        }
        let ticker = state.ticker.borrow().clone();
        if let Some(ticker) = ticker
            && !ticker.is_active()
            && self.needs_ticks()
        {
            state.ticked.set(None);
            ticker.start();
        }
    }

    fn drag_ticker(self: &Rc<Self>, data: &TreeDrag<K, T>) -> Rc<Ticker> {
        // The ticker lives in the controller, so it holds neither tree. It
        // asks for the view each time, since the view may rebuild.
        let target = Rc::downgrade(&self.tree.0);
        let (source, id, key) = (Rc::downgrade(&data.tree.0), data.id, data.key.clone());
        Rc::new_cyclic(|ticker: &Weak<Ticker>| {
            let ticker = ticker.clone();
            Ticker::with_frame_time(move |now, _| {
                let view = target
                    .upgrade()
                    .and_then(|tree| tree.view.borrow().upgrade());
                let keep = view.zip(source.upgrade()).is_some_and(|(view, source)| {
                    view.drag_tick(
                        now,
                        &TreeDrag {
                            tree: TreeController(source),
                            id,
                            key: key.clone(),
                        },
                    )
                });
                if !keep && let Some(ticker) = ticker.upgrade() {
                    ticker.stop();
                }
            })
        })
    }

    fn scroll_speed(&self) -> f32 {
        let y = self.tree.0.drag.pointer.get().y;
        let viewport = self.tree.0.scroll.viewport_extent();
        let edge = SCROLL_EDGE.min(viewport / 4.).max(1.);
        let depth = if y < edge {
            (y - edge) / edge
        } else {
            (y - (viewport - edge)).max(0.) / edge
        };
        let offset = self.tree.0.scroll.offset();
        let can_move = if depth < 0. {
            offset > self.tree.0.scroll.min_offset()
        } else {
            offset < self.tree.0.scroll.max_offset()
        };
        if can_move {
            depth.clamp(-1., 1.) * SCROLL_SPEED
        } else {
            0.
        }
    }

    fn needs_ticks(&self) -> bool {
        self.tree.0.drag.resting.get().is_some() || self.scroll_speed() != 0.
    }

    /// Advances what happens under a drag that rests. Returns whether there
    /// is more to come.
    fn drag_tick(&self, now: Instant, data: &TreeDrag<K, T>) -> bool {
        let state = &self.tree.0.drag;
        if !self.tree.0.scroll.has_clients() {
            return false;
        }
        let passed = state
            .ticked
            .replace(Some(now))
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
            .min(Duration::from_millis(100));
        let speed = self.scroll_speed();
        if speed != 0. {
            let scroll = &self.tree.0.scroll;
            let target = scroll.offset() + speed * passed.as_secs_f32();
            scroll.jump_to(target.clamp(scroll.min_offset(), scroll.max_offset()));
            self.update_drop(data);
        }
        if let Some((id, since)) = state.resting.get()
            && now.saturating_duration_since(since) >= OPEN_AFTER
        {
            state.resting.set(None);
            if self.tree.0.model.borrow().get(id).is_some() {
                self.tree.set_expanded(id, true);
            }
        }
        self.needs_ticks()
    }

    /// Finds out where a drop would go now and marks the place.
    fn update_drop(&self, data: &TreeDrag<K, T>) {
        let found = self.find_drop(data);
        let state = &self.tree.0.drag;
        let closed = found.as_ref().and_then(|drop| drop.inside).filter(|&id| {
            let model = self.tree.0.model.borrow();
            let slot = model.slot(id);
            slot.is_branch() && !slot.expanded
        });
        if state.resting.get().map(|(id, _)| id) != closed {
            state.resting.set(closed.map(|id| (id, Instant::now())));
        }
        let into_empty = found.as_ref().is_some_and(|drop| drop.mark.is_none());
        self.tree.0.set_into_empty(into_empty);
        self.tree.0.set_mark(found.and_then(|drop| drop.mark));
    }

    fn find_drop(&self, data: &TreeDrag<K, T>) -> Option<Drop<K>> {
        let inner = &self.tree.0;
        let keys = data.shared_keys();
        if keys.is_empty() {
            return None;
        }
        let pointer = inner.drag.pointer.get();
        let row = (inner.scroll.offset() + pointer.y) / inner.row_height.get().max(1.);
        let candidates = candidates(&inner.model.borrow(), row, |depth| {
            self.indented(pointer.x, depth)
        });
        // Resting where the nodes already are means no move, not the next
        // best place.
        if data.tree == self.tree {
            let (place, ..) = candidates.first()?;
            let model = inner.model.borrow();
            let ids: Vec<u32> = keys.iter().filter_map(|key| model.id(key)).collect();
            if model.is_same_place(&ids, place) {
                return None;
            }
        }
        let mut change = TreeMove {
            keys: keys.to_vec(),
            place: TreePlace::End,
        };
        for (place, mark, inside) in candidates {
            change.place = place;
            if self.allows(data, &change) {
                return Some(Drop {
                    change,
                    mark,
                    inside,
                });
            }
        }
        None
    }

    /// Whether a pointer at `x` is far enough in for a row of this depth.
    fn indented(&self, x: f32, depth: u16) -> bool {
        let width = self.tree.0.drag.width.get();
        let x = if self.tree.0.rtl.get() { width - x } else { x };
        x >= self.tree.0.indent_of(depth)
    }

    fn allows(&self, data: &TreeDrag<K, T>, change: &TreeMove<K>) -> bool {
        let model = self.tree.0.model.borrow();
        let fits = if data.tree == self.tree {
            let ids: Vec<u32> = change.keys.iter().filter_map(|key| model.id(key)).collect();
            model.check_move(&ids, &change.place).is_ok()
                && !model.is_same_place(&ids, &change.place)
        } else {
            change.keys.iter().all(|key| model.id(key).is_none())
        };
        drop(model);
        fits && self.can_drop.as_ref().is_none_or(|allows| allows(change))
    }

    pub fn drag_left(&self) {
        self.tree.0.clear_drag();
    }

    pub fn dropped(&self, data: &TreeDrag<K, T>) {
        let found = self.find_drop(data);
        self.tree.0.clear_drag();
        let Some(Drop { change, inside, .. }) = found else {
            return;
        };
        let inside = inside.map(|id| (id, self.tree.0.model.borrow().slot(id).generation));
        let same = data.tree == self.tree;
        let other = (!same).then(|| data.tree.selected().len());
        let moved = if same {
            self.tree.move_to(&change.keys, &change.place).is_ok()
        } else {
            self.take_from(&data.tree, &change)
        };
        if !moved {
            return;
        }
        self.focus_by_pointer();
        self.after_move(&change, inside);
        if other.is_some_and(|before| before != data.tree.selected().len()) {
            // Selected nodes left the other tree.
            let view = data.tree.0.view.borrow().upgrade();
            if let Some(view) = view {
                view.report_selection();
            }
        }
    }

    /// Brings nodes over from another tree, unless a key is taken here.
    fn take_from(&self, source: &TreeController<K, T>, change: &TreeMove<K>) -> bool {
        let clash = {
            let theirs = source.0.model.borrow();
            let ours = self.tree.0.model.borrow();
            let mut pending: Vec<u32> = change.keys.iter().filter_map(|k| theirs.id(k)).collect();
            let mut clash = false;
            while let Some(id) = pending.pop() {
                let slot = theirs.slot(id);
                clash |= ours.id(&slot.key).is_some();
                pending.extend(&slot.children);
            }
            clash
        };
        if clash {
            return false;
        }
        source
            .remove_all(&change.keys)
            .and_then(|nodes| self.tree.insert_all(nodes, &change.place))
            .is_ok()
    }

    /// Shows nodes that moved, `inside` a branch or not, and reports the move.
    fn after_move(&self, change: &TreeMove<K>, inside: Option<(u32, u32)>) {
        // A folder that was empty can open only now.
        if let Some((id, generation)) = inside
            && self.tree.is_live(id, generation)
        {
            self.tree.set_expanded(id, true);
        }
        let ids: Vec<u32> = change
            .keys
            .iter()
            .filter_map(|key| self.tree.id(key))
            .collect();
        if let Some(&first) = ids.first() {
            self.tree.0.set_active(Some(first));
            self.tree.0.scroll_to(first, true);
        }
        if self.tree.0.mode.get() != super::TreeSelection::None
            && (ids.len() == 1 || self.tree.0.mode.get() == super::TreeSelection::Multiple)
        {
            self.change_selection(ids);
        }
        if let Some(callback) = &self.on_move {
            callback(change);
        }
    }
}

type Candidate<K> = (TreePlace<K>, Option<(u32, Mark)>, Option<u32>);

/// The places that a pointer at `row` (with the fraction of the row) may mean,
/// best first.
fn candidates<K: Clone + Eq + Hash, T>(
    model: &Model<K, T>,
    row: f32,
    indented: impl Fn(u16) -> bool,
) -> Vec<Candidate<K>> {
    let rows = model.rows();
    let Some(&last) = rows.last() else {
        return vec![(TreePlace::End, None, None)];
    };
    let index = row.max(0.) as usize;
    let Some(&id) = rows.get(index) else {
        return vec![(TreePlace::End, Some((last, Mark::Below(0))), None)];
    };
    let slot = model.slot(id);
    let key = || slot.key.clone();
    let within = row.max(0.).fract();
    let before = (
        TreePlace::Before(key()),
        Some((id, Mark::Above(slot.depth))),
        None,
    );
    let inside = (TreePlace::Inside(key()), Some((id, Mark::Around)), Some(id));
    let after = match slot.children.first() {
        // Right below an open branch is above its first child.
        Some(&child) if slot.expanded => (
            TreePlace::Before(model.slot(child).key.clone()),
            Some((id, Mark::Below(slot.depth.saturating_add(1)))),
            None,
        ),
        _ => {
            // Below the last node of a branch, the pointer's indentation
            // says how far out the drop goes.
            let floor = rows
                .get(index + 1)
                .map_or(0, |&next| model.slot(next).depth);
            let mut target = id;
            while model.slot(target).depth > floor && !indented(model.slot(target).depth) {
                target = model.parent(target).expect("a nested node has a parent");
            }
            let target = model.slot(target);
            (
                TreePlace::After(target.key.clone()),
                Some((id, Mark::Below(target.depth))),
                None,
            )
        }
    };
    match (within < 0.25, within > 0.75, within < 0.5) {
        (true, ..) => vec![before, inside],
        (_, true, _) => vec![after, inside],
        (.., true) => vec![inside, before, after],
        _ => vec![inside, after, before],
    }
}

impl<K: Clone + Eq + Hash, T> Inner<K, T> {
    fn set_mark(&self, mark: Option<(u32, Mark)>) {
        let old = self.drag.mark.replace(mark);
        if old == mark {
            return;
        }
        for (id, _) in [old, mark].into_iter().flatten() {
            self.changed_row(id);
        }
    }

    fn set_into_empty(&self, into_empty: bool) {
        if self.drag.into_empty.replace(into_empty) != into_empty {
            self.drag.into_empty_changed.notify();
        }
    }

    fn clear_drag(&self) {
        self.set_mark(None);
        self.set_into_empty(false);
        self.drag.resting.set(None);
        let ticker = self.drag.ticker.take();
        if let Some(ticker) = ticker {
            ticker.stop();
        }
    }
}

/// Alt+Up and Alt+Down move the grabbed nodes past a sibling, Alt+Right puts
/// them into the sibling above and Alt+Left behind their parent.
pub(super) fn move_by_key<K, T>(view: &View<K, T>, key: &KeyboardKey, rtl: bool) -> bool
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let KeyboardKey::Named(arrow) = key else {
        return false;
    };
    let forward = if rtl {
        NamedKey::ArrowLeft
    } else {
        NamedKey::ArrowRight
    };
    let Some(active) = view.tree.0.model.borrow().active else {
        return false;
    };
    let ids = view.tree.grabbed(active);
    let (Some(&first), Some(&last)) = (ids.first(), ids.last()) else {
        return false;
    };
    let (place, inside) = {
        let model = view.tree.0.model.borrow();
        let sibling = |id: u32, step: isize| {
            let index = model.slot(id).index as usize;
            model
                .siblings(model.parent(id))
                .get(index.checked_add_signed(step)?)
                .copied()
        };
        let key_of = |id: u32| model.slot(id).key.clone();
        match arrow {
            NamedKey::ArrowUp => (
                sibling(first, -1).map(|id| TreePlace::Before(key_of(id))),
                None,
            ),
            NamedKey::ArrowDown => (
                sibling(last, 1).map(|id| TreePlace::After(key_of(id))),
                None,
            ),
            NamedKey::ArrowLeft | NamedKey::ArrowRight if *arrow == forward => {
                let into = sibling(first, -1);
                let inside = into.map(|id| (id, model.slot(id).generation));
                (into.map(|id| TreePlace::Inside(key_of(id))), inside)
            }
            NamedKey::ArrowLeft | NamedKey::ArrowRight => (
                model.parent(first).map(|id| TreePlace::After(key_of(id))),
                None,
            ),
            _ => return false,
        }
    };
    let Some(place) = place else { return true };
    let keys = view.tree.keys(&ids, &view.tree.0.model.borrow());
    let change = TreeMove { keys, place };
    let data = TreeDrag {
        tree: view.tree.clone(),
        id: active,
        key: change.keys[0].clone(),
    };
    if view.allows(&data, &change) && view.tree.move_to(&change.keys, &change.place).is_ok() {
        view.after_move(&change, inside);
    }
    true
}
