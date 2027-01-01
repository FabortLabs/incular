//! Retained undo/redo state for editable text.
//!
//! The controller owns history independently from any widget element. It
//! observes the authoritative `TextEditingController`, stores persistent
//! rope snapshots with each prior selection, and exposes availability through the
//! runtime's `Signal` type so only consumers that read history state rebuild.
//!
//! The standalone controller records committed text changes immediately.
//! Retained EditableText uses Flutter's 500 ms grouping and defers the
//! first valid selection's baseline to the end of that first group.
//! Both modes can record typing, deletion, cut/paste, and committed IME
//! values; the grouped mode filters invalid selections and compositions
//! according to the target platform.
//! Historical notification arguments are not authoritative current state;
//! reentrant edits before this observer runs can coalesce intermediate values.
//! Transient, never a step: preedit set/clear, selection and caret moves,
//! and the composing marker. A cancelled composition leaves no trace, and
//! any committed value change clears the transient overlay so preedit never
//! describes a stale value. Material installs Widgets formatters through
//! retained subscriptions; Text applies them before committing or notifying
//! history, so rejected intermediate values are not recorded.
//! Redo clears on the next committed text change, including after an undo.
//! Controller replacement starts fresh: the old history drops with its
//! listener and the new controller tracks from its current value.
//! Restoration is a baseline, not an edit: binding rebaselines current and
//! clears both stacks instead of recording an undo step.
//! Reentrant edits made by listeners during notification commit normally —
//! newer wins and snapshots are never restored over them; edits made while
//! an undo/redo application is dispatching are absorbed into current without
//! creating steps, so current always tracks the editor.

use crate::Signal;
use incular_core::time::Instant;
use incular_text::{EditingSnapshot, TextEditingController};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::{Rc, Weak},
    time::Duration,
};

/// Observable availability state for an [`UndoHistoryController`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndoHistoryState {
    pub can_undo: bool,
    pub can_redo: bool,
}

// Each entry holds an independent root, not a flattened value or a delta
// against its neighbour. Unchanged subtrees are shared across the current
// value, pending group and both stacks.
struct History {
    current: EditingSnapshot,
    undo: VecDeque<EditingSnapshot>,
    redo: VecDeque<EditingSnapshot>,
    max_entries: usize,
    grouped: Option<Box<GroupedHistory>>,
}

/// The time that the grouped histories of a runtime share, and those with a
/// group to close. An idle editor costs a frame nothing.
#[derive(Default)]
pub(crate) struct UndoGroups {
    now: Cell<Option<Instant>>,
    /// By the time they are due. A group closed early stays until then.
    armed: RefCell<VecDeque<(Instant, Weak<Inner>)>>,
}

impl UndoGroups {
    pub(crate) fn now(&self) -> Option<Instant> {
        self.now.get()
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let mut armed = self.armed.borrow_mut();
        while let Some((due, history)) = armed.front() {
            let waits = history
                .upgrade()
                .is_some_and(|inner| inner.history.borrow().due() == Some(*due));
            if waits {
                return Some(*due);
            }
            armed.pop_front();
        }
        None
    }

    /// Closes the groups due by `now`. The time never goes back.
    pub(crate) fn advance_to(&self, now: Instant) {
        let now = self.now.get().map_or(now, |last| last.max(now));
        self.now.set(Some(now));
        loop {
            let due = {
                let mut armed = self.armed.borrow_mut();
                let is_due = armed.front().is_some_and(|(due, _)| *due <= now);
                is_due.then(|| armed.pop_front()).flatten()
            };
            let Some((_, history)) = due else {
                return;
            };
            if let Some(inner) = history.upgrade()
                && inner.close_group(now)
            {
                inner.sync_state();
            }
        }
    }

    fn arm(&self, due: Instant, history: Weak<Inner>) {
        let mut armed = self.armed.borrow_mut();
        // Almost always the last one, as all groups are open equally long.
        let index = armed.partition_point(|(other, _)| *other <= due);
        armed.insert(index, (due, history));
    }
}

struct GroupedHistory {
    groups: Rc<UndoGroups>,
    /// The runtime's time may still be behind this.
    created: Instant,
    pending: Option<(Instant, EditingSnapshot)>,
    seeded: bool,
    android: bool,
}

impl History {
    fn due(&self) -> Option<Instant> {
        let (due, _) = self.grouped.as_ref()?.pending.as_ref()?;
        Some(*due)
    }

    /// Returns when the group is due if the value opens one.
    fn schedule_group(&mut self, value: &EditingSnapshot, has_selection: bool) -> Option<Instant> {
        let group = self.grouped.as_mut().expect("grouped history");
        if !has_selection {
            return None;
        }
        let previous = group
            .pending
            .as_ref()
            .map(|(_, value)| value)
            .or_else(|| group.seeded.then_some(&self.current));
        if previous.is_some()
            && !group.android
            && value
                .composing
                .is_some_and(|range| range.start != range.end)
        {
            return None;
        }
        let composing = if group.android { None } else { value.composing };
        if previous
            .is_some_and(|previous| previous.same_text(value) && previous.composing == composing)
        {
            return None;
        }
        let mut accepted = value.clone();
        accepted.composing = composing;
        if let Some((_, pending)) = group.pending.as_mut() {
            *pending = accepted;
            return None;
        }
        let now = group.groups.now().unwrap_or(group.created);
        let due = now.max(group.created) + Duration::from_millis(500);
        group.pending = Some((due, accepted));
        Some(due)
    }

    fn advance_group(&mut self, now: Instant) -> bool {
        let Some(group) = self.grouped.as_mut() else {
            return false;
        };
        let Some((_, next)) = group.pending.take_if(|(due, _)| *due <= now) else {
            return false;
        };
        if !group.seeded {
            group.seeded = true;
            self.current = next;
            return false;
        }
        if self.current == next {
            return false;
        }
        self.push_value(next);
        true
    }

    fn push_value(&mut self, next: EditingSnapshot) {
        let previous = std::mem::replace(&mut self.current, next);
        if self.max_entries > 0 {
            self.undo.push_back(previous);
            trim_history(&mut self.undo, self.max_entries);
        }
        self.redo.clear();
    }

    fn reset(&mut self, value: EditingSnapshot) {
        self.current = value;
        self.undo.clear();
        self.redo.clear();
        if let Some(group) = self.grouped.as_mut() {
            group.pending = None;
            group.seeded = true;
        }
    }

    // Independent roots remain valid across reentrant edits; no rebasing.
    fn absorb(&mut self, value: EditingSnapshot) {
        self.current = value;
    }
}

const DEFAULT_MAX_ENTRIES: usize = 100;

fn trim_history(entries: &mut VecDeque<EditingSnapshot>, max_entries: usize) {
    while entries.len() > max_entries {
        entries.pop_front();
    }
}

struct Inner {
    editor: TextEditingController,
    history: RefCell<History>,
    applying: Cell<bool>,
    restoration_generation: Cell<u64>,
    state: Signal<UndoHistoryState>,
    widget_binding: RefCell<Option<Box<WidgetUndoBinding>>>,
    listener: usize,
}

struct WidgetUndoBinding {
    controller: incular_widgets::UndoHistoryController,
    _undo: incular_core::ChangeNotifierSubscription,
    _redo: incular_core::ChangeNotifierSubscription,
}

impl Inner {
    /// Returns whether availability needs syncing.
    fn close_group(&self, now: Instant) -> bool {
        self.history.borrow_mut().advance_group(now)
    }

    fn availability(&self) -> UndoHistoryState {
        let history = self.history.borrow();
        UndoHistoryState {
            can_undo: !history.undo.is_empty(),
            can_redo: !history.redo.is_empty(),
        }
    }

    fn sync_state(&self) {
        let _ = self.state.set(self.availability());
        let widget = self
            .widget_binding
            .borrow()
            .as_ref()
            .map(|binding| binding.controller.clone());
        if let Some(widget) = widget {
            let state = self.availability();
            widget.set_value(incular_widgets::UndoHistoryValue {
                can_undo: state.can_undo,
                can_redo: state.can_redo,
            });
        }
    }

    /// Records the latest snapshot. Returns whether availability needs syncing.
    fn record(self: &Rc<Self>, value: &EditingSnapshot) -> bool {
        // Restoration is a baseline, not an edit: rebaseline instead of
        // recording an undo step when the generation changed.
        let generation = self.editor.restoration_generation();
        if generation != self.restoration_generation.get() {
            self.restoration_generation.set(generation);
            self.history.borrow_mut().reset(value.clone());
            return true;
        }
        if self.applying.get() {
            self.history.borrow_mut().absorb(value.clone());
            return false;
        }

        let mut history = self.history.borrow_mut();
        if history.grouped.is_some() {
            let due = history.schedule_group(value, self.editor.selection_if_set().is_some());
            if let (Some(due), Some(group)) = (due, &history.grouped) {
                group.groups.arm(due, Rc::downgrade(self));
            }
            return false;
        }
        if history.current.same_text(value) {
            // Selection/caret changes are part of the current editing
            // state, but should not create an undo step by themselves.
            history.current.selection = value.selection;
            history.current.composing = value.composing;
            false
        } else {
            history.push_value(value.clone());
            true
        }
    }

    fn apply_history_value(&self, value: EditingSnapshot) {
        struct RestorePrevious<'a> {
            inner: &'a Inner,
            previous: bool,
            completed: bool,
        }

        impl Drop for RestorePrevious<'_> {
            fn drop(&mut self) {
                let value = self.inner.editor.snapshot();
                self.inner.history.borrow_mut().absorb(value);
                self.inner.applying.set(self.previous);
                if self.completed {
                    self.inner.sync_state();
                }
            }
        }

        let previous = self.applying.replace(true);
        let mut guard = RestorePrevious {
            inner: self,
            previous,
            completed: false,
        };
        self.editor.set_snapshot(value);
        guard.completed = true;
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.editor.remove_listener(self.listener);
    }
}

/// A cloneable, widget-independent undo/redo controller for text editing.
#[derive(Clone)]
pub struct UndoHistoryController {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for UndoHistoryController {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UndoHistoryController")
            .field("editor", &self.inner.editor)
            .field("state", &self.status())
            .finish()
    }
}

impl UndoHistoryController {
    /// Starts tracking an existing editor without adding its initial value to
    /// history.
    #[must_use]
    pub fn new(editor: TextEditingController) -> Self {
        Self::with_grouping(editor, None)
    }

    pub(crate) fn new_flutter(
        editor: TextEditingController,
        groups: &Rc<UndoGroups>,
        now: Instant,
        android: bool,
    ) -> Self {
        Self::with_grouping(
            editor,
            Some(Box::new(GroupedHistory {
                groups: groups.clone(),
                created: now,
                pending: None,
                seeded: false,
                android,
            })),
        )
    }

    pub(crate) fn set_android_composition_history(&self, enabled: bool) {
        if let Some(group) = self.inner.history.borrow_mut().grouped.as_mut() {
            group.android = enabled;
        }
    }

    fn with_grouping(editor: TextEditingController, grouped: Option<Box<GroupedHistory>>) -> Self {
        let initial = editor.snapshot();
        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| {
            let listener = {
                let weak = weak.clone();
                editor.add_snapshot_listener(move || {
                    if let Some(inner) = weak.upgrade()
                        && inner.record(&inner.editor.snapshot())
                    {
                        inner.sync_state();
                    }
                })
            };
            Inner {
                editor: editor.clone(),
                history: RefCell::new(History {
                    current: initial,
                    undo: VecDeque::new(),
                    redo: VecDeque::new(),
                    max_entries: DEFAULT_MAX_ENTRIES,
                    grouped,
                }),
                applying: Cell::new(false),
                restoration_generation: Cell::new(editor.restoration_generation()),
                state: Signal::new_framework(UndoHistoryState::default()),
                widget_binding: RefCell::new(None),
                listener,
            }
        });
        inner.record(&editor.snapshot());
        Self { inner }
    }

    /// Keeps widget requests attached only while this editor owns the
    /// retained history. The listeners do not keep the editor alive.
    pub(crate) fn bind_widget_controller(
        &self,
        next: Option<incular_widgets::UndoHistoryController>,
    ) {
        if self
            .inner
            .widget_binding
            .borrow()
            .as_ref()
            .map(|binding| &binding.controller)
            == next.as_ref()
        {
            return;
        }
        self.inner.widget_binding.borrow_mut().take();
        let Some(controller) = next else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        let undo = controller.on_undo().add_listener(move || {
            if let Some(inner) = weak.upgrade() {
                let _ = UndoHistoryController { inner }.undo();
            }
        });
        let weak = Rc::downgrade(&self.inner);
        let redo = controller.on_redo().add_listener(move || {
            if let Some(inner) = weak.upgrade() {
                let _ = UndoHistoryController { inner }.redo();
            }
        });
        *self.inner.widget_binding.borrow_mut() = Some(Box::new(WidgetUndoBinding {
            controller,
            _undo: undo,
            _redo: redo,
        }));
        self.inner.sync_state();
    }

    #[must_use]
    pub fn editor(&self) -> TextEditingController {
        self.inner.editor.clone()
    }

    /// Returns the signal used by reactive consumers to observe availability.
    #[must_use]
    pub fn state_signal(&self) -> Signal<UndoHistoryState> {
        self.inner.state.clone()
    }

    /// Short alias for [`Self::state_signal`].
    #[must_use]
    pub fn signal(&self) -> Signal<UndoHistoryState> {
        self.state_signal()
    }

    #[must_use]
    pub fn status(&self) -> UndoHistoryState {
        self.inner.state.get()
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.status().can_undo
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.status().can_redo
    }

    /// Limits the number of committed text states retained by this history.
    /// A value of zero disables recording while keeping the current editor
    /// value usable. Existing entries are trimmed immediately.
    pub fn set_max_entries(&self, max_entries: usize) {
        let mut history = self.inner.history.borrow_mut();
        history.max_entries = max_entries;
        trim_history(&mut history.undo, max_entries);
        trim_history(&mut history.redo, max_entries);
        drop(history);
        self.inner.sync_state();
    }

    #[must_use]
    pub fn max_entries(&self) -> usize {
        self.inner.history.borrow().max_entries
    }

    /// Moves the editor to the previous value, if one exists.
    #[must_use]
    pub fn undo(&self) -> bool {
        let target = {
            let mut history = self.inner.history.borrow_mut();
            if let Some(group) = history.grouped.as_mut() {
                if !group.seeded {
                    return false;
                }
                if group.pending.take().is_some() {
                    let target = history.current.clone();
                    drop(history);
                    self.inner.apply_history_value(target);
                    return true;
                }
            }
            let Some(target) = history.undo.pop_back() else {
                return false;
            };
            let current = std::mem::replace(&mut history.current, target.clone());
            if history.max_entries > 0 {
                history.redo.push_back(current);
                let max_entries = history.max_entries;
                trim_history(&mut history.redo, max_entries);
            }
            target
        };
        self.inner.apply_history_value(target);
        true
    }

    /// Moves the editor to the next value, if one exists.
    #[must_use]
    pub fn redo(&self) -> bool {
        let target = {
            let mut history = self.inner.history.borrow_mut();
            let Some(target) = history.redo.pop_back() else {
                return false;
            };
            let current = std::mem::replace(&mut history.current, target.clone());
            if history.max_entries > 0 {
                history.undo.push_back(current);
                let max_entries = history.max_entries;
                trim_history(&mut history.undo, max_entries);
            }
            target
        };
        self.inner.apply_history_value(target);
        true
    }

    /// Discards undo and redo entries while retaining the current editor text.
    pub fn clear(&self) {
        self.inner
            .history
            .borrow_mut()
            .reset(self.inner.editor.snapshot());
        self.inner.sync_state();
    }
}
