//! The state behind a dock area.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    hash::Hash,
    rc::Rc,
};

use incular_core::{
    Offset, Rect, Size,
    reactivity::{DependencySource, Subscription},
    time::Instant,
};
use incular_widgets::{
    FocusNode,
    internal::{FrameDelegate, FrameGeometry, FrameTick},
};

use super::{
    area::Shell,
    divider::{GripKey, GripState},
    drag::Drag,
    geometry::{Geometry, GroupBox},
    layout::{DockError, DockLayout, DropZone, Place},
    strip::StripState,
    windows::Floats,
};

/// How many closed or torn-off panes keep their place in the splits. An
/// editor opens many files over a day.
const MAX_PLACES: usize = 64;

/// Learns where the area is in its window each time the page is laid out.
#[derive(Default)]
pub(super) struct Probe {
    pub origin: Cell<Option<Offset>>,
    /// The area has a place for the first time.
    pub found: DependencySource,
}

impl FrameTick for Probe {
    fn tick(&self, _: Instant) -> bool {
        false
    }

    fn is_active(&self) -> bool {
        false
    }

    fn wants_geometry(&self) -> bool {
        true
    }

    fn geometry(&self, geometry: FrameGeometry) {
        if self
            .origin
            .replace(Some(geometry.layout_rect.origin))
            .is_none()
        {
            self.found.notify();
        }
    }
}

/// Owns the arrangement of a [`DockArea`](super::DockArea) and changes it.
///
/// Clones share one state. Show a controller in one area at a time.
///
/// `K` names a pane: an enum for a fixed set of tools, or an id or path for
/// documents. A pane is open while the layout holds it, docked or floating.
pub struct DockController<K>(pub(super) Rc<Core<K>>);

impl<K> Clone for DockController<K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K> PartialEq for DockController<K> {
    /// Whether both are handles to the same state.
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What the area remembers about one open pane.
pub(super) struct PaneState {
    /// Keys the pane's content among the area's children, so that it keeps
    /// its state wherever it goes.
    pub id: u64,
    pub tab_focus: FocusNode,
    /// A tab that never showed has no content yet.
    pub shown: Cell<bool>,
    /// The pointer gave its tab the focus, which then shows no ring.
    pub pressed: Cell<bool>,
    /// The tab rebuilds with the layout, so what it shows of the pointer and
    /// the keyboard is here.
    pub hovered: Cell<bool>,
    pub focused: Cell<bool>,
    /// The floating panel's place and the pointer's when it was grabbed. The
    /// panel rebuilds as it moves, so this can't live in its widgets.
    pub grabbed: Cell<Option<(Rect, Offset)>>,
}

pub(super) struct Core<K> {
    layout: RefCell<DockLayout<K>>,
    initial: RefCell<DockLayout<K>>,
    /// Where panes that left the split area were.
    places: RefCell<VecDeque<(K, Place<K>)>>,
    /// Which panes are open and how they are grouped.
    pub structure: DependencySource,
    /// Every change of the layout, sizes included.
    pub changed: DependencySource,
    /// The same, but only once at the end of a drag.
    settled: DependencySource,

    // The rest belongs to the area that shows the layout.
    panes: RefCell<HashMap<K, Rc<PaneState>>>,
    next_id: Cell<u64>,
    pub geometry: RefCell<Geometry<K>>,
    /// Tells where the area is in its window.
    pub probe: Rc<Probe>,
    pub probe_frame: FrameDelegate,
    /// How many mounted areas show this. An area that moves to another part
    /// of the page mounts there before it unmounts here.
    mounts: Cell<usize>,
    /// Tells this controller from any other one.
    pub id: u64,
    /// The last pointer that went down over the area or one of its windows.
    pub pressed: Cell<Option<(u64, u64)>>,
    pub strips: RefCell<HashMap<Vec<usize>, Rc<StripState>>>,
    pub grips: RefCell<HashMap<GripKey, Rc<GripState>>>,
    pub drag: RefCell<Option<Drag<K>>>,
    pub drag_changed: DependencySource,
    pub floats: Floats<K>,
    /// The latest description of the area.
    pub shell: RefCell<Option<Rc<Shell<K>>>>,
}

impl<K: Clone + Eq + Hash + 'static> DockController<K> {
    /// Starts with `layout`, which [`Self::reset`] also returns to.
    #[must_use]
    pub fn new(layout: DockLayout<K>) -> Self {
        thread_local! {
            static NEXT: Cell<u64> = const { Cell::new(0) };
        }
        let id = NEXT.get();
        NEXT.set(id + 1);
        let probe = Rc::new(Probe::default());
        Self(Rc::new(Core {
            initial: RefCell::new(layout.clone()),
            layout: RefCell::new(layout),
            places: RefCell::default(),
            structure: DependencySource::default(),
            changed: DependencySource::default(),
            settled: DependencySource::default(),
            panes: RefCell::default(),
            next_id: Cell::new(0),
            geometry: RefCell::default(),
            probe_frame: FrameDelegate::new(probe.clone()),
            probe,
            mounts: Cell::default(),
            id,
            pressed: Cell::default(),
            strips: RefCell::default(),
            grips: RefCell::default(),
            drag: RefCell::new(None),
            drag_changed: DependencySource::default(),
            floats: Floats::default(),
            shell: RefCell::new(None),
        }))
    }

    /// The current layout, with torn-off windows where they are now. A widget
    /// that reads it while it builds rebuilds when the layout changes.
    #[must_use]
    pub fn layout(&self) -> DockLayout<K> {
        self.0.changed.track();
        self.0.current()
    }

    /// Runs `callback` with the new layout after every change, for example to
    /// save it, until the subscription drops. A drag that resizes counts once,
    /// at its end. Moving or resizing a torn-off window is not a change;
    /// [`Self::layout`] reads its place when asked, also after it closed, so
    /// save once more when the application ends.
    #[must_use = "the callback stops when the subscription drops"]
    pub fn on_change(&self, callback: impl Fn(&DockLayout<K>) + 'static) -> Subscription {
        let core = Rc::downgrade(&self.0);
        self.0.settled.subscribe((), move || {
            if let Some(core) = core.upgrade() {
                callback(&core.current());
            }
        })
    }

    /// Replaces the whole layout, for example with a saved one.
    pub fn set_layout(&self, layout: DockLayout<K>) {
        self.0.places.borrow_mut().clear();
        self.0.floats.close_moved(&self.0.current(), &layout);
        self.0.change(|current| *current = layout);
    }

    /// Returns to the layout the controller started with.
    pub fn reset(&self) {
        let initial = self.0.initial.borrow().clone();
        self.set_layout(initial);
    }

    /// Whether the pane is docked or floating.
    #[must_use]
    pub fn is_open(&self, pane: &K) -> bool {
        self.0.structure.track();
        self.0.layout.borrow().contains(pane)
    }

    /// Shows a pane. One that is open comes to the front; one that was closed
    /// returns to where it was docked, as far as that place still exists; a
    /// new one joins the first group.
    pub fn open(&self, pane: K) {
        if !self.activate(&pane) {
            self.0.redock(&pane);
        }
    }

    /// Brings an open pane to the front. Returns whether it is open.
    pub fn activate(&self, pane: &K) -> bool {
        self.0.activate(pane)
    }

    /// Closes a pane without asking [`Pane::on_close`](super::Pane::on_close).
    /// Returns whether it was open.
    pub fn close(&self, pane: &K) -> bool {
        self.0.close(pane)
    }

    /// Opens a closed pane or closes an open one, as a View menu does.
    pub fn toggle(&self, pane: K) {
        if !self.close(&pane) {
            self.open(pane);
        }
    }

    /// Opens a pane at a place, or moves it there.
    ///
    /// # Errors
    /// See [`DockLayout::dock`].
    pub fn dock(&self, pane: K, zone: DropZone<K>) -> Result<(), DockError> {
        self.0.dock(pane, zone)
    }

    /// Tears a pane off into a window of its own, near where it is now. Where
    /// the system has no such windows it floats inside the area.
    pub fn float(&self, pane: K) {
        self.0.float(pane, None);
    }

    /// Returns a floating pane to where it was docked. Returns whether it was
    /// floating.
    pub fn dock_back(&self, pane: &K) -> bool {
        self.0.dock_back(pane)
    }
}

impl<K: Clone + Eq + Hash + 'static> Core<K> {
    /// Reads the layout without subscribing.
    pub fn read<R>(&self, read: impl FnOnce(&DockLayout<K>) -> R) -> R {
        read(&self.layout.borrow())
    }

    /// The layout with each torn-off window at its present place.
    pub fn current(&self) -> DockLayout<K> {
        let mut layout = self.layout.borrow().clone();
        for (pane, rect) in self.floats.window_rects(self.probe.origin.get()) {
            layout.set_floating_rect(&pane, rect);
        }
        layout
    }

    /// Writes the places of the windows into the layout, before they go.
    pub fn remember_windows(&self) {
        let current = self.current();
        self.layout.replace(current);
    }

    pub fn mounted(&self, present: bool) {
        let mounts = self.mounts.get();
        self.mounts.set(if present {
            mounts + 1
        } else {
            mounts.saturating_sub(1)
        });
        if self.mounts.get() > 0 {
            return;
        }
        self.remember_windows();
        self.floats.close_all();
        self.probe.origin.set(None);
        self.pressed.set(None);
        // The description holds what the application gave the area, which may
        // hold this controller again.
        let shell = self.shell.take();
        let drag = self.drag.take();
        self.strips.borrow_mut().clear();
        self.grips.borrow_mut().clear();
        self.geometry.take();
        drop((shell, drag));
    }

    /// Changes which panes are open or how they are grouped.
    fn change<R>(&self, change: impl FnOnce(&mut DockLayout<K>) -> R) -> R {
        let current = self.current();
        let result = {
            let mut layout = self.layout.borrow_mut();
            *layout = current;
            let result = change(&mut layout);
            self.panes
                .borrow_mut()
                .retain(|pane, _| layout.contains(pane));
            result
        };
        let lost = self
            .drag
            .borrow()
            .as_ref()
            .is_some_and(|drag| !self.layout.borrow().contains(&drag.pane));
        if lost {
            self.drag.take();
            self.drag_changed.notify();
        }
        self.structure.notify();
        self.changed.notify();
        self.settled.notify();
        result
    }

    /// Takes a pane out and remembers its place.
    fn take(&self, layout: &mut DockLayout<K>, pane: &K) -> bool {
        match layout.remove(pane) {
            Some(Some(place)) => {
                let mut places = self.places.borrow_mut();
                places.retain(|(known, _)| known != pane);
                if places.len() == MAX_PLACES {
                    places.pop_front();
                }
                places.push_back((pane.clone(), place));
                true
            }
            Some(None) => true,
            None => false,
        }
    }

    pub fn activate(&self, pane: &K) -> bool {
        let layout = self.layout.borrow();
        if !layout.contains(pane) {
            return false;
        }
        let in_front = layout.floating().last().map(|entry| &entry.pane) == Some(pane);
        let shows = layout.is_showing(pane) && (in_front || !layout.is_floating(pane));
        drop(layout);
        if !shows {
            self.change(|layout| layout.activate(pane));
        }
        self.floats.activate_window(pane);
        true
    }

    pub fn close(&self, pane: &K) -> bool {
        self.read(|layout| layout.contains(pane)) && self.change(|layout| self.take(layout, pane))
    }

    /// Closes a pane as its user, so that the pane may refuse.
    pub fn request_close(&self, pane: &K) {
        let shell = self.shell.borrow().clone();
        let allowed = shell
            .and_then(|shell| shell.pane(pane))
            .is_none_or(|pane| pane.may_close());
        if allowed {
            self.close(pane);
        }
    }

    pub fn dock(&self, pane: K, zone: DropZone<K>) -> Result<(), DockError> {
        if let DropZone::Float(rect) = zone {
            let mut probe = DockLayout::default();
            probe.dock(pane.clone(), DropZone::Float(rect))?;
            self.float(pane, Some(rect));
            return Ok(());
        }
        let mut next = self.current();
        next.dock(pane, zone)?;
        if next != self.current() {
            self.change(|layout| *layout = next);
        }
        Ok(())
    }

    pub fn float(&self, pane: K, rect: Option<Rect>) {
        if rect.is_none() && self.read(|layout| layout.is_floating(&pane)) {
            self.activate(&pane);
            return;
        }
        if rect.is_some() {
            // Its window reopens at the new place.
            self.floats.close_window(&pane);
        }
        let rect = rect.unwrap_or_else(|| self.float_rect(&pane));
        self.change(|layout| {
            self.take(layout, &pane);
            // Its tab leaves the pointer.
            self.pane_state(&pane).hovered.set(false);
            layout
                .dock(pane, DropZone::Float(rect))
                .expect("the rectangle was checked");
        });
    }

    /// Where a pane floats when nobody says where: over its present place, a
    /// little to the side, at a usable size.
    fn float_rect(&self, pane: &K) -> Rect {
        let geometry = self.geometry.borrow();
        let from = geometry.group_of(pane).map(GroupBox::rect);
        let size = self.float_size(from.map(|rect| rect.size));
        let origin = from.map_or(Offset::new(32., 32.), |rect| {
            rect.origin + Offset::new(24., 24.)
        });
        Rect::from_origin_size(origin, size)
    }

    /// The size of a floating pane that had `docked` before.
    pub fn float_size(&self, docked: Option<Size>) -> Size {
        docked.map_or(Size::new(360., 280.), |size| {
            Size::new(size.width.clamp(280., 640.), size.height.clamp(200., 520.))
        })
    }

    pub fn dock_back(&self, pane: &K) -> bool {
        if !self.read(|layout| layout.is_floating(pane)) {
            return false;
        }
        self.redock(pane);
        true
    }

    fn redock(&self, pane: &K) {
        let place = {
            let places = self.places.borrow();
            let mut known = places.iter().filter(|(known, _)| known == pane);
            known.next().map(|(_, place)| place.clone())
        };
        self.change(|layout| {
            layout.remove(pane);
            layout.restore(pane.clone(), place.as_ref());
        });
    }

    /// Says that the sizes a drag or a key changed are final.
    pub fn settle(&self) {
        self.settled.notify();
    }

    /// Sets the sizes in one split. Pane content does not rebuild for it.
    pub fn resize_split(&self, split: &[usize], extents: &[f32]) {
        if self.layout.borrow_mut().set_shares(split, extents) {
            self.changed.notify();
        }
    }

    pub fn move_float(&self, pane: &K, rect: Rect) {
        if self.layout.borrow_mut().set_floating_rect(pane, rect) {
            self.changed.notify();
        }
    }

    pub fn pane_state(&self, pane: &K) -> Rc<PaneState> {
        self.panes
            .borrow_mut()
            .entry(pane.clone())
            .or_insert_with(|| {
                let id = self.next_id.get();
                self.next_id.set(id + 1);
                Rc::new(PaneState {
                    id,
                    tab_focus: FocusNode::new(),
                    shown: Cell::new(false),
                    pressed: Cell::new(false),
                    hovered: Cell::new(false),
                    focused: Cell::new(false),
                    grabbed: Cell::new(None),
                })
            })
            .clone()
    }

    pub fn strip(&self, path: &[usize]) -> Rc<StripState> {
        let mut strips = self.strips.borrow_mut();
        if let Some(strip) = strips.get(path) {
            return strip.clone();
        }
        let strip = Rc::new(StripState::default());
        strips.insert(path.to_vec(), strip.clone());
        strip
    }

    pub fn grip(&self, split: &[usize], index: usize) -> Rc<GripState> {
        let mut grips = self.grips.borrow_mut();
        grips.entry((split.to_vec(), index)).or_default().clone()
    }

    /// Shows a tab `step` places after a docked pane, wrapping around, and
    /// gives it the keyboard.
    pub fn step_tab(&self, pane: &K, step: isize) {
        let next = self.read(|layout| {
            let (panes, _) = layout.group(pane)?;
            let at = panes.iter().position(|open| open == pane)?;
            let next = (at as isize + step).rem_euclid(panes.len() as isize) as usize;
            Some(panes[next].clone())
        });
        if let Some(next) = next {
            self.focus_tab(&next);
        }
    }

    /// Shows a pane's tab and gives it the keyboard.
    pub fn focus_tab(&self, pane: &K) {
        self.activate(pane);
        self.pane_state(pane).tab_focus.request_focus();
    }

    /// The same for a tab that the pointer pressed.
    pub fn press_tab(&self, pane: &K) {
        self.pane_state(pane).pressed.set(true);
        self.focus_tab(pane);
    }
}
