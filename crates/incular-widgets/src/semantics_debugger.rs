//! Retained semantic-tree visualization widget.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_core::Offset;
use incular_semantics::SemanticAction;

use crate::{GestureDetector, HitTestBehavior, Listener, Widget};
use incular_text::TextStyle;

#[derive(Default)]
pub(crate) struct SemanticsDebuggerInput {
    current: Cell<Option<Offset>>,
    pending: RefCell<Vec<(Offset, SemanticAction)>>,
}

impl SemanticsDebuggerInput {
    fn actions(&self, actions: impl IntoIterator<Item = SemanticAction>) {
        if let Some(position) = self.current.take() {
            self.pending
                .borrow_mut()
                .extend(actions.into_iter().map(|action| (position, action)));
        }
    }

    pub(crate) fn drain_into(&self, actions: &mut Vec<(Offset, SemanticAction)>) {
        actions.append(&mut self.pending.borrow_mut());
    }
}

/// Maximum number of semantic nodes a debugger overlay will draw by default.
pub const DEFAULT_SEMANTICS_DEBUGGER_NODE_LIMIT: usize = 10_000;

/// Draws the retained semantic tree as bounded, labeled geometry over a child.
///
/// The debugger is transparent to the semantic tree it visualizes. Its
/// overlay is emitted after the child display list, so labels and nested
/// outlines remain visible even when the child is cached in a compositor
/// picture layer. Pointer gestures inside the debugger are translated
/// into accessibility actions instead of reaching the underlying controls.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticsDebugger {
    child: Widget,
    label_style: TextStyle,
    max_nodes: usize,
}

impl SemanticsDebugger {
    #[must_use]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            child: child.into(),
            label_style: TextStyle::default()
                .font_size(10.0)
                .color(incular_core::Color::BLACK),
            max_nodes: DEFAULT_SEMANTICS_DEBUGGER_NODE_LIMIT,
        }
    }

    #[must_use]
    pub fn label_style(mut self, label_style: TextStyle) -> Self {
        self.label_style = label_style;
        self
    }

    #[must_use]
    pub fn max_nodes(mut self, max_nodes: usize) -> Self {
        self.max_nodes = max_nodes;
        self
    }

    #[must_use]
    pub fn child(&self) -> &Widget {
        &self.child
    }

    #[must_use]
    pub fn label_style_value(&self) -> &TextStyle {
        &self.label_style
    }

    #[must_use]
    pub const fn node_limit(&self) -> usize {
        self.max_nodes
    }
}

impl From<SemanticsDebugger> for Widget {
    fn from(value: SemanticsDebugger) -> Self {
        Widget::with_mounted_value(
            || Rc::new(SemanticsDebuggerInput::default()),
            move |input, _| {
                let observed = Widget::semantics_debugger(
                    value.label_style.clone(),
                    value.max_nodes,
                    value.child.clone(),
                    input.clone(),
                );
                let down = input.clone();
                let cancel = input.clone();
                let listener = Listener::new(observed)
                    .behavior(HitTestBehavior::Opaque)
                    .on_pointer_down(move |event| down.current.set(Some(event.position)))
                    .on_pointer_cancel(move |_| cancel.current.set(None));
                let tap = input.clone();
                let long_press = input.clone();
                let pan = input.clone();
                GestureDetector::new(listener)
                    .exclude_from_semantics(true)
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || tap.actions([SemanticAction::Activate]))
                    .on_long_press(move || long_press.actions([SemanticAction::LongPress]))
                    .on_pan_end(move |details| {
                        let speed = details.velocity.pixels_per_second;
                        match speed.x.abs().partial_cmp(&speed.y.abs()) {
                            Some(std::cmp::Ordering::Greater) => {
                                if speed.x < 0. {
                                    pan.actions([
                                        SemanticAction::Decrement,
                                        SemanticAction::ScrollLeft,
                                    ]);
                                } else {
                                    pan.actions([
                                        SemanticAction::Increment,
                                        SemanticAction::ScrollRight,
                                    ]);
                                }
                            }
                            Some(std::cmp::Ordering::Less) => {
                                pan.actions([if speed.y < 0. {
                                    SemanticAction::ScrollUp
                                } else {
                                    SemanticAction::ScrollDown
                                }]);
                            }
                            _ => {}
                        }
                    })
                    .into()
            },
        )
    }
}
