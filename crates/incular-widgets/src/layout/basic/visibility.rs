//! Visibility and offstage layout primitives.

use typed_builder::TypedBuilder;

use super::SizedBox;
use crate::{BuildContext, Widget, WidgetKind, tree::VisibilityRetentionTopology};

/// Conditionally displays a child.
///
/// Hidden children are replaced unless any preservation option is enabled.
/// Each preservation option implies retention; callers need not also enable
/// `maintain_state`. Retained children are measured but occupy no space unless
/// `maintain_size` (or `maintain_interactivity`, which Flutter only allows
/// with it) is enabled (parent minimum constraints still apply). Hidden
/// children never paint, and receive pointer hits only with
/// `maintain_interactivity`. Hidden children are excluded from focus and
/// keyboard delivery unless `maintain_focusability` is set.
///
/// `maintain_animation` keeps tree-driven ticks running while hidden. Otherwise
/// ticks are muted, not paused: elapsed time catches up when shown again. A
/// controller shared with a visible subtree can still advance there.
/// `maintain_semantics` keeps the measured child's semantics available.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Visibility {
    #[builder(default = true)]
    visible: bool,
    #[builder(default)]
    maintain_state: bool,
    #[builder(default)]
    maintain_size: bool,
    #[builder(default)]
    maintain_animation: bool,
    #[builder(default)]
    maintain_semantics: bool,
    #[builder(default)]
    maintain_interactivity: bool,
    #[builder(default)]
    maintain_focusability: bool,
    // Stacked route/overlay entries retain state but do not measure
    // obscured content. Ordinary Visibility and Offstage still measure.
    #[builder(default, setter(skip))]
    defer_hidden_layout: bool,
    #[builder(default, setter(strip_option, into))]
    replacement: Option<Widget>,
    #[builder(setter(into))]
    child: Widget,
}

impl Visibility {
    /// Creates a Visibility wrapper.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            visible: true,
            maintain_state: false,
            maintain_size: false,
            maintain_animation: false,
            maintain_semantics: false,
            maintain_interactivity: false,
            maintain_focusability: false,
            defer_hidden_layout: false,
            replacement: None,
            child: child.into(),
        }
    }

    /// Flutter `Visibility.maintain`: keeps the hidden child's state,
    /// animations, size, semantics, interactivity and focusability.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn maintain(child: impl Into<Widget>) -> Self {
        Self {
            maintain_state: true,
            maintain_size: true,
            maintain_animation: true,
            maintain_semantics: true,
            maintain_interactivity: true,
            maintain_focusability: true,
            ..Self::new(child)
        }
    }

    #[must_use]
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    #[must_use]
    pub fn maintain_state(mut self, maintain: bool) -> Self {
        self.maintain_state = maintain;
        self
    }

    #[must_use]
    pub fn maintain_size(mut self, maintain: bool) -> Self {
        self.maintain_size = maintain;
        self
    }

    #[must_use]
    pub fn maintain_animation(mut self, maintain: bool) -> Self {
        self.maintain_animation = maintain;
        self
    }

    #[must_use]
    pub fn maintain_semantics(mut self, maintain: bool) -> Self {
        self.maintain_semantics = maintain;
        self
    }

    /// Flutter `maintainInteractivity`: a hidden child keeps its space and
    /// still receives pointer hits.
    #[must_use]
    pub fn maintain_interactivity(mut self, maintain: bool) -> Self {
        self.maintain_interactivity = maintain;
        self
    }

    /// Allows a retained hidden subtree to keep and request keyboard focus.
    /// This is independent of pointer hit testing.
    #[must_use]
    pub fn maintain_focusability(mut self, maintain: bool) -> Self {
        self.maintain_focusability = maintain;
        self
    }

    /// Used for retained route entries whose layout is deferred until
    /// they are onstage. Explicit size preservation still takes priority.
    #[doc(hidden)]
    #[must_use]
    pub fn defer_layout_while_hidden(mut self) -> Self {
        self.defer_hidden_layout = true;
        self
    }

    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn replacement(mut self, replacement: impl Into<Widget>) -> Self {
        self.replacement = Some(replacement.into());
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisibilityLowering {
    Box,
    Offstage,
    Sliver,
}

impl Visibility {
    /// Returns whether every enclosing Visibility is visible, or true if this
    /// context has no Visibility ancestor. Observed ancestors invalidate this
    /// build when their visibility changes.
    #[must_use]
    pub fn of(context: &BuildContext<'_>) -> bool {
        context.visibility()
    }

    pub(crate) fn into_sliver_widget(self) -> Widget {
        // A SliverVisibility publishes only the optional ticker gate. It is
        // not an ancestor of type Visibility and does not insert ExcludeFocus.
        self.into_widget(VisibilityLowering::Sliver)
    }

    fn retention_topology(&self) -> Option<VisibilityRetentionTopology> {
        if self.maintain_size {
            Some(VisibilityRetentionTopology::MaintainedSize)
        } else if self.maintain_state {
            Some(if self.maintain_animation {
                VisibilityRetentionTopology::Offstage
            } else {
                VisibilityRetentionTopology::OffstageWithTickerGate
            })
        } else {
            None
        }
    }

    fn into_widget(self, lowering: VisibilityLowering) -> Widget {
        let report_visibility = lowering == VisibilityLowering::Box;
        let topology = self.retention_topology();
        let sliver_topology = if lowering == VisibilityLowering::Sliver {
            topology
        } else {
            None
        };
        let inherited_ticker =
            sliver_topology == Some(VisibilityRetentionTopology::OffstageWithTickerGate);
        // Check the completed descriptor rather than prescribing an order
        // for the builder setters. Visibility itself may still be true.
        debug_assert!(
            !self.maintain_focusability || self.maintain_state,
            "Visibility maintain_focusability requires maintain_state",
        );
        let replaces = !self.visible
            && !(self.maintain_state
                || self.maintain_size
                || self.maintain_animation
                || self.maintain_semantics
                || self.maintain_interactivity
                || self.maintain_focusability);
        let child = if replaces {
            self.replacement
                .unwrap_or_else(|| SizedBox::shrink().into())
        } else {
            self.child
        };
        // Flutter changes the child wrapper type when these structural
        // options change. Visibility alone, semantics and interactivity
        // do not change that identity. A child's own key remains intact.
        let child = if report_visibility && let Some(topology) = topology {
            crate::KeyedSubtree::new(crate::tree::Key::VisibilityRetention(topology as u8), child)
                .into()
        } else {
            child
        };
        Widget::from_kind(WidgetKind::Visibility {
            visible: self.visible || replaces,
            reported_visible: report_visibility.then_some(self.visible),
            inherited_ticker,
            sliver_topology,
            hidden: crate::tree::HiddenVisibility {
                layout: if self.maintain_size || self.maintain_interactivity {
                    crate::tree::HiddenLayout::PreserveSpace
                } else if self.defer_hidden_layout {
                    crate::tree::HiddenLayout::SkipMeasure
                } else {
                    crate::tree::HiddenLayout::Offstage
                },
                animation: self.maintain_animation,
                semantics: self.maintain_semantics,
                interactivity: self.maintain_interactivity,
            },
            child,
        })
        .with_excluded_focus(!replaces && !self.visible && !self.maintain_focusability)
    }
}

impl Widget {
    /// Retains an obscured overlay entry without paint, hits, focus or
    /// semantics. It skips layout unless it is sizing the host.
    #[doc(hidden)]
    #[must_use]
    pub fn overlay_entry_visibility(self, visible: bool, sizes_overlay: bool) -> Self {
        Self::from_kind(WidgetKind::Visibility {
            visible,
            reported_visible: None,
            inherited_ticker: true,
            sliver_topology: None,
            hidden: crate::tree::HiddenVisibility {
                layout: if sizes_overlay {
                    crate::tree::HiddenLayout::PreserveSpace
                } else {
                    crate::tree::HiddenLayout::SkipMeasure
                },
                animation: false,
                semantics: false,
                interactivity: false,
            },
            child: self,
        })
        .with_excluded_focus(!visible)
    }
}

impl From<Visibility> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Visibility) -> Self {
        value.into_widget(VisibilityLowering::Box)
    }
}

/// Hides its child offstage without unmounting the retained element.
/// The child is measured, retains focus and keeps animations running, but
/// occupies no space beyond parent minimum constraints and has no paint,
/// pointer hits or semantics while offstage.
#[derive(Clone, Debug, PartialEq, TypedBuilder)]
pub struct Offstage {
    #[builder(default = true)]
    offstage: bool,
    #[builder(setter(into))]
    child: Widget,
}

impl Offstage {
    /// Creates an Offstage widget.
    #[must_use]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(child: impl Into<Widget>) -> Self {
        Self {
            offstage: true,
            child: child.into(),
        }
    }

    #[must_use]
    pub fn offstage(mut self, offstage: bool) -> Self {
        self.offstage = offstage;
        self
    }
}

impl From<Offstage> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: Offstage) -> Self {
        Visibility::new(value.child)
            .visible(!value.offstage)
            .maintain_state(true)
            .maintain_animation(true)
            .maintain_focusability(true)
            .into_widget(VisibilityLowering::Offstage)
    }
}
