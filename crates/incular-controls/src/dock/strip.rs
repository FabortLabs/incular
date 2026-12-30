//! The tabs of one group.

use std::{
    cell::{Cell, RefCell},
    hash::Hash,
    rc::Rc,
};

use incular_config::{Constraints, CrossAxisAlignment, EdgeInsets, MainAxisSize, StackFit};
use incular_core::{Color, Offset, Size};
use incular_rendering::Stroke;
use incular_semantics::Role;
use incular_widgets::{
    ClipRect, Container, Expanded, Focus, FocusableActionDetector, GestureDetector,
    HitTestBehavior, IconTheme, IconThemeData, IgnorePointer, Listener,
    MultiChildRenderObjectWidget, Padding, PointerDeviceKind, Positioned, RenderBox,
    RenderBoxChildren, RenderObjectUpdate, RenderObjectWidget, Row, Semantics, SizedBox, Stack,
    StatefulBuilder, Text, TextOverflow, Widget,
};

use super::{
    area::{FloatMode, Pane, Shell, tab_key},
    controller::{Core, PaneState},
    drag,
    geometry::GroupBox,
};
use crate::{icons::ControlIcon, theme::ControlTheme};

/// The longest title before it ends in dots.
const MAX_TITLE: f32 = 220.;

/// What a strip remembers between builds. Its layout writes the tab places,
/// and hit tests of a drag read them.
#[derive(Default)]
pub(super) struct StripState {
    /// The right edge of every tab, before scrolling.
    ends: RefCell<Vec<f32>>,
    scroll: Cell<f32>,
    width: Cell<f32>,
    /// The tab that was last scrolled into view, and how many there were.
    revealed: Cell<Option<(u64, usize)>>,
    changed: incular_core::reactivity::DependencySource,
}

impl StripState {
    /// The index a tab dropped at `x` gets, and where that is.
    pub fn slot_at(&self, x: f32) -> (usize, f32) {
        let ends = self.ends.borrow();
        let x = x + self.scroll.get();
        let mut start = 0.;
        for (index, &end) in ends.iter().enumerate() {
            if x < (start + end) / 2. {
                return (index, start - self.scroll.get());
            }
            start = end;
        }
        (ends.len(), start - self.scroll.get())
    }

    fn overflow(&self) -> f32 {
        let total = self.ends.borrow().last().copied().unwrap_or(0.);
        (total - self.width.get()).max(0.)
    }

    /// Scrolls the tabs. Returns whether they moved.
    fn scroll_by(&self, delta: f32) -> bool {
        let to = (self.scroll.get() + delta).clamp(0., self.overflow());
        let moved = to != self.scroll.replace(to);
        if moved {
            self.changed.notify();
        }
        moved
    }
}

/// Lays the tabs out one after another, shifted by the scroll offset, and
/// brings a newly active one into view.
struct StripLayout {
    state: Rc<StripState>,
    active: usize,
    active_id: u64,
}

struct StripBox {
    state: Rc<StripState>,
    active: usize,
    active_id: u64,
}

impl RenderObjectWidget for StripLayout {
    type RenderObject = StripBox;

    fn create_render_object(&self) -> StripBox {
        StripBox {
            state: self.state.clone(),
            active: self.active,
            active_id: self.active_id,
        }
    }

    fn update_render_object(&self, render: &mut StripBox) -> RenderObjectUpdate {
        *render = self.create_render_object();
        RenderObjectUpdate::Layout
    }
}

impl RenderBox for StripBox {
    fn perform_layout(
        &mut self,
        constraints: Constraints,
        children: &mut RenderBoxChildren<'_>,
    ) -> Size {
        let size = constraints.biggest();
        let state = &self.state;
        let tab = Constraints::new(0., f32::INFINITY, size.height, size.height);
        let mut ends = state.ends.borrow_mut();
        ends.clear();
        let mut end = 0.;
        for index in 0..children.len() {
            end += children.layout_child(index, tab).width;
            ends.push(end);
        }
        state.width.set(size.width);
        let mut scroll = state.scroll.get();
        let reveal = Some((self.active_id, children.len()));
        if state.revealed.replace(reveal) != reveal
            && let Some(&end) = ends.get(self.active)
        {
            let start = self.active.checked_sub(1).map_or(0., |index| ends[index]);
            // The start wins when the tab is wider than the strip.
            scroll = scroll.max(end - size.width).min(start);
        }
        let scroll = scroll.clamp(0., (end - size.width).max(0.));
        state.scroll.set(scroll);
        let mut start = 0.;
        for (index, &end) in ends.iter().enumerate() {
            children.position_child(index, Offset::new(start - scroll, 0.));
            start = end;
        }
        size
    }
}

/// Pointers that drag a tab at once. A finger scrolls the strip instead and
/// has to press for a moment first.
const PRECISE: [PointerDeviceKind; 4] = [
    PointerDeviceKind::Mouse,
    PointerDeviceKind::Trackpad,
    PointerDeviceKind::Stylus,
    PointerDeviceKind::InvertedStylus,
];

pub(super) fn build<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    group: &GroupBox<K>,
) -> Widget {
    let state = core.strip(&group.path);
    let mut tabs = Vec::with_capacity(group.panes.len());
    for (index, key) in group.panes.iter().enumerate() {
        tabs.push(tab(core, shell, group, &state, key, index));
    }
    let (layout_state, active) = (state.clone(), group.active);
    let active_id = core.pane_state(group.active_pane()).id;
    let tabs: Rc<[Widget]> = tabs.into();
    let row = incular_widgets::Builder::new(move |_| {
        layout_state.changed.track();
        MultiChildRenderObjectWidget::new(
            StripLayout {
                state: layout_state.clone(),
                active,
                active_id,
            },
            tabs.iter().cloned(),
        )
        .into()
    });
    let (wheel, finger) = (state.clone(), state);
    let scrolling = GestureDetector::new(Listener::new(ClipRect::new(row)).on_pointer_signal(
        move |event| {
            let Offset { x, y } = event.local_scroll_delta;
            wheel.scroll_by(if x.abs() > y.abs() { x } else { y });
        },
    ))
    .supported_devices([PointerDeviceKind::Touch])
    .exclude_from_semantics(true)
    .on_horizontal_drag_update(move |details| {
        finger.scroll_by(-details.delta.x);
    });

    let mut row: Vec<Widget> = vec![Expanded::new(scrolling).into()];
    let active = shell
        .pane(group.active_pane())
        .expect("the shell describes every open pane");
    if active.floatable && shell.float != FloatMode::Never {
        let (weak, key) = (Rc::downgrade(core), group.active_pane().clone());
        row.push(icon_button(
            &shell.theme,
            Glyph::PopOut,
            format!("Float {}", active.title),
            move || {
                if let Some(core) = weak.upgrade() {
                    core.float(key.clone(), None);
                }
            },
        ));
    }
    let strip =
        Container::with_child(Row::new(row).cross_axis_alignment(CrossAxisAlignment::Stretch))
            .color(shell.theme.colors.surface_variant);
    Semantics::new(strip)
        .role(Role::TabList)
        .container(true)
        .explicit_child_nodes(true)
        .into()
}

fn tab<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    group: &GroupBox<K>,
    strip: &Rc<StripState>,
    key: &K,
    index: usize,
) -> Widget {
    let pane = shell
        .pane(key)
        .expect("the shell describes every open pane");
    let active = index == group.active;
    let state = core.pane_state(key);
    let can_float = pane.floatable && shell.float == FloatMode::Windows;

    let select = {
        let (weak, key) = (Rc::downgrade(core), key.clone());
        move || {
            if let Some(core) = weak.upgrade() {
                core.press_tab(&key);
            }
        }
    };
    let close = {
        let (weak, key) = (Rc::downgrade(core), key.clone());
        move || {
            if let Some(core) = weak.upgrade() {
                core.request_close(&key);
            }
        }
    };

    // Where the tab is in the area, so that its own coordinates tell the
    // area's.
    let origin = {
        let (strip, group) = (strip.clone(), group.strip.origin);
        move || {
            let start = index
                .checked_sub(1)
                .and_then(|before| strip.ends.borrow().get(before).copied())
                .unwrap_or(0.);
            Some(group + Offset::new(start - strip.scroll.get(), 0.))
        }
    };
    let look = focusable_face(&shell.theme, &pane, active, &state, close.clone());
    let handle = DragHandle {
        core: Rc::downgrade(core),
        key: key.clone(),
        can_float,
    };
    let mut taps = GestureDetector::new(draggable(look, handle, origin))
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap(select.clone());
    if pane.closable {
        let close = close.clone();
        taps = taps.on_tertiary_tap_up(move |_| close());
    }
    let (weak, name) = (Rc::downgrade(core), key.clone());
    let keys = Focus::new(taps)
        .can_request_focus(false)
        .include_semantics(false)
        .on_key_event(move |_, event| match weak.upgrade() {
            Some(core) => tab_key(&core, &name, &event),
            None => incular_widgets::KeyEventResult::Ignored,
        });
    let mut semantics = Semantics::new(keys)
        .role(Role::Tab)
        .container(true)
        .exclude_semantics(true)
        .label(pane.title.to_string())
        .selected(active)
        .focused(state.tab_focus.has_primary_focus())
        .on_focus(select.clone())
        .on_tap(select);
    if pane.closable {
        semantics = semantics.on_dismiss(close);
    }
    Widget::from(semantics).with_key(state.id)
}

/// Starts a drag of a pane from a widget that shows its tab.
#[derive(Clone)]
pub(super) struct DragHandle<K> {
    pub core: std::rc::Weak<Core<K>>,
    pub key: K,
    /// Whether leaving the area tears the pane off.
    pub can_float: bool,
}

/// Lets a tab be dragged. `origin` tells the tab's place in the area when the
/// drag starts, or `None` if that is not known.
pub(super) fn draggable<K: Clone + Eq + Hash + 'static>(
    child: impl Into<Widget>,
    handle: DragHandle<K>,
    origin: impl Fn() -> Option<Offset> + 'static,
) -> Widget {
    let origin = Rc::new(origin);
    let begin = {
        let handle = handle.clone();
        move |global: Offset, local: Offset| {
            if let (Some(core), Some(origin)) = (handle.core.upgrade(), origin()) {
                let from = drag::Start {
                    global,
                    at: origin + local,
                };
                drag::begin(&core, &handle.key, from, handle.can_float);
            }
        }
    };
    let follow = {
        let handle = handle.clone();
        move |global: Offset| {
            if let Some(core) = handle.core.upgrade() {
                drag::follow(&core, global);
            }
        }
    };
    let finish = {
        let handle = handle.clone();
        move || {
            if let Some(core) = handle.core.upgrade() {
                drag::finish(&core);
            }
        }
    };
    let cancel = move || {
        if let Some(core) = handle.core.upgrade() {
            drag::cancel(&core);
        }
    };
    let mouse = GestureDetector::new(child)
        .supported_devices(PRECISE)
        .exclude_from_semantics(true)
        .on_pan_start({
            let begin = begin.clone();
            move |details| begin(details.global_position, details.local_position)
        })
        .on_pan_update({
            let follow = follow.clone();
            move |details| follow(details.global_position)
        })
        .on_pan_end({
            let finish = finish.clone();
            move |_| finish()
        })
        .on_pan_cancel(cancel.clone());
    GestureDetector::new(mouse)
        .supported_devices([PointerDeviceKind::Touch])
        .exclude_from_semantics(true)
        .on_long_press_start(move |details| begin(details.global_position, details.local_position))
        .on_long_press_move_update(move |details| follow(details.global_position))
        .on_long_press_end(move |_| finish())
        .on_long_press_cancel(cancel)
        .into()
}

/// A tab that takes the focus and shows when it has it.
pub(super) fn focusable_face(
    theme: &Rc<ControlTheme>,
    pane: &Pane,
    active: bool,
    state: &Rc<PaneState>,
    close: impl Fn() + Clone + 'static,
) -> Widget {
    let (theme, pane, state) = (theme.clone(), pane.clone(), state.clone());
    StatefulBuilder::new(move |_, setter| {
        let mut look = vec![face(
            &theme,
            &pane,
            active,
            state.hovered.get(),
            close.clone(),
        )];
        if state.focused.get() && !state.pressed.get() {
            let ring = incular_rendering::Border::new(
                theme.metrics.focus_ring_width,
                theme.colors.focus_ring,
            );
            let ring = IgnorePointer::new(Container::empty().border(ring));
            look.push(Positioned::fill(ring).into());
        }
        let set = |cell: fn(&PaneState) -> &Cell<bool>| {
            let (state, setter) = (state.clone(), setter.clone());
            move |on: bool| {
                cell(&state).set(on);
                setter.set_state(|| {});
            }
        };
        FocusableActionDetector::new(Stack::new(look).fit(StackFit::Passthrough))
            .focus_node(state.tab_focus.clone())
            .skip_traversal(!active)
            .include_focus_semantics(false)
            .on_focus_change({
                let state = state.clone();
                move |focused| {
                    if !focused {
                        state.pressed.set(false);
                    }
                }
            })
            .on_show_focus_highlight(set(|state| &state.focused))
            .on_show_hover_highlight(set(|state| &state.hovered))
            .into()
    })
    .into()
}

/// How a tab looks.
pub(super) fn face(
    theme: &Rc<ControlTheme>,
    pane: &Pane,
    active: bool,
    hovered: bool,
    close: impl Fn() + 'static,
) -> Widget {
    let colors = &theme.colors;
    let foreground = if active {
        colors.foreground
    } else {
        colors.foreground_muted
    };
    let mut row: Vec<Widget> = Vec::with_capacity(5);
    if let Some(icon) = &pane.icon {
        row.push(
            IconTheme::from_data(
                IconThemeData::new().size(16.).color(foreground),
                SizedBox::from_size(Size::new(16., 16.)).child(icon.clone()),
            )
            .into(),
        );
        row.push(SizedBox::from_size(Size::new(6., 0.)).into());
    }
    row.push(
        incular_widgets::ConstrainedBox::new(
            Constraints::new(0., MAX_TITLE, 0., f32::INFINITY),
            Text::new(pane.title.to_string())
                .style(theme.typography.body.clone().color(foreground))
                .max_lines(Some(1))
                .overflow(TextOverflow::Ellipsis),
        )
        .into(),
    );
    if pane.closable {
        row.push(SizedBox::from_size(Size::new(4., 0.)).into());
        // It keeps its room while hidden, so tabs do not move under the
        // pointer.
        row.push(if active || hovered {
            icon_button(theme, Glyph::Close, format!("Close {}", pane.title), close)
        } else {
            SizedBox::from_size(Size::new(BUTTON, 0.)).into()
        });
    }
    let end = if pane.closable {
        6.
    } else {
        theme.dock.tab_padding
    };
    let content = Padding::new(
        EdgeInsets::only(theme.dock.tab_padding, 0., end, 0.),
        Row::new(row)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Center),
    );
    let background = if active {
        colors.surface
    } else if hovered {
        colors.surface_active
    } else {
        Color::TRANSPARENT
    };
    let mark = Container::empty()
        .height(theme.dock.indicator_height)
        .color(if active {
            colors.accent
        } else {
            Color::TRANSPARENT
        });
    Stack::new([
        Widget::from(Container::with_child(content).color(background)),
        Positioned::new(mark).left(0.).right(0.).top(0.).into(),
    ])
    .fit(StackFit::Passthrough)
    .into()
}

/// The side of a small button in a strip.
pub(super) const BUTTON: f32 = 20.;

#[derive(Clone, Copy)]
pub(super) enum Glyph {
    Close,
    PopOut,
    DockBack,
}

impl Glyph {
    fn widget(self, color: Color) -> Widget {
        if let Self::Close = self {
            return ControlIcon::Close.widget(13., color);
        }
        // A frame with an arrow out of it, or into it.
        let mut path = incular_rendering::PathBuilder::default();
        path.move_to(Offset::new(5.5, 2.))
            .line_to(Offset::new(2., 2.))
            .line_to(Offset::new(2., 11.))
            .line_to(Offset::new(11., 11.))
            .line_to(Offset::new(11., 7.5))
            .move_to(Offset::new(11.2, 1.8))
            .line_to(Offset::new(6., 7.));
        if let Self::PopOut = self {
            path.move_to(Offset::new(7.5, 1.8))
                .line_to(Offset::new(11.2, 1.8))
                .line_to(Offset::new(11.2, 5.5));
        } else {
            path.move_to(Offset::new(6., 3.6))
                .line_to(Offset::new(6., 7.))
                .line_to(Offset::new(9.4, 7.));
        }
        let mut canvas = incular_rendering::Canvas::default();
        canvas.stroke_path(
            std::sync::Arc::new(path.build()),
            color,
            Stroke {
                width: 1.3,
                ..Stroke::default()
            },
        );
        incular_widgets::CustomPaint::new(Size::new(13., 13.), canvas.finish()).into()
    }
}

/// A small button with only a glyph.
pub(super) fn icon_button(
    theme: &Rc<ControlTheme>,
    glyph: Glyph,
    label: String,
    on_press: impl Fn() + 'static,
) -> Widget {
    let (theme, on_press) = (theme.clone(), Rc::new(on_press));
    let activate = on_press.clone();
    let button = StatefulBuilder::new({
        let hovered = Rc::new(Cell::new(false));
        move |_, setter| {
            let hover = {
                let hovered = hovered.clone();
                move |on: bool| {
                    setter.set_state(|| hovered.set(on));
                }
            };
            let (enter, exit) = (hover.clone(), hover);
            let (color, background) = if hovered.get() {
                (theme.colors.foreground, theme.colors.hover_overlay)
            } else {
                (theme.colors.foreground_muted, Color::TRANSPARENT)
            };
            let press = on_press.clone();
            GestureDetector::new(
                incular_widgets::MouseRegion::new(
                    Container::with_child(incular_widgets::Center::new(glyph.widget(color)))
                        .width(BUTTON)
                        .height(BUTTON)
                        .radius(4.)
                        .color(background),
                )
                .on_enter(move |_| enter(true))
                .on_exit(move |_| exit(false)),
            )
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true)
            .on_tap(move || press())
            .into()
        }
    });
    let button = Semantics::new(button)
        .button(true)
        .label(label)
        .on_tap(move || activate());
    Padding::new(
        EdgeInsets::symmetric(2., 0.),
        incular_widgets::Center::new(button).width_factor(1.),
    )
    .into()
}
