//! The lines between parts, which resize them.

use std::{
    cell::{Cell, RefCell},
    hash::Hash,
    rc::Rc,
};

use incular_config::Axis;
use incular_core::input::{Code, KeyboardEvent};
use incular_core::{Color, Offset, Rect, Size};
use incular_semantics::Role;
use incular_widgets::{
    Center, Container, Focus, FocusNode, FocusableActionDetector, GestureDetector, HitTestBehavior,
    KeyEventResult, MouseCursor, Positioned, Semantics, SizedBox, StatefulBuilder, Widget,
};

use super::{area::Shell, controller::Core, geometry::Divider};

/// How far an arrow key moves a divider.
const KEY_STEP: f32 = 16.;

/// The path of a split, and the index of one of its dividers.
pub(super) type GripKey = (Vec<usize>, usize);

/// Works out the extents of a split's parts after one of its dividers moved.
type Moved<'a> = &'a dyn Fn(&Divider) -> Vec<f32>;

/// What a divider remembers while the layout around it rebuilds.
#[derive(Default)]
pub(super) struct GripState {
    focus: FocusNode,
    hovered: Cell<bool>,
    focused: Cell<bool>,
    /// The divider and the pointer when the drag started. Measuring from
    /// there keeps the line under the pointer after it hits a minimum.
    drag: RefCell<Option<(Divider, Offset)>>,
}

pub(super) fn build<K: Clone + Eq + Hash + 'static>(
    core: &Rc<Core<K>>,
    shell: &Rc<Shell<K>>,
    divider: &Divider,
) -> Widget {
    let (axis, line) = (divider.axis, divider.rect);
    let target = shell
        .theme
        .dock
        .divider_target
        .max(shell.theme.dock.divider);
    let rect = match axis {
        Axis::Horizontal => Rect::from_origin_size(
            Offset::new(
                line.origin.x + (line.size.width - target) / 2.,
                line.origin.y,
            ),
            Size::new(target, line.size.height),
        ),
        Axis::Vertical => Rect::from_origin_size(
            Offset::new(
                line.origin.x,
                line.origin.y + (line.size.height - target) / 2.,
            ),
            Size::new(line.size.width, target),
        ),
    };

    // Moves the divider as it is now, which a key or an assistive tool does.
    let nudge = {
        let (weak, split, index) = (Rc::downgrade(core), divider.split.clone(), divider.index);
        move |to: Moved<'_>| {
            let Some(core) = weak.upgrade() else { return };
            let extents = core
                .geometry
                .borrow()
                .dividers
                .iter()
                .find(|now| now.split == split && now.index == index)
                .map(to);
            if let Some(extents) = extents {
                core.resize_split(&split, &extents);
                core.settle();
            }
        }
    };

    let theme = shell.theme.clone();
    let weak = Rc::downgrade(core);
    let even = nudge.clone();
    let state = core.grip(&divider.split, divider.index);
    let node = state.focus.clone();
    let (split, index) = (divider.split.clone(), divider.index);
    let grip = StatefulBuilder::new(move |_, setter| {
        let lit = state.hovered.get() || state.focused.get() || state.drag.borrow().is_some();
        let (thick, color) = if lit {
            (3., theme.colors.accent)
        } else {
            (0., Color::TRANSPARENT)
        };
        let bar = Container::empty().color(color);
        let bar = match axis {
            Axis::Horizontal => bar.width(thick).height(f32::INFINITY),
            Axis::Vertical => bar.height(thick).width(f32::INFINITY),
        };
        let set = |cell: fn(&GripState) -> &Cell<bool>| {
            let (state, setter) = (state.clone(), setter.clone());
            move |on: bool| {
                cell(&state).set(on);
                setter.set_state(|| {});
            }
        };
        let detector = FocusableActionDetector::new(SizedBox::expand().child(Center::new(bar)))
            .focus_node(state.focus.clone())
            .include_focus_semantics(false)
            .mouse_cursor(match axis {
                Axis::Horizontal => MouseCursor::ResizeColumn,
                Axis::Vertical => MouseCursor::ResizeRow,
            })
            .on_show_hover_highlight(set(|state| &state.hovered))
            .on_show_focus_highlight(set(|state| &state.focused));
        let begin = {
            let (state, weak, split) = (state.clone(), weak.clone(), split.clone());
            move |at: Offset| {
                let now = weak.upgrade().and_then(|core| {
                    let geometry = core.geometry.borrow();
                    let mut dividers = geometry.dividers.iter();
                    dividers
                        .find(|now| now.split == split && now.index == index)
                        .cloned()
                });
                state.drag.replace(now.map(|divider| (divider, at)));
            }
        };
        let follow = {
            let (state, weak) = (state.clone(), weak.clone());
            move |at: Offset| {
                let from = state.drag.borrow().clone();
                if let (Some((from, start)), Some(core)) = (from, weak.upgrade()) {
                    let delta = match axis {
                        Axis::Horizontal => at.x - start.x,
                        Axis::Vertical => at.y - start.y,
                    };
                    core.resize_split(&from.split, &from.moved(delta));
                }
            }
        };
        let finish = {
            let (state, setter, weak) = (state.clone(), setter.clone(), weak.clone());
            move || {
                if state.drag.take().is_some()
                    && let Some(core) = weak.upgrade()
                {
                    core.settle();
                }
                setter.set_state(|| {});
            }
        };
        let even = even.clone();
        GestureDetector::new(detector)
            .behavior(HitTestBehavior::Opaque)
            .exclude_from_semantics(true)
            .on_pan_down(move |details| begin(details.global_position))
            .on_pan_update(move |details| follow(details.global_position))
            .on_pan_end({
                let finish = finish.clone();
                move |_| finish()
            })
            .on_pan_cancel(finish)
            .on_double_tap(move || even(&Divider::evened))
            .into()
    });

    let keys = {
        let nudge = nudge.clone();
        Focus::new(grip)
            .can_request_focus(false)
            .include_semantics(false)
            .on_key_event(move |_, event| key(axis, &event, &nudge))
    };
    let (more, less) = (nudge.clone(), nudge);
    let position = f64::from((divider.position() * 100.).round());
    Positioned::from_rect(
        rect,
        Semantics::new(keys)
            .role(Role::Slider)
            .container(true)
            .label(match axis {
                Axis::Horizontal => "Resize the panes left and right of here",
                Axis::Vertical => "Resize the panes above and below here",
            })
            .value(format!("{position}%"))
            .numeric_value(position)
            .numeric_range(0., 100.)
            .focused(node.has_primary_focus())
            .on_focus(move || node.request_focus())
            .on_increase(move || more(&|divider| divider.moved(KEY_STEP)))
            .on_decrease(move || less(&|divider| divider.moved(-KEY_STEP))),
    )
    .into()
}

fn key(axis: Axis, event: &KeyboardEvent, nudge: &dyn Fn(Moved<'_>)) -> KeyEventResult {
    if !event.state.is_down() || !event.modifiers.is_empty() {
        return KeyEventResult::Ignored;
    }
    let step = match (axis, event.code) {
        (Axis::Horizontal, Code::ArrowLeft) | (Axis::Vertical, Code::ArrowUp) => -KEY_STEP,
        (Axis::Horizontal, Code::ArrowRight) | (Axis::Vertical, Code::ArrowDown) => KEY_STEP,
        // As far as the minimums let it go.
        (_, Code::Home) => f32::MIN,
        (_, Code::End) => f32::MAX,
        (_, Code::Enter) => {
            nudge(&Divider::evened);
            return KeyEventResult::Handled;
        }
        _ => return KeyEventResult::Ignored,
    };
    nudge(&|divider| divider.moved(step));
    KeyEventResult::Handled
}
