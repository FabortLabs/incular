//! Dragging a tab to a new place.

use std::{hash::Hash, rc::Rc};

use incular_core::{Offset, Rect, Size};
use incular_widgets::{
    Builder, Container, IgnorePointer, Opacity, Positioned, SizedBox, Stack, Widget,
};

use super::{area::Shell, controller::Core, geometry::GroupBox, layout::DropZone, strip};

/// How far outside the area a tab has to go to tear off, so that a pointer
/// that slips over the edge does not.
const TEAR: f32 = 12.;

/// Where a drag starts, in its window and in the area.
#[derive(Clone, Copy)]
pub(super) struct Start {
    pub global: Offset,
    pub at: Offset,
}

pub(super) struct Drag<K> {
    pub pane: K,
    /// The tab may move or rebuild while the drag runs, so the place in the
    /// area is the start plus how far the pointer went.
    start: Start,
    /// The pointer in area coordinates.
    at: Offset,
    can_float: bool,
    target: Option<(DropZone<K>, Rect)>,
}

pub(super) fn begin<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    pane: &K,
    start: Start,
    can_float: bool,
) {
    // The keyboard goes with the tab, so that Escape reaches the drag.
    let state = core.pane_state(pane);
    state.pressed.set(true);
    state.tab_focus.request_focus();
    core.drag.replace(Some(Drag {
        pane: pane.clone(),
        at: start.at,
        start,
        can_float,
        target: None,
    }));
    follow(core, start.global);
}

/// Moves the drag to a position in the window it started in.
pub(super) fn follow<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>, global: Offset) {
    if let Some(drag) = core.drag.borrow_mut().as_mut() {
        let at = drag.start.at + (global - drag.start.global);
        drag.at = at;
        drag.target = target(core, &drag.pane, at, drag.can_float);
    }
    core.drag_changed.notify();
}

/// The zone under the pointer and its highlight. Outside the area it is a
/// window.
fn target<K: Clone + Eq + Hash + 'static>(
    core: &Core<K>,
    pane: &K,
    at: Offset,
    can_float: bool,
) -> Option<(DropZone<K>, Rect)> {
    let geometry = core.geometry.borrow();
    let tab_at = |group: &GroupBox<K>, x: f32| {
        let (slot, edge) = core.strip(&group.path).slot_at(x);
        // The model counts without the tab that moves.
        let own = group.panes.iter().position(|open| open == pane);
        let index = slot - usize::from(own.is_some_and(|own| own < slot));
        (index, edge)
    };
    if let Some((zone, mark)) = geometry.zone_at(at, tab_at) {
        // A pane that is alone in its group has nothing to split from.
        let alone = geometry
            .group_of(pane)
            .filter(|group| group.panes.len() == 1);
        return Some(match (&zone, alone) {
            (DropZone::Beside(beside, _), Some(group)) if beside == pane => {
                (DropZone::Tab(pane.clone()), group.body)
            }
            _ => (zone, mark),
        });
    }
    let Size { width, height } = geometry.size;
    let away = at.x < -TEAR || at.y < -TEAR || at.x > width + TEAR || at.y > height + TEAR;
    if !can_float || !away {
        return None;
    }
    let docked = geometry.group_of(pane).map(GroupBox::rect);
    let size = core.float_size(docked.map(|rect| rect.size));
    let rect = Rect::from_origin_size(at - Offset::new(48., 16.), size);
    Some((DropZone::Float(rect), rect))
}

pub(super) fn finish<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>) {
    let Some(drag) = core.drag.take() else { return };
    core.drag_changed.notify();
    // The pane itself may have closed since the drag began, and docking it
    // would open it again.
    if let Some((zone, _)) = drag.target
        && core.read(|layout| layout.contains(&drag.pane))
    {
        // The pane it goes beside may have closed too; then the drag does
        // nothing.
        let _ = core.dock(drag.pane, zone);
    }
}

pub(super) fn cancel<K: Clone + Eq + Hash + 'static>(core: &Rc<Core<K>>) {
    if core.drag.take().is_some() {
        core.drag_changed.notify();
    }
}

/// The highlighted zone and the tab at the pointer.
pub(super) fn overlay<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
) -> Widget {
    let (core, shell) = (core.clone(), shell.clone());
    Builder::new(move |_| {
        core.drag_changed.track();
        let drag = core.drag.borrow();
        let Some(drag) = drag.as_ref() else {
            return SizedBox::shrink().into();
        };
        let colors = &shell.theme.colors;
        let mut children: Vec<Widget> = Vec::with_capacity(2);
        match &drag.target {
            Some((DropZone::Float(_), _)) | None => {}
            Some((DropZone::TabAt(..), mark)) => {
                let line = Container::empty().color(colors.accent);
                children.push(Positioned::from_rect(*mark, line).into());
            }
            Some((_, zone)) => {
                let highlight = Container::empty()
                    .color(colors.selection)
                    .border(incular_rendering::Border::new(2., colors.accent));
                children.push(Positioned::from_rect(*zone, highlight).into());
            }
        }
        if let Some(pane) = shell.pane(&drag.pane) {
            let ghost = Container::with_child(strip::face(&shell.theme, &pane, true, false, || {}))
                .height(shell.theme.dock.tab_height)
                .border(incular_rendering::Border::new(1., colors.border_strong));
            children.push(
                Positioned::new(IgnorePointer::new(Opacity::new(0.9, ghost)))
                    .left(drag.at.x + 10.)
                    .top(drag.at.y + 8.)
                    .into(),
            );
        }
        Stack::new(children).into()
    })
    .into()
}
