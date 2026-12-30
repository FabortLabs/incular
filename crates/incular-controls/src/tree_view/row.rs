//! One row: its background, indentation, arrow and content.

use std::{hash::Hash, rc::Rc, time::Duration};

use incular_core::{Color, Modifiers, Offset, Rect, SECONDARY_POINTER_BUTTON, Size, time::Instant};
use incular_rendering::{Border, Canvas, DisplayList, RRect};
use incular_semantics::{Role, SemanticState};
use incular_widgets::{
    Alignment, BorderRadius, BoxDecoration, BuildContext, Container, CustomPaint, DefaultTextStyle,
    Draggable, ExcludeSemantics, Expanded, GestureDetector, HitTestBehavior, Listener, MouseRegion,
    Row, Semantics, SizedBox, Text, TextOverflow, Widget,
    internal::{CustomPainter, PointerDeviceKind},
};

use super::{
    TreeSelection,
    drag::{Mark, TreeDrag},
    model::Load,
    select::Pick,
    view::{DOUBLE_CLICK, View},
};
use crate::{ControlIcon, ControlTheme, theme::current_control_theme};

/// The space between the edge of the tree and the background of its rows.
const MARGIN: f32 = 4.;
/// How long a finger holds a row before it can drag it.
const LONG_PRESS: Duration = Duration::from_millis(400);

/// What a [`TreeView::row`](super::TreeView::row) builder knows about its row.
#[derive(Clone, Debug)]
pub struct TreeRow<K, T> {
    pub key: K,
    pub value: Rc<T>,
    /// How many nodes this one is under.
    pub depth: usize,
    /// Whether the node has children or may load some.
    pub branch: bool,
    pub expanded: bool,
    /// Whether the children are on their way.
    pub loading: bool,
    pub selected: bool,
    /// Whether the keyboard acts on this row.
    pub active: bool,
    pub hovered: bool,
}

pub(super) fn build<K, T>(
    context: &BuildContext<'_>,
    view: &Rc<View<K, T>>,
    id: u32,
    generation: u32,
) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let theme = current_control_theme(context);
    let inner = &view.tree.0;
    inner.track_row(id);
    let (row, index, siblings, chain) = {
        let model = inner.model.borrow();
        let Some(slot) = model.get(id).filter(|slot| slot.generation == generation) else {
            return SizedBox::shrink().into();
        };
        let row = TreeRow {
            key: slot.key.clone(),
            value: slot.value.clone(),
            depth: usize::from(slot.depth),
            branch: slot.is_branch(),
            expanded: slot.expanded,
            loading: slot.load == Load::Loading,
            selected: model.selected.contains(&id),
            active: model.active == Some(id),
            hovered: inner.hovered.get() == Some(id),
        };
        let siblings = model.siblings(model.parent(id)).len();
        (row, slot.index as usize, siblings, slot.depth)
    };
    let label = (view.label)(&row.value);
    let content = match &view.row {
        Some(build) => build(&row),
        None => Text::new(label.clone())
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
            .into(),
    };
    let content = ExcludeSemantics::new(content);
    let focused = inner.focused.get();
    let mut line = Row::new([
        SizedBox::from_size(Size::new(MARGIN * 2. + inner.indent_of(chain), 0.)).into(),
        arrow(view, id, generation, &row, &theme),
        SizedBox::from_size(Size::new(theme.tree.gap, 0.)).into(),
        Expanded::new(DefaultTextStyle::new(
            theme.typography.body.clone(),
            content,
        ))
        .into(),
        SizedBox::from_size(Size::new(MARGIN * 2., 0.)).into(),
    ]);
    line = line.cross_axis_alignment(incular_widgets::CrossAxisAlignment::Center);
    let marks = RowMarks {
        fill: if row.selected && focused {
            theme.colors.selection
        } else if row.selected {
            theme.colors.surface_active
        } else if row.hovered {
            theme.colors.hover_overlay
        } else {
            Color::TRANSPARENT
        },
        guides: chain,
        indent: theme.tree.indent,
        max_indent: inner.max_indent.get(),
        arrow: theme.tree.arrow_size,
        radius: theme.tree.radius,
        guide_color: theme.colors.border,
        ring: (row.active && focused && inner.keyboard.get()).then_some(theme.colors.focus_ring),
        ring_width: theme.metrics.border_width.max(1.),
        mark: inner
            .drag
            .mark
            .get()
            .filter(|(marked, _)| *marked == id)
            .map(|(_, mark)| mark),
        mark_color: theme.colors.accent,
        rtl: inner.rtl.get(),
    };
    let body: Widget = CustomPaint::from_painter(Size::ZERO, marks)
        .child(line)
        .into();
    let body = with_gestures(view, id, generation, body);
    let body = if view.reorder {
        draggable(view, id, &row.key, label.clone(), &theme, body)
    } else {
        body
    };
    with_semantics(view, id, generation, &row, label, (index, siblings), body)
}

/// The arrow that opens and closes a branch, or the same space for a leaf.
fn arrow<K, T>(
    view: &Rc<View<K, T>>,
    id: u32,
    generation: u32,
    row: &TreeRow<K, T>,
    theme: &ControlTheme,
) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let size = Size::new(theme.tree.arrow_size + 4., view.tree.0.row_height.get());
    if !row.branch {
        return SizedBox::from_size(size).into();
    }
    let color = theme.colors.foreground_muted;
    let sign: Widget = if row.loading {
        ExcludeSemantics::new(Text::new("…").style(theme.typography.body.clone().color(color)))
            .into()
    } else {
        let icon = match (row.expanded, view.tree.0.rtl.get()) {
            (true, _) => ControlIcon::ChevronDown,
            (false, false) => ControlIcon::ChevronRight,
            (false, true) => ControlIcon::ChevronLeft,
        };
        ExcludeSemantics::new(icon.widget(theme.tree.arrow_size, color)).into()
    };
    let view = view.clone();
    GestureDetector::new(
        Container::new()
            .width(size.width)
            .height(size.height)
            .alignment(Alignment::CENTER)
            .child(sign),
    )
    .behavior(HitTestBehavior::Opaque)
    .exclude_from_semantics(true)
    .on_tap(move || {
        if view.is_live(id, generation) {
            view.focus_by_pointer();
            view.tree.toggle_id(id);
        }
    })
    .into()
}

fn with_gestures<K, T>(view: &Rc<View<K, T>>, id: u32, generation: u32, child: Widget) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let (tapped, pressed, entered, left) = (view.clone(), view.clone(), view.clone(), view.clone());
    let child = GestureDetector::new(child)
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap(move || {
            if tapped.is_live(id, generation) {
                tapped.tapped(id, generation);
            }
        });
    let child = Listener::new(child).on_pointer_down(move |event| {
        pressed.tree.0.press.set((event.modifiers, event.kind));
        // A context menu acts on the row under it.
        if event.buttons == SECONDARY_POINTER_BUTTON
            && pressed.is_live(id, generation)
            && !pressed.tree.0.model.borrow().selected.contains(&id)
        {
            pressed.tree.0.keyboard.set(false);
            pressed.pick(id, Pick::Only);
        }
    });
    MouseRegion::new(child)
        .opaque(false)
        .on_enter(move |_| entered.tree.0.set_hovered(Some(id)))
        .on_exit(move |_| {
            if left.tree.0.hovered.get() == Some(id) {
                left.tree.0.set_hovered(None);
            }
        })
        .into()
}

fn draggable<K, T>(
    view: &Rc<View<K, T>>,
    id: u32,
    key: &K,
    label: String,
    theme: &Rc<ControlTheme>,
    child: Widget,
) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let data = TreeDrag {
        tree: view.tree.clone(),
        id,
        key: key.clone(),
    };
    let theme = theme.clone();
    Draggable::new(view.group.clone(), data, child)
        .touch_start_delay(LONG_PRESS)
        .max_simultaneous_drags(1)
        // The chip hangs off the pointer, which leaves the drop mark in view.
        .drag_anchor_with(|_, _, _| Offset::new(-12., -8.))
        .feedback(move |data| {
            let count = data.keys().len();
            let text = match count {
                0 | 1 => label.clone(),
                _ => format!("{label} +{}", count - 1),
            };
            Container::new()
                .padding(incular_config::EdgeInsets::symmetric(8., 4.))
                .decoration(
                    BoxDecoration::new()
                        .color(theme.colors.surface_elevated)
                        .border(incular_widgets::Border::new(1., theme.colors.border_strong))
                        .border_radius(BorderRadius::circular(theme.radius.md)),
                )
                .child(Text::new(text).style(theme.typography.body.clone()))
                .into()
        })
        .into()
}

fn with_semantics<K, T>(
    view: &Rc<View<K, T>>,
    id: u32,
    generation: u32,
    row: &TreeRow<K, T>,
    label: String,
    (index, siblings): (usize, usize),
    child: Widget,
) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let selectable = view.tree.0.mode.get() != TreeSelection::None;
    let state = SemanticState {
        selected: row.selected,
        has_selected_state: selectable,
        expanded: row.branch.then_some(row.expanded),
        declared_focused: Some(row.active && view.tree.0.focused.get()),
        busy: row.loading,
        item_index: Some(index),
        set_size: Some(siblings),
        level: Some(u16::try_from(row.depth + 1).unwrap_or(u16::MAX)),
        ..SemanticState::default()
    };
    let tapped = view.clone();
    let focused = view.clone();
    let mut semantics = Semantics::new(child)
        .role(Role::TreeItem)
        .label(label)
        .state(state)
        .container(true)
        .on_tap(move || {
            if tapped.is_live(id, generation) {
                tapped.pick(id, Pick::Only);
                if tapped.is_live(id, generation) {
                    tapped.activate_by_reader(id);
                }
            }
        })
        .on_focus(move || {
            if focused.is_live(id, generation) {
                focused.tree.0.set_active(Some(id));
                focused.tree.0.focus.request_focus();
            }
        });
    if row.branch {
        let view = view.clone();
        let expand = !row.expanded;
        let change = move || {
            if view.is_live(id, generation) {
                view.tree.set_expanded(id, expand);
            }
        };
        semantics = if expand {
            semantics.on_expand(change)
        } else {
            semantics.on_collapse(change)
        };
    }
    semantics.into()
}

impl<K, T> View<K, T>
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    /// Whether a callback still speaks of the node it was made for.
    fn is_live(&self, id: u32, generation: u32) -> bool {
        self.tree.is_live(id, generation) && self.tree.0.model.borrow().row(id).is_some()
    }

    fn tapped(&self, id: u32, generation: u32) {
        let inner = &self.tree.0;
        let (modifiers, kind) = inner.press.get();
        self.focus_by_pointer();
        let add = modifiers.intersects(Modifiers::CONTROL | Modifiers::META);
        let range = modifiers.contains(Modifiers::SHIFT);
        self.pick(
            id,
            match (range, add) {
                (true, _) => Pick::Range,
                (_, true) => Pick::Toggle,
                _ => Pick::Only,
            },
        );
        if add || range {
            inner.clicked.set(None);
            return;
        }
        let now = Instant::now();
        let second = inner.clicked.get().is_some_and(|(clicked, at)| {
            clicked == id && now.saturating_duration_since(at) <= DOUBLE_CLICK
        });
        inner.clicked.set((!second).then_some((id, now)));
        if second || kind == PointerDeviceKind::Touch {
            inner.clicked.set(None);
            if self.is_live(id, generation) {
                self.activate(id);
            }
        }
    }

    /// A screen reader opens branches with its own command, so its tap only
    /// hands the row to the application.
    fn activate_by_reader(&self, id: u32) {
        let key = self.tree.0.model.borrow().slot(id).key.clone();
        if let Some(callback) = &self.on_activate {
            callback(&key);
        }
    }
}

/// Everything a row paints behind its content, in one go.
#[derive(Clone, Copy, PartialEq)]
struct RowMarks {
    fill: Color,
    guides: u16,
    indent: f32,
    max_indent: f32,
    arrow: f32,
    radius: f32,
    guide_color: Color,
    ring: Option<Color>,
    ring_width: f32,
    mark: Option<Mark>,
    mark_color: Color,
    rtl: bool,
}

impl RowMarks {
    /// Where the content of a row of this depth starts, from the near edge.
    fn start(&self, depth: u16) -> f32 {
        MARGIN * 2. + (f32::from(depth) * self.indent).min(self.max_indent)
    }
}

impl CustomPainter for RowMarks {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let mirror = |rect: Rect| {
            if self.rtl {
                let x = size.width - rect.origin.x - rect.size.width;
                Rect::from_origin_size(Offset::new(x, rect.origin.y), rect.size)
            } else {
                rect
            }
        };
        let inset = |by: f32| {
            let area = Rect::from_origin_size(
                Offset::new(MARGIN + by, by),
                Size::new(
                    (size.width - 2. * (MARGIN + by)).max(0.),
                    (size.height - 2. * by).max(0.),
                ),
            );
            RRect::uniform(area, self.radius)
        };
        if self.fill != Color::TRANSPARENT {
            canvas.rrect(inset(0.), self.fill);
        }
        // The guides run under the arrows of the rows above.
        let shown = (self.max_indent.min(size.width) / self.indent.max(1.)) as u16;
        for depth in 0..self.guides.min(shown) {
            let x = (self.start(depth) + self.arrow / 2. + 2.).round();
            let line = Rect::from_origin_size(Offset::new(x, 0.), Size::new(1., size.height));
            canvas.rect(mirror(line), self.guide_color);
        }
        if let Some(color) = self.ring {
            canvas.border(inset(0.5), Border::new(self.ring_width, color));
        }
        let line = |canvas: &mut Canvas, depth: u16, y: f32| {
            let x = self.start(depth);
            let rect = Rect::from_origin_size(
                Offset::new(x, y),
                Size::new((size.width - x - MARGIN).max(0.), 2.),
            );
            canvas.rrect(RRect::uniform(mirror(rect), 1.), self.mark_color);
        };
        match self.mark {
            None => {}
            Some(Mark::Above(depth)) => line(&mut canvas, depth, 0.),
            Some(Mark::Below(depth)) => line(&mut canvas, depth, size.height - 2.),
            Some(Mark::Around) => canvas.border(inset(1.), Border::new(2., self.mark_color)),
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}
