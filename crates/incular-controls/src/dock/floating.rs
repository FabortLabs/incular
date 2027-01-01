//! Panes that float inside the area, where the system has no windows.

use std::{hash::Hash, rc::Rc};

use incular_config::{CrossAxisAlignment, TextDirection};
use incular_core::input::{Code, KeyboardEvent, Modifiers};
use incular_core::{Color, Offset, Rect, Size};
use incular_semantics::Role;
use incular_widgets::{
    Border, BorderRadius, BorderSide, BorderStyle, BoxDecoration, BoxShadow, Container, Expanded,
    Focus, GestureDetector, HitTestBehavior, KeyEventResult, Listener, MouseCursor, MouseRegion,
    Positioned, Radius, Row, Semantics, SizedBox, Stack, Widget,
};

use super::{
    area::Shell,
    controller::Core,
    strip::{self, DragHandle, Glyph},
};
use crate::theme::ControlTheme;

/// How far an arrow key moves a panel.
const KEY_STEP: f32 = 16.;
/// How wide the edges that resize a panel are for a finger.
pub(super) const TOUCH_GRIP: f32 = 24.;
const BORDER: f32 = 1.;

/// A saved place, moved and shrunk to lie inside an area of this size.
pub(super) fn fit(rect: Rect, area: Size, theme: &ControlTheme) -> Rect {
    let header = theme.dock.tab_height + 2. * BORDER;
    let size = Size::new(
        rect.size.width.min(area.width),
        rect.size
            .height
            .min(area.height)
            .max(header.min(area.height)),
    );
    let within = |at: f32, extent: f32, room: f32| at.min(room - extent).max(0.);
    Rect::from_origin_size(
        Offset::new(
            within(rect.origin.x, size.width, area.width),
            within(rect.origin.y, size.height, area.height),
        ),
        size,
    )
}

/// The content's part of a panel.
pub(super) fn body(rect: Rect, theme: &ControlTheme) -> Rect {
    let top = theme.dock.tab_height + BORDER;
    Rect::from_origin_size(
        rect.origin + Offset::new(BORDER, top),
        Size::new(
            (rect.size.width - 2. * BORDER).max(0.),
            (rect.size.height - top - BORDER).max(0.),
        ),
    )
}

pub(super) fn content_corners(theme: &ControlTheme) -> BorderRadius {
    let radius = Radius::circular((theme.dock.panel_radius - BORDER).max(0.));
    BorderRadius::vertical(Radius::ZERO, radius)
}

/// The frame and the header of a panel.
pub(super) fn panel<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    key: &K,
    rect: Rect,
) -> Widget {
    let theme = &shell.theme;
    let area = Rc::downgrade(core);
    let window = move || Some(Offset::ZERO - area.upgrade()?.probe.origin.get()?);
    let header = header(core, shell, key, false, window);
    let moving = drag_rect(core, key, rect, |start, delta, _| {
        Rect::from_origin_size(start.origin + delta, start.size)
    });
    let header = moving(header);
    let radius = theme.dock.panel_radius;
    let frame = BoxDecoration::new()
        .color(theme.colors.surface_variant)
        .border(Border::all(BorderSide::new(
            theme.colors.border_strong,
            BORDER,
            BorderStyle::Solid,
        )))
        .border_radius(BorderRadius::circular(radius))
        .box_shadow([BoxShadow::new(
            Color::rgba(0, 0, 0, 70),
            Offset::new(0., 6.),
            18.,
            0.,
        )]);
    let (weak, front) = (Rc::downgrade(core), key.clone());
    let panel = Listener::new(
        Container::with_child(incular_widgets::Align::new(
            incular_widgets::Alignment::TOP_CENTER,
            Container::with_child(header).height(theme.dock.tab_height),
        ))
        .padding(incular_config::EdgeInsets::all(BORDER))
        .decoration(frame),
    )
    .behavior(HitTestBehavior::Opaque)
    .on_pointer_down(move |_| {
        if let Some(core) = weak.upgrade() {
            core.activate(&front);
        }
    });
    Positioned::from_rect(rect, panel).into()
}

/// The strip above a floating pane: its tab, which drags back into the
/// splits, and a button that returns it.
pub(super) fn header<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    key: &K,
    window: bool,
    origin: impl Fn() -> Option<Offset> + 'static,
) -> Widget {
    let theme = &shell.theme;
    let pane = if window {
        shell.describe(key)
    } else {
        shell
            .pane(key)
            .expect("the shell describes every open pane")
    };
    let state = core.pane_state(key);
    let act = |action: fn(&Rc<Core<K>>, &K)| {
        let (weak, key) = (Rc::downgrade(core), key.clone());
        move || {
            if let Some(core) = weak.upgrade() {
                action(&core, &key);
            }
        }
    };
    let close = act(|core, key| core.request_close(key));
    let dock = act(|core, key| {
        core.dock_back(key);
    });
    let face = strip::focusable_face(theme, &pane, true, &state, close.clone());
    let face = strip::draggable(
        face,
        DragHandle {
            core: Rc::downgrade(core),
            key: key.clone(),
            can_float: false,
        },
        origin,
    );
    // The arrow keys then move the panel.
    let focus = act(|core, key| core.press_tab(key));
    let face = GestureDetector::new(face)
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap(focus.clone());
    let (weak, name) = (Rc::downgrade(core), key.clone());
    let closable = pane.closable;
    let keys = Focus::new(face)
        .can_request_focus(false)
        .include_semantics(false)
        .on_key_event(move |_, event| match weak.upgrade() {
            Some(core) => header_key(&core, &name, closable, window, &event),
            None => KeyEventResult::Ignored,
        });
    let mut tab = Semantics::new(keys)
        .role(Role::Tab)
        .container(true)
        .exclude_semantics(true)
        .label(pane.title.to_string())
        .selected(true)
        .focused(state.tab_focus.has_primary_focus())
        .on_focus(focus);
    if closable {
        tab = tab.on_dismiss(close);
    }
    Row::new([
        tab.into(),
        Expanded::new(SizedBox::expand()).into(),
        strip::icon_button(theme, Glyph::DockBack, format!("Dock {}", pane.title), dock),
        SizedBox::from_size(Size::new(4., 0.)).into(),
    ])
    .text_direction(TextDirection::Ltr)
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .into()
}

fn header_key<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    pane: &K,
    closable: bool,
    window: bool,
    event: &KeyboardEvent,
) -> KeyEventResult {
    if !event.state.is_down() {
        return KeyEventResult::Ignored;
    }
    if event.modifiers == Modifiers::CONTROL | Modifiers::SHIFT && event.code == Code::Enter {
        core.dock_back(pane);
        return KeyEventResult::Handled;
    }
    let resize = event.modifiers == Modifiers::SHIFT;
    if !resize && !event.modifiers.is_empty() {
        return KeyEventResult::Ignored;
    }
    let delta = match event.code {
        Code::Escape if !resize && core.drag.borrow().is_some() => {
            super::drag::cancel(core);
            return KeyEventResult::Handled;
        }
        Code::Delete if !resize && closable => {
            core.request_close(pane);
            return KeyEventResult::Handled;
        }
        Code::ArrowLeft => Offset::new(-KEY_STEP, 0.),
        Code::ArrowRight => Offset::new(KEY_STEP, 0.),
        Code::ArrowUp => Offset::new(0., -KEY_STEP),
        Code::ArrowDown => Offset::new(0., KEY_STEP),
        _ => return KeyEventResult::Ignored,
    };
    // The window system moves windows with keys of its own.
    if window {
        return KeyEventResult::Ignored;
    }
    let area = core.geometry.borrow().size;
    let rect = core.read(|layout| {
        let mut floating = layout.floating().iter();
        floating
            .find(|entry| &entry.pane == pane)
            .map(|entry| entry.rect)
    });
    let shell = core.shell.borrow().clone();
    if let (Some(rect), Some(shell)) = (rect, shell) {
        let shown = fit(rect, area, &shell.theme);
        let changed = if resize {
            let pull = (i8::from(delta.x != 0.), i8::from(delta.y != 0.));
            resized(shown, delta, pull, smallest(&shell, pane), area)
        } else {
            let moved = Rect::from_origin_size(shown.origin + delta, shown.size);
            fit(moved, area, &shell.theme)
        };
        core.move_float(pane, changed);
        core.settle();
    }
    KeyEventResult::Handled
}

/// The edges and corners that resize a panel.
pub(super) fn grips<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    key: &K,
    rect: Rect,
) -> Widget {
    let minimum = smallest(shell, key);
    let size = shell.grip;
    // Which way each edge pulls: -1 for the left or top one, 1 for the right
    // or bottom one, 0 for neither.
    let grip = |x: i8, y: i8, cursor: MouseCursor| -> Widget {
        let resize = drag_rect(core, key, rect, move |start, delta, area| {
            resized(start, delta, (x, y), minimum, area)
        });
        let handle = resize(MouseRegion::new(SizedBox::expand()).cursor(cursor).into());
        let along = |pull: i8, origin: f32, extent: f32| match pull {
            -1 => (origin - size / 2., size),
            1 => (origin + extent - size / 2., size),
            _ => (origin + size, (extent - 2. * size).max(0.)),
        };
        let (left, width) = along(x, rect.origin.x, rect.size.width);
        let (top, height) = along(y, rect.origin.y, rect.size.height);
        Positioned::from_rect(
            Rect::from_origin_size(Offset::new(left, top), Size::new(width, height)),
            handle,
        )
        .into()
    };
    Positioned::fill(Stack::new([
        grip(-1, 0, MouseCursor::ResizeHorizontal),
        grip(1, 0, MouseCursor::ResizeHorizontal),
        grip(0, 1, MouseCursor::ResizeVertical),
        grip(-1, 1, MouseCursor::ResizeUpRightDownLeft),
        grip(1, 1, MouseCursor::ResizeUpLeftDownRight),
    ]))
    .into()
}

/// The smallest a panel can get.
fn smallest<K: Clone + Eq + Hash + 'static>(shell: &Shell<K>, key: &K) -> Size {
    let content = shell.minimum(key);
    Size::new(
        content.width.max(120.),
        content.height + shell.theme.dock.tab_height + 2. * BORDER,
    )
}

fn resized(start: Rect, delta: Offset, pull: (i8, i8), minimum: Size, area: Size) -> Rect {
    let axis = |pull: i8, origin: f32, extent: f32, delta: f32, minimum: f32, room: f32| {
        let end = origin + extent;
        match pull {
            -1 => {
                let start = (origin + delta).min(end - minimum).max(0.);
                (start, end - start)
            }
            1 => (origin, (extent + delta).min(room - origin).max(minimum)),
            _ => (origin, extent),
        }
    };
    let (x, width) = axis(
        pull.0,
        start.origin.x,
        start.size.width,
        delta.x,
        minimum.width,
        area.width,
    );
    let (y, height) = axis(
        pull.1,
        start.origin.y,
        start.size.height,
        delta.y,
        minimum.height,
        area.height,
    );
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

/// Makes a widget change the panel's rectangle while it is dragged.
fn drag_rect<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    key: &K,
    rect: Rect,
    change: impl Fn(Rect, Offset, Size) -> Rect + 'static,
) -> impl FnOnce(Widget) -> Widget {
    let (weak, key) = (Rc::downgrade(core), key.clone());
    move |child| {
        let (grabbed, grab) = (weak.clone(), key.clone());
        let ended = weak.clone();
        let settle = move || {
            if let Some(core) = ended.upgrade() {
                core.settle();
            }
        };
        GestureDetector::new(child)
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true)
            .on_pan_down(move |details| {
                if let Some(core) = grabbed.upgrade() {
                    let start = Some((rect, details.global_position));
                    core.pane_state(&grab).grabbed.set(start);
                }
            })
            .on_pan_end(move |_| settle())
            .on_pan_update(move |details| {
                let Some(core) = weak.upgrade() else { return };
                if let Some((start, from)) = core.pane_state(&key).grabbed.get() {
                    let area = core.geometry.borrow().size;
                    let delta = details.global_position - from;
                    core.move_float(&key, change(start, delta, area));
                }
            })
            .into()
    }
}
