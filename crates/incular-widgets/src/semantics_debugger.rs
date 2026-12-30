//! Retained semantic-tree visualization widget.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{TargetPlatform, TextDirection};
use incular_core::{Color, HslColor, Offset, reactivity::DependencySource};
use incular_semantics::{Role, SemanticAction, SemanticActionKind, SemanticNode};

use crate::{GestureDetector, HitTestBehavior, Listener, Widget};
use incular_text::TextStyle;

#[derive(Default)]
pub(crate) struct SemanticsDebuggerInput {
    /// The overlay shows where the pointer is.
    changes: DependencySource,
    current: Cell<Option<Offset>>,
    pending: RefCell<Vec<(Offset, SemanticAction)>>,
}

impl SemanticsDebuggerInput {
    fn down(&self, position: Offset) {
        self.current.set(Some(position));
        self.changes.notify();
    }

    fn actions(&self, actions: impl IntoIterator<Item = SemanticAction>) {
        if let Some(position) = self.current.take() {
            self.pending
                .borrow_mut()
                .extend(actions.into_iter().map(|action| (position, action)));
            self.changes.notify();
        }
    }

    /// Where the pointer went down, until a gesture has used it.
    pub(crate) fn pointer(&self) -> Option<Offset> {
        self.current.get()
    }

    pub(crate) fn drain_into(&self, actions: &mut Vec<(Offset, SemanticAction)>) {
        actions.append(&mut self.pending.borrow_mut());
    }
}

/// Maximum number of semantic nodes a debugger overlay will draw by default.
pub const DEFAULT_SEMANTICS_DEBUGGER_NODE_LIMIT: usize = 10_000;

/// Shows the semantic tree in place of a child: a white box for each node,
/// with an outline that is thicker the more levels are inside it, and what a
/// screen reader is told, in the middle.
///
/// The debugger is transparent to the semantic tree it visualizes. A translucent
/// disc marks where the pointer went down. Pointer gestures inside the debugger are translated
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
            label_style: TextStyle::default().font_size(10.0).color(Color::BLACK),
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

    /// Formats a retained node exactly as it is labeled on the overlay for
    /// the given platform, including its annotations and text direction.
    #[doc(hidden)]
    #[must_use]
    pub fn message_for(node: &SemanticNode, platform: TargetPlatform) -> String {
        let mut message = String::new();
        write_message(node, platform, &mut message);
        message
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

/// The outline of the `index`th child at a depth of `level`, Flutter's
/// `_colorForNode`: a hue drawn from Dart's `Random`, seeded with the place.
pub(crate) fn outline_color(index: usize, level: usize) -> Color {
    // Thomas Wang's 64-bit mix spreads the seed, as in the Dart VM.
    let mut seed = (index as u64)
        .wrapping_mul(10_000)
        .wrapping_add(level as u64);
    seed = (!seed).wrapping_add(seed << 21);
    seed ^= seed >> 24;
    seed = seed.wrapping_mul(265);
    seed ^= seed >> 14;
    seed = seed.wrapping_mul(21);
    seed ^= seed >> 28;
    seed = seed.wrapping_add(seed << 31);
    let mut state = if seed == 0 { 0x5a17 } else { seed };
    let mut next = |bits: u32| {
        state = 0xffff_da61_u64
            .wrapping_mul(state & 0xffff_ffff)
            .wrapping_add(state >> 32);
        state & ((1 << bits) - 1)
    };
    for _ in 0..4 {
        next(32);
    }
    let high = next(26);
    let fraction = ((high << 27) + next(27)) as f64 / (1_u64 << 53) as f64;
    HslColor::new(360. * fraction, 1., 0.7, 1.).to_color()
}

pub(crate) fn write_message(node: &SemanticNode, platform: TargetPlatform, out: &mut String) {
    use SemanticActionKind as Action;

    let tooltip = node.state.tooltip.as_deref().unwrap_or_default();
    let mut label = node.label.as_deref().unwrap_or_default();
    if platform == TargetPlatform::Android && label == tooltip {
        label = "";
    }
    let has_text = !tooltip.is_empty() || !label.is_empty();
    let isolate = match node.state.text_direction {
        None => Some('\u{2068}'),
        Some(TextDirection::Rtl) => Some('\u{2067}'),
        Some(TextDirection::Ltr) => None,
    };
    if has_text {
        if let Some(isolate) = isolate {
            out.push(isolate);
        }
        out.push_str(tooltip);
        if !tooltip.is_empty() && !label.is_empty() {
            out.push('\n');
        }
        out.push_str(label);
        if isolate.is_some() {
            out.push('\u{2069}');
        }
    }
    let textfield = node.state.editable || matches!(node.role, Role::TextField | Role::TextArea);
    let checked = node.state.checked;
    let wants_tap = textfield || checked.is_some();
    let has_tap = node.supports_action(Action::Activate);
    let scrollable = node.actions.iter().any(|action| {
        matches!(
            action,
            Action::ScrollLeft | Action::ScrollRight | Action::ScrollUp | Action::ScrollDown
        )
    });
    let adjustable = node
        .actions
        .iter()
        .any(|action| matches!(action, Action::Increment | Action::Decrement));
    let mut annotations = [
        (has_text && node.state.text_direction.is_none()).then_some("MISSING TEXT DIRECTION"),
        checked.map(|checked| {
            if checked.is_checked() {
                "checked"
            } else {
                "unchecked"
            }
        }),
        textfield.then_some("textfield"),
        (has_tap && !wants_tap).then_some("button"),
        (!has_tap && wants_tap).then_some("disabled"),
        node.supports_action(Action::LongPress)
            .then_some("long-pressable"),
        scrollable.then_some("scrollable"),
        adjustable.then_some("adjustable"),
    ]
    .into_iter()
    .flatten();
    if let Some(first) = annotations.next() {
        if has_text {
            out.push_str(" (");
        }
        out.push_str(first);
        for annotation in annotations {
            out.push_str("; ");
            out.push_str(annotation);
        }
        if has_text {
            out.push(')');
        }
    }
    let start = out.len() - out.trim_start().len();
    out.truncate(out.trim_end().len());
    if start != 0 && !out.is_empty() {
        out.drain(..start);
    }
}

impl From<SemanticsDebugger> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SemanticsDebugger) -> Self {
        Widget::with_mounted_value(
            || Rc::new(SemanticsDebuggerInput::default()),
            move |input, _| {
                input.changes.track();
                let observed = Widget::semantics_debugger(
                    value.label_style.clone(),
                    value.max_nodes,
                    value.child.clone(),
                    input.clone(),
                );
                let down = input.clone();
                let listener = Listener::new(observed)
                    .behavior(HitTestBehavior::Opaque)
                    .on_pointer_down(move |event| down.down(event.position));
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
