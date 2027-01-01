//! The widget around the rows.

use std::{fmt, hash::Hash, rc::Rc, time::Duration};

use incular_config::{StackFit, TargetPlatform};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Border, Canvas, DisplayList, RRect};
use incular_semantics::Role;
use incular_widgets::{
    BuildContext, Builder, CustomPaint, CustomScrollView, Directionality, DragTarget, Focus,
    FocusHighlightManager, FocusHighlightMode, GestureDetector, HitTestBehavior, IgnorePointer,
    KeyEventResult, LayoutBuilder, Positioned, Semantics, SizedBox, Sliver, SliverFixedExtentList,
    Stack, TextDirection, Widget,
    internal::{CustomPainter, Key},
};

use super::{
    TreeController, TreeDragGroup, TreeMove, TreeSelection, keyboard,
    row::{self, TreeRow},
};
use crate::theme::current_control_theme;

/// The smallest row that a finger hits reliably.
const TOUCH_ROW_HEIGHT: f32 = 44.;
/// The part of the width that the indentation of deep rows may take.
const MAX_INDENT: f32 = 0.5;

/// Shows a [`TreeController`].
///
/// The view fills the space it is given and scrolls inside it. It handles the
/// mouse, touch, the keyboard and screen readers:
///
/// - A click selects a row, and a double click opens it. On a touch screen
///   one tap does both.
/// - The arrow keys move through the rows and open and close branches; Home,
///   End, Page Up and Page Down jump; `*` opens all branches on a level;
///   Enter activates; typing jumps to a row by its label.
/// - With [`TreeSelection::Multiple`], Shift selects a range, Ctrl or Command
///   adds one row, and Ctrl+A or Command+A selects every row.
/// - With [`reorderable`](Self::reorderable), rows can be dragged, on a touch
///   screen after a long press. Alt with the arrow keys does the same.
pub struct TreeView<K, T>(View<K, T>);

/// A callback the application may set.
type Callback<A, R = ()> = Option<Rc<dyn Fn(&A) -> R>>;
type RowBuilder<K, T> = Rc<dyn Fn(&TreeRow<K, T>) -> Widget>;

pub(super) struct View<K, T> {
    pub tree: TreeController<K, T>,
    pub label: Rc<dyn Fn(&T) -> String>,
    pub row: Option<RowBuilder<K, T>>,
    pub on_activate: Callback<K>,
    pub on_selection_change: Callback<[K]>,
    pub reorder: bool,
    pub can_drop: Callback<TreeMove<K>, bool>,
    pub on_move: Callback<TreeMove<K>>,
    pub group: TreeDragGroup<K, T>,
    row_height: Option<f32>,
    semantic_label: Option<String>,
    autofocus: bool,
}

impl<K, T> Clone for View<K, T> {
    fn clone(&self) -> Self {
        Self {
            tree: self.tree.clone(),
            label: self.label.clone(),
            row: self.row.clone(),
            on_activate: self.on_activate.clone(),
            on_selection_change: self.on_selection_change.clone(),
            reorder: self.reorder,
            can_drop: self.can_drop.clone(),
            on_move: self.on_move.clone(),
            group: self.group.clone(),
            row_height: self.row_height,
            semantic_label: self.semantic_label.clone(),
            autofocus: self.autofocus,
        }
    }
}

impl<K, T> Clone for TreeView<K, T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<K, T> fmt::Debug for TreeView<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TreeView").finish_non_exhaustive()
    }
}

impl<K: Clone + Eq + Hash + 'static, T: 'static> TreeView<K, T> {
    /// A tree whose rows show their values as text.
    #[must_use]
    pub fn new(tree: &TreeController<K, T>) -> Self
    where
        T: fmt::Display,
    {
        Self::labeled(tree, T::to_string)
    }

    /// A tree that asks for the text of each value. Rows show it, typing
    /// finds rows by it and screen readers say it.
    #[must_use]
    pub fn labeled(tree: &TreeController<K, T>, label: impl Fn(&T) -> String + 'static) -> Self {
        Self(View {
            tree: tree.clone(),
            label: Rc::new(label),
            row: None,
            on_activate: None,
            on_selection_change: None,
            reorder: false,
            can_drop: None,
            on_move: None,
            group: TreeDragGroup::new(),
            row_height: None,
            semantic_label: None,
            autofocus: false,
        })
    }

    /// Builds what a row shows after its indentation and its arrow, in place
    /// of the label. The tree still draws the selection and handles input.
    /// Screen readers hear the label and the state of the row, not what is
    /// drawn in it, so offer what a button in a row does in a menu too.
    #[must_use]
    pub fn row(mut self, build: impl Fn(&TreeRow<K, T>) -> Widget + 'static) -> Self {
        self.0.row = Some(Rc::new(build));
        self
    }

    /// Called when the user opens a row with a double click, Enter, or a tap
    /// on a touch screen. A branch also opens or closes.
    #[must_use]
    pub fn on_activate(mut self, callback: impl Fn(&K) + 'static) -> Self {
        self.0.on_activate = Some(Rc::new(callback));
        self
    }

    /// Called with the selected keys after the user changes the selection.
    /// Changes made through the controller do not call it. A widget that only
    /// shows the selection can read [`TreeController::selected`] instead.
    #[must_use]
    pub fn on_selection_change(mut self, callback: impl Fn(&[K]) + 'static) -> Self {
        self.0.on_selection_change = Some(Rc::new(callback));
        self
    }

    /// Lets the user move nodes by dragging, or with Alt and the arrow keys.
    /// The controller's tree changes by itself.
    #[must_use]
    pub fn reorderable(mut self) -> Self {
        self.0.reorder = true;
        self
    }

    /// Makes the tree [`reorderable`](Self::reorderable) and decides which
    /// moves are allowed, for example only into folders. Moves of a node into
    /// itself never are.
    #[must_use]
    pub fn can_drop(mut self, allows: impl Fn(&TreeMove<K>) -> bool + 'static) -> Self {
        self.0.can_drop = Some(Rc::new(allows));
        self.reorderable()
    }

    /// Makes the tree [`reorderable`](Self::reorderable) and reports each
    /// move after the user made it.
    #[must_use]
    pub fn on_move(mut self, callback: impl Fn(&TreeMove<K>) + 'static) -> Self {
        self.0.on_move = Some(Rc::new(callback));
        self.reorderable()
    }

    /// Makes the tree [`reorderable`](Self::reorderable) and lets nodes move
    /// between all trees with this group. The tree that receives them
    /// reports the move. Nodes whose keys it already has stay where they are.
    #[must_use]
    pub fn drag_group(mut self, group: &TreeDragGroup<K, T>) -> Self {
        self.0.group = group.clone();
        self.reorderable()
    }

    /// The height of every row, in place of the theme's. The theme's rows
    /// are at least 44 pixels high on Android and iOS.
    #[must_use]
    pub fn row_height(mut self, height: f32) -> Self {
        self.0.row_height = Some(height.max(1.));
        self
    }

    /// What screen readers call the tree.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.0.semantic_label = Some(label.into());
        self
    }

    /// Takes the keyboard focus when the tree appears.
    #[must_use]
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.0.autofocus = autofocus;
        self
    }
}

impl<K: Clone + Eq + Hash + 'static, T: 'static> From<TreeView<K, T>> for Widget {
    fn from(value: TreeView<K, T>) -> Self {
        let view = Rc::new(value.0);
        LayoutBuilder::new(move |context, constraints| {
            view.tree
                .0
                .max_indent
                .set(constraints.max_width() * MAX_INDENT);
            build(context, &view)
        })
        .into()
    }
}

/// The key that keeps a row's widgets while other rows come and go.
fn row_key(id: u32, generation: u32) -> u64 {
    u64::from(generation) << 32 | u64::from(id)
}

fn build<K, T>(context: &BuildContext<'_>, view: &Rc<View<K, T>>) -> Widget
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    let theme = current_control_theme(context);
    let inner = &view.tree.0;
    inner.structure.track();
    let height = view.row_height.unwrap_or_else(|| {
        match context.depend_on::<TargetPlatform>().unwrap_or_default() {
            TargetPlatform::Android | TargetPlatform::Ios => {
                theme.tree.row_height.max(TOUCH_ROW_HEIGHT)
            }
            _ => theme.tree.row_height,
        }
    });
    let rtl = Directionality::maybe_of(context) == Some(TextDirection::Rtl);
    inner.row_height.set(height);
    inner.indent.set(theme.tree.indent);
    inner.rtl.set(rtl);
    inner.view.replace(Rc::downgrade(view));

    let rows = view.clone();
    let positions = view.tree.clone();
    let list = SliverFixedExtentList::new(
        inner.model.borrow().rows().len(),
        height,
        move |index| -> Widget {
            let found = {
                let model = rows.tree.0.model.borrow();
                model
                    .rows()
                    .get(index)
                    .map(|&id| (id, model.slot(id).generation))
            };
            // A removal and this frame's list may still disagree.
            let Some((id, generation)) = found else {
                return SizedBox::shrink().into();
            };
            let view = rows.clone();
            Widget::from(Builder::new(move |context| {
                row::build(context, &view, id, generation)
            }))
            .with_key(row_key(id, generation))
        },
    )
    .find_child_index_callback(move |key| {
        let Key::Value(value) = key else { return None };
        let model = positions.0.model.borrow();
        let id = *value as u32;
        let generation = model.get(id)?.generation;
        (row_key(id, generation) == *value)
            .then(|| model.row(id))
            .flatten()
    });
    inner
        .scroll
        .set_scrollbar_style(crate::Scrollbar::style_from_theme(&theme));
    let mut child: Widget = CustomScrollView::new([Box::new(list) as Box<dyn Sliver>])
        .controller(inner.scroll.clone())
        .into();

    let (mark, accent) = (view.tree.clone(), theme.colors.accent);
    child = Stack::new([
        child,
        Positioned::fill(IgnorePointer::new(Builder::new(move |_| {
            let drag = &mark.0.drag;
            drag.into_empty_changed.track();
            let outline = Outline(drag.into_empty.get().then_some(accent));
            CustomPaint::from_painter(Size::ZERO, outline)
                .child(SizedBox::expand())
                .into()
        })))
        .into(),
    ])
    .fit(StackFit::Expand)
    .into();

    let pressed = view.clone();
    child = GestureDetector::new(child)
        .behavior(HitTestBehavior::Opaque)
        .exclude_from_semantics(true)
        .on_tap(move || {
            // A click below the last row.
            pressed.focus_by_pointer();
            if pressed.tree.0.mode.get() == TreeSelection::Multiple {
                pressed.change_selection(Vec::new());
            }
        })
        .into();
    if view.reorder {
        let (moved, left, dropped) = (view.clone(), view.clone(), view.clone());
        child = DragTarget::new(view.group.clone(), child)
            .on_move(move |over| {
                moved.tree.0.drag.width.set(over.size.width);
                moved.drag_moved(&over);
            })
            .on_leave(move |_| left.drag_left())
            .on_drop(move |data| dropped.dropped(&data))
            .into();
    }
    let mut child = Semantics::new(child)
        .role(Role::Tree)
        .explicit_child_nodes(true);
    if let Some(label) = &view.semantic_label {
        child = child.label(label.clone());
    }
    let (keys, focus) = (view.clone(), view.clone());
    Focus::new(child)
        .node(inner.focus.clone())
        .autofocus(view.autofocus)
        .include_semantics(false)
        .on_key_event(move |_, event| {
            if keyboard::handle(&keys, &event, rtl) {
                KeyEventResult::Handled
            } else {
                KeyEventResult::Ignored
            }
        })
        .on_focus_change(move |focused| focus.focus_changed(focused))
        .into()
}

/// The outline of a tree without rows while a drop would go into it.
#[derive(Clone, Copy, PartialEq)]
struct Outline(Option<Color>);

impl CustomPainter for Outline {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        if let Some(color) = self.0 {
            let area = Rect::from_origin_size(Offset::ZERO, size);
            canvas.border(RRect::uniform(area, 0.), Border::new(2., color));
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

impl<K, T> View<K, T>
where
    K: Clone + Eq + Hash + 'static,
    T: 'static,
{
    /// Takes the focus for a press, which needs no focus ring.
    pub fn focus_by_pointer(&self) {
        let inner = &self.tree.0;
        if inner.keyboard.replace(false) {
            inner.changed_marked_rows();
        }
        if !inner.focus.has_primary_focus() {
            inner.by_pointer.set(!inner.focused.get());
            inner.focus.request_focus();
        }
    }

    fn focus_changed(&self, focused: bool) {
        let inner = &self.tree.0;
        inner.focused.set(focused);
        let by_pointer = inner.by_pointer.replace(false);
        // Someone who tabs to the tree needs to see where they are.
        inner.keyboard.set(
            focused && !by_pointer && FocusHighlightManager.mode() != FocusHighlightMode::Touch,
        );
        if focused && inner.model.borrow().active.is_none() {
            let first = {
                let model = inner.model.borrow();
                let mut selected: Vec<u32> = model
                    .selected
                    .iter()
                    .copied()
                    .filter(|&id| model.row(id).is_some())
                    .collect();
                model.sort(&mut selected);
                selected.first().or(model.rows().first()).copied()
            };
            inner.set_active(first);
        }
        // A selection is paler while the keyboard is elsewhere.
        inner.changed_marked_rows();
    }
}

/// How long the second click of a double click may take.
pub(super) const DOUBLE_CLICK: Duration = Duration::from_millis(400);
