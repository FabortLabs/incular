//! Keyboard and pointer input of a mounted chart.

use super::{View, controller::Highlight};
use incular_core::{
    KeyState, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind,
};
use incular_widgets::{KeyEventResult, Listener, MouseRegion, Widget, internal::RawPointerEvent};
use std::rc::Rc;

/// Flutter `kTouchSlop`: a press that travels farther is not a click.
const SLOP: f32 = 18.0;

/// A pointer that is down on the chart.
#[derive(Clone, Copy)]
pub(super) struct Press {
    pointer: u64,
    at: Offset,
    /// Whether its click hides the values it was made on.
    dismisses: bool,
    /// Whether a touch goes along the chart, and does not scroll the page.
    along: bool,
}

/// Shows a point. Where a click would choose it, the chart marks which one.
fn show(view: &View, highlight: Option<Highlight>) {
    let selects = view.chart.on_select.is_some();
    view.controller
        .set_highlight(highlight.map(|highlight| Highlight {
            picked: highlight.picked || selects,
            ..highlight
        }));
}

/// The ring around the chart is for those who use the keyboard.
fn set_by_key(view: &View, by_key: bool) {
    if view.live.by_key.replace(by_key) != by_key {
        view.live.focused.source().notify();
    }
}

pub(super) fn focus_changed(view: &View, has_focus: bool) {
    *view.live.focused.borrow_mut() = has_focus;
    view.live.focused.source().notify();
    let current = view.controller.current();
    if has_focus {
        let pointed = view.live.pointed.replace(false);
        set_by_key(view, !pointed);
        // Keyboard users need a point to start from.
        if !pointed
            && current.is_none()
            && let Some(plot) = view.current_plot()
        {
            show(view, plot.end(None, false));
        }
    } else if current
        .is_some_and(|highlight| highlight.keyboard && highlight.chart == view.live.id())
    {
        view.controller.set_highlight(None);
    }
}

pub(super) fn key(view: &View, event: &KeyboardEvent) -> KeyEventResult {
    let modifiers = Modifiers::CONTROL | Modifiers::META | Modifiers::ALT | Modifiers::SHIFT;
    if event.state != KeyState::Down || event.modifiers.intersects(modifiers) {
        return KeyEventResult::Ignored;
    }
    set_by_key(view, true);
    let used = match &event.key {
        KeyboardKey::Named(NamedKey::ArrowRight) => step(view, true),
        KeyboardKey::Named(NamedKey::ArrowLeft) => step(view, false),
        KeyboardKey::Named(NamedKey::ArrowDown) => change_series(view, true),
        KeyboardKey::Named(NamedKey::ArrowUp) => change_series(view, false),
        KeyboardKey::Named(NamedKey::PageDown) => page(view, true),
        KeyboardKey::Named(NamedKey::PageUp) => page(view, false),
        KeyboardKey::Named(NamedKey::Home) => end(view, false),
        KeyboardKey::Named(NamedKey::End) => end(view, true),
        KeyboardKey::Named(NamedKey::Escape) if view.controller.current().is_some() => {
            view.controller.set_highlight(None);
            true
        }
        KeyboardKey::Named(NamedKey::Enter) => select(view),
        KeyboardKey::Character(text) if text == " " => select(view),
        _ => false,
    };
    if used {
        KeyEventResult::Handled
    } else {
        KeyEventResult::Ignored
    }
}

/// Goes to the next point, or to the first one.
pub(super) fn step(view: &View, forward: bool) -> bool {
    let Some(plot) = view.current_plot() else {
        return false;
    };
    let next = match view.controller.current() {
        Some(highlight) => plot.step(highlight, forward),
        None => plot.end(None, !forward),
    };
    // At the end of the axis the key does nothing, but it is still the
    // chart's: the page around it should not start to scroll.
    if next.is_some() {
        show(view, next);
    }
    true
}

fn page(view: &View, forward: bool) -> bool {
    let Some(plot) = view.current_plot() else {
        return false;
    };
    let next = match view.controller.current() {
        Some(highlight) => plot.page(highlight, forward),
        None => plot.end(None, !forward),
    };
    if next.is_some() {
        show(view, next);
    }
    true
}

fn end(view: &View, last: bool) -> bool {
    let from = view.controller.current();
    let next = view.current_plot().and_then(|plot| plot.end(from, last));
    if next.is_some() {
        show(view, next);
    }
    next.is_some()
}

fn change_series(view: &View, forward: bool) -> bool {
    let next = view
        .current_plot()
        .zip(view.controller.current())
        .and_then(|(plot, highlight)| {
            let reading = plot.read(highlight, &view.chart.axes)?;
            plot.change_series(&reading, highlight, forward)
        });
    if next.is_some() {
        show(view, next);
    }
    next.is_some()
}

/// Tells the application about the point the user is on.
pub(super) fn select(view: &View) -> bool {
    let Some(callback) = &view.chart.on_select else {
        return false;
    };
    let hit = view
        .current_plot()
        .zip(view.controller.current())
        .and_then(|(plot, highlight)| plot.read(highlight, &view.chart.axes)?.hit());
    if let Some(hit) = &hit {
        callback(hit);
    }
    hit.is_some()
}

fn point_at(view: &View, at: Offset) {
    let highlight = view.current_plot().and_then(|plot| {
        let area = plot.area;
        let inside = (area.origin.x - SLOP..=(area.origin.x + area.size.width) + SLOP)
            .contains(&at.x)
            && (area.origin.y - SLOP..=(area.origin.y + area.size.height) + SLOP).contains(&at.y);
        inside.then(|| plot.highlight_at(at)).flatten()
    });
    show(view, highlight);
}

/// Listens to pointers over the plot.
pub(super) fn pointer(view: &Rc<View>, child: Widget) -> Widget {
    let handler = |handle: fn(&View, &RawPointerEvent)| {
        let view = view.clone();
        move |event: RawPointerEvent| handle(&view, &event)
    };
    let listener = Listener::new(child)
        .on_pointer_hover(handler(|view, event| point_at(view, event.local_position)))
        .on_pointer_down(handler(down))
        .on_pointer_move(handler(moved))
        .on_pointer_up(handler(up))
        .on_pointer_cancel(handler(|view, _| {
            // A scrolling page has taken the touch.
            view.live.press.set(None);
            view.controller.set_highlight(None);
        }));
    MouseRegion::new(listener)
        .on_exit(handler(|view, event| {
            let keyboard = view
                .controller
                .current()
                .is_some_and(|highlight| highlight.keyboard);
            if !keyboard && event.kind != PointerDeviceKind::Touch {
                view.controller.set_highlight(None);
            }
        }))
        .into()
}

fn down(view: &View, event: &RawPointerEvent) {
    if view.live.press.get().is_some()
        || event.kind == PointerDeviceKind::Mouse && event.buttons != PRIMARY_POINTER_BUTTON
    {
        return;
    }
    let before = view.controller.current();
    point_at(view, event.local_position);
    let after = view.controller.current();
    let same = before.is_some() && before.map(|h| h.x) == after.map(|h| h.x);
    view.live.press.set(Some(Press {
        pointer: event.pointer,
        at: event.local_position,
        // The values a touch leaves behind go away with a second one.
        dismisses: same && event.kind == PointerDeviceKind::Touch && view.chart.on_select.is_none(),
        along: event.kind != PointerDeviceKind::Touch,
    }));
    set_by_key(view, false);
    if !*view.live.focused.borrow() {
        view.live.pointed.set(true);
        view.live.focus.request_focus();
    }
}

fn press_of(view: &View, event: &RawPointerEvent) -> Option<Press> {
    view.live
        .press
        .get()
        .filter(|press| press.pointer == event.pointer)
}

fn moved(view: &View, event: &RawPointerEvent) {
    let Some(press) = press_of(view, event) else {
        return;
    };
    let travel = event.local_position - press.at;
    if !press.along && travel.x.hypot(travel.y) > SLOP {
        if travel.y.abs() > travel.x.abs() {
            // The finger scrolls the page.
            view.live.press.set(None);
            view.controller.set_highlight(None);
            return;
        }
        view.live.press.set(Some(Press {
            along: true,
            ..press
        }));
    }
    point_at(view, event.local_position);
}

fn up(view: &View, event: &RawPointerEvent) {
    let Some(press) = press_of(view, event) else {
        return;
    };
    view.live.press.set(None);
    let travel = event.local_position - press.at;
    if travel.x.hypot(travel.y) > SLOP {
        return;
    }
    if press.dismisses {
        view.controller.set_highlight(None);
    } else {
        select(view);
    }
}
