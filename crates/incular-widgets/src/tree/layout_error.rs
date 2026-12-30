//! Layout failures that say which widget, where it is, what it was given and
//! what to change. Built only once something has gone wrong.

use std::fmt::{self, Write as _};
use std::panic::Location;

use incular_config::{Axis, Constraints};
use incular_core::DiagnosticLevel;

use super::{ElementId, RenderKind, RenderObjectId, TreeError, WidgetKind, WidgetTree};

/// A widget as its application knows it: `Column at src/main.rs:42:9`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WidgetSite {
    pub name: &'static str,
    /// The widgets around it, innermost first, up to the one `source` points
    /// at. Empty when `source` is the widget's own line.
    pub within: Vec<&'static str>,
    /// The application line that wrote it. Release builds record none.
    pub source: Option<&'static Location<'static>>,
}

impl fmt::Display for WidgetSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)?;
        for name in &self.within {
            write!(f, " in {name}")?;
        }
        match self.source {
            Some(source) => write!(f, " at {source}"),
            None => Ok(()),
        }
    }
}

/// Why a widget could not be laid out, short enough to read at a glance:
///
/// ```text
/// ListView at src/main.rs:12:18: it fills its height, but the height is unlimited
///   received: width 0 to 400, height 0 to unlimited
///   unlimited by: Column at src/main.rs:10:5
///   fix: wrap the ListView in Expanded to fill the rest of the Column
/// ```
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct LayoutError {
    pub render: RenderObjectId,
    pub widget: WidgetSite,
    pub constraints: Constraints,
    pub problem: String,
    /// The widget that took the limit away, when a missing limit is the
    /// problem.
    pub unlimited_by: Option<WidgetSite>,
    pub fix: Option<String>,
    /// The bare failure, for code that tells failures apart.
    pub cause: TreeError,
    search: Option<LimitSearch>,
}

// Laid-out constraints are never NaN.
impl Eq for LayoutError {}

/// Looks for the ancestor that still had a limit on `axis`, one step per
/// layout call the error leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LimitSearch {
    axis: Axis,
    child: RenderObjectId,
}

/// `unwrap()` on a layout shows this: the explanation, not the fields.
impl fmt::Debug for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.widget, self.problem)?;
        write!(
            f,
            "\n  received: {}",
            describe_constraints(self.constraints)
        )?;
        if let Some(site) = &self.unlimited_by {
            write!(f, "\n  unlimited by: {site}")?;
        }
        if let Some(fix) = &self.fix {
            write!(f, "\n  fix: {fix}")?;
        }
        Ok(())
    }
}

impl std::error::Error for LayoutError {}

fn pixels(value: f32) -> String {
    if value.is_infinite() {
        "unlimited".into()
    } else if (value - value.round()).abs() < 0.05 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

fn describe_constraints(constraints: Constraints) -> String {
    let axis = |name: &str, min: f32, max: f32| {
        if min == max {
            format!("{name} {}", pixels(max))
        } else {
            format!("{name} {} to {}", pixels(min), pixels(max))
        }
    };
    format!(
        "{}, {}",
        axis("width", constraints.min_width(), constraints.max_width()),
        axis("height", constraints.min_height(), constraints.max_height()),
    )
}

const fn extent_name(axis: Axis) -> &'static str {
    match axis {
        Axis::Horizontal => "width",
        Axis::Vertical => "height",
    }
}

fn limit(constraints: Constraints, axis: Axis) -> f32 {
    match axis {
        Axis::Horizontal => constraints.max_width(),
        Axis::Vertical => constraints.max_height(),
    }
}

fn unlimited_axis(constraints: Constraints) -> Option<Axis> {
    [Axis::Vertical, Axis::Horizontal]
        .into_iter()
        .find(|&axis| limit(constraints, axis).is_infinite())
}

impl WidgetTree {
    /// Names a render object's widget and the closest application line.
    pub(super) fn widget_site(&self, render: RenderObjectId) -> WidgetSite {
        // Enough to find a widget in the code by eye.
        const NEAREST: usize = 3;
        let mut current = self.element_for_render(render);
        let mut names = Vec::new();
        let source = loop {
            let Some(element) = current.and_then(|id: ElementId| self.elements.get(id.0)) else {
                break None;
            };
            let source = element.widget.creation_line();
            // Components are builders. Only one written by hand has a name
            // the application would recognize.
            let is_builder = matches!(element.widget.kind(), WidgetKind::LayoutBuilder { .. });
            let is_wrapper = is_builder
                || matches!(
                    element.widget.kind(),
                    WidgetKind::NotificationListener { .. }
                );
            let reads_limits = matches!(
                element.widget.kind(),
                WidgetKind::LayoutBuilder {
                    constraint_dependent: true,
                    ..
                }
            );
            let name = match element.widget.written_name() {
                // Directionality, themes and components share its kind.
                "LayoutBuilder" if !reads_limits && !names.is_empty() => "a component",
                name => name,
            };
            // PageView and GridView are builders around the viewport they
            // configure: both are the one widget the application wrote.
            if is_wrapper
                && name != "Builder"
                && name != "NotificationListener"
                && name != "LayoutBuilder"
                && names.first() == Some(&name)
            {
                names.truncate(1);
            } else if names.is_empty() || source.is_some() || !is_builder {
                names.push(name);
            }
            if source.is_some() {
                break source;
            }
            current = element.parent;
        };
        if source.is_none() {
            names.truncate(NEAREST + 1);
        } else if names.len() > NEAREST + 1 {
            names.splice(2..names.len() - 1, ["…"]);
        }
        let mut names = names.into_iter();
        WidgetSite {
            name: names.next().unwrap_or("render object"),
            within: names.collect(),
            source,
        }
    }

    fn widget_name(&self, render: RenderObjectId) -> &'static str {
        self.widget_site(render).name
    }

    /// Wraps a layout failure on its way out of `render`'s layout. The
    /// innermost call explains it; the calls around it supply the widget that
    /// took a limit away.
    #[cold]
    #[inline(never)]
    pub(super) fn explain_layout_error(
        &self,
        render: RenderObjectId,
        constraints: Constraints,
        error: TreeError,
    ) -> TreeError {
        let mut error = match error {
            TreeError::Layout(error) => error,
            cause @ (TreeError::UnboundedFlex { .. }
            | TreeError::UnboundedViewport(_)
            | TreeError::UnboundedPreviewLayout { .. }
            | TreeError::LayoutDiagnostics(_)
            | TreeError::InvalidWidgetConfiguration { .. }) => {
                return TreeError::Layout(Box::new(self.layout_error(render, constraints, cause)));
            }
            // The tree itself is wrong, not one widget's layout.
            other => return other,
        };
        if let Some(search) = &mut error.search {
            if limit(constraints, search.axis).is_infinite() {
                search.child = render;
            } else {
                let LimitSearch { axis, child } = *search;
                error.search = None;
                error.unlimited_by = Some(self.widget_site(render));
                error.fix = Some(self.limit_fix(error.render, render, child, axis));
            }
        }
        TreeError::Layout(error)
    }

    fn layout_error(
        &self,
        render: RenderObjectId,
        constraints: Constraints,
        cause: TreeError,
    ) -> LayoutError {
        let fills = |axis| {
            let extent = extent_name(axis);
            format!("it fills its {extent}, but the {extent} is unlimited")
        };
        let mut fix = None;
        let (problem, axis) = match &cause {
            TreeError::UnboundedFlex {
                dimension,
                child_index,
                ..
            } => {
                let child = self
                    .renders
                    .get(render.0)
                    .and_then(|node| node.children.get(*child_index))
                    .map_or_else(String::new, |&child| {
                        format!(" ({})", self.widget_site(child))
                    });
                let axis = if *dimension == "width" {
                    Axis::Horizontal
                } else {
                    Axis::Vertical
                };
                (
                    format!(
                        "children[{child_index}]{child} fills the rest of the {dimension}, \
                         but the {dimension} is unlimited"
                    ),
                    Some(axis),
                )
            }
            TreeError::UnboundedViewport(error) => {
                (fills(error.unbounded_axis), Some(error.unbounded_axis))
            }
            TreeError::UnboundedPreviewLayout { dimension, .. } => {
                let axis = if *dimension == "height" {
                    Axis::Vertical
                } else {
                    Axis::Horizontal
                };
                (fills(axis), Some(axis))
            }
            TreeError::LayoutDiagnostics(error) => {
                #[cfg(debug_assertions)]
                let misplaced = self.parent_data_problem(render);
                // Release builds do not check it.
                #[cfg(not(debug_assertions))]
                let misplaced: Option<(String, String)> = None;
                let list_body = self.renders.get(render.0).and_then(|node| {
                    let RenderKind::ListBody { direction } = node.object.kind() else {
                        return None;
                    };
                    Some(direction.axis())
                });
                if let Some(axis) = list_body {
                    if limit(constraints, axis).is_infinite() {
                        let across = match axis {
                            Axis::Horizontal => Axis::Vertical,
                            Axis::Vertical => Axis::Horizontal,
                        };
                        (fills(across), Some(across))
                    } else {
                        fix = Some(
                            "put the ListBody in a SingleChildScrollView, or use Column or Row"
                                .to_owned(),
                        );
                        let extent = extent_name(axis);
                        (
                            format!("it needs an unlimited {extent}, but the {extent} is limited"),
                            None,
                        )
                    }
                } else if let Some((problem, advice)) = misplaced {
                    fix = Some(advice);
                    (problem, None)
                } else {
                    let (hints, facts): (Vec<_>, Vec<_>) = error
                        .diagnostics()
                        .iter()
                        .partition(|part| part.level() == DiagnosticLevel::Hint);
                    let join = |parts: Vec<&incular_core::ErrorDiagnostic>| {
                        let parts: Vec<_> = parts.iter().map(ToString::to_string).collect();
                        parts.join(" ")
                    };
                    fix = (!hints.is_empty()).then(|| join(hints));
                    (join(facts), None)
                }
            }
            TreeError::InvalidWidgetConfiguration { widget, reason } => (
                reason.clone(),
                match *widget {
                    "OverflowBar" => Some(Axis::Horizontal),
                    // One limit is enough for the first; the second needs
                    // both and is told about them one at a time.
                    "AspectRatio" | "TwoDimensionalViewport" => unlimited_axis(constraints),
                    // The others only happen to be laid out without a limit.
                    _ => None,
                },
            ),
            other => (other.to_string(), None),
        };
        if let Some(axis) = axis {
            fix = Some(self.size_fix(render, axis));
        }
        LayoutError {
            render,
            widget: self.widget_site(render),
            constraints,
            problem,
            unlimited_by: None,
            fix,
            cause,
            search: axis.map(|axis| LimitSearch {
                axis,
                child: render,
            }),
        }
    }

    /// `the ListView`, or `children[2]` for a component, which has no name.
    fn child_name(&self, parent: RenderObjectId, child: RenderObjectId) -> String {
        let index = || {
            let children = &self.renders.get(parent.0)?.children;
            children.iter().position(|&id| id == child)
        };
        match self.widget_name(child) {
            "Builder" | "LayoutBuilder" => index().map_or_else(
                || "the child".to_owned(),
                |index| format!("children[{index}]"),
            ),
            name => format!("the {name}"),
        }
    }

    /// The flex of an `Expanded`, `Flexible` or `Spacer`, also when a
    /// component returns it. None for any other child.
    fn flex_factor(&self, child: RenderObjectId) -> Option<u32> {
        let mut current = child;
        loop {
            let node = self.renders.get(current.0)?;
            match node.object.kind() {
                RenderKind::Flexible { flex, .. } => return Some(*flex),
                RenderKind::LayoutBuilder | RenderKind::AnimationTicker { .. } => {
                    current = *node.children.first()?;
                }
                _ => return None,
            }
        }
    }

    fn size_fix(&self, render: RenderObjectId, axis: Axis) -> String {
        let extent = extent_name(axis);
        let name = self.widget_name(render);
        format!("give the {name} a {extent}, for example with SizedBox::new().{extent}(..)")
    }

    /// How to give `failed` a limit again. `source` lays `child` out without
    /// one, and `failed` is `child` or inside it.
    fn limit_fix(
        &self,
        failed: RenderObjectId,
        source: RenderObjectId,
        child: RenderObjectId,
        axis: Axis,
    ) -> String {
        let kind = |id: RenderObjectId| self.renders.get(id.0).map(|node| node.object.kind());
        let name = self.widget_name(failed);
        let extent = extent_name(axis);
        let shrinks = matches!(name, "ListView" | "GridView" | "CustomScrollView")
            && matches!(kind(failed), Some(RenderKind::SliverViewport { config })
                if config.axis == axis && !config.shrink_wrap);
        match kind(source) {
            Some(RenderKind::Flex { .. }) => {
                let is_flexible = self.flex_factor(child).is_some();
                let child = self.child_name(source, child);
                let source = self.widget_name(source);
                let mut fix = if is_flexible {
                    format!("give {child} a flex above 0 to fill the rest of the {source}")
                } else if child.strip_prefix("the ") == Some(source) {
                    format!("wrap the inner {source} in Expanded to fill the rest of the outer one")
                } else {
                    format!("wrap {child} in Expanded to fill the rest of the {source}")
                };
                if shrinks {
                    let _ = write!(
                        fix,
                        ", or set shrink_wrap(true) on the {name} if it is short"
                    );
                }
                fix
            }
            Some(RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. }) if shrinks => {
                format!(
                    "scroll once: put everything in one CustomScrollView as slivers, \
                     or set shrink_wrap(true) on the {name} if it is short"
                )
            }
            Some(RenderKind::Scroll { .. } | RenderKind::SliverViewport { .. })
                if matches!(kind(failed), Some(RenderKind::Flex { .. })) =>
            {
                format!(
                    "remove the Expanded, Flexible or Spacer, because nothing is left to fill \
                     inside a scroll view, or give the {name} a {extent} with SizedBox"
                )
            }
            _ => self.size_fix(failed, axis),
        }
    }
}

#[cfg(debug_assertions)]
impl WidgetTree {
    /// Explains content that does not fit a `Row`, `Column` or `Flex`.
    /// `amount` is the first line's "20 pixels on the right".
    pub(super) fn explain_flex_overflow(
        &self,
        render: RenderObjectId,
        axis: Axis,
        amount: &str,
    ) -> String {
        let mut text = self.overflow_header(render, axis, amount);
        let Some(node) = self.renders.get(render.0) else {
            return text;
        };
        let name = self.widget_name(render);
        let extent = extent_name(axis);
        let largest = node
            .children
            .iter()
            .enumerate()
            .filter(|&(_, &child)| self.flex_factor(child).unwrap_or(0) == 0)
            .filter_map(|(index, &child)| {
                let node = self.renders.get(child.0)?;
                Some((index, child, axis.main_extent(node.size)))
            })
            .max_by(|left, right| left.2.total_cmp(&right.2));
        let mut alternative = if axis.is_horizontal() {
            format!("replace the {name} with Wrap to continue on a new line")
        } else {
            format!("put the {name} in a SingleChildScrollView")
        };
        // Neither lays out a child that fills the space that is left.
        let fills = node
            .children
            .iter()
            .any(|&child| self.flex_factor(child).is_some_and(|flex| flex > 0));
        if fills {
            alternative =
                format!("remove every Expanded, Flexible and Spacer in it and {alternative}");
        }
        let Some((index, child, size)) = largest.filter(|(_, _, size)| *size > 0.) else {
            let _ = write!(text, "\n  fix: reduce the spacing, or {alternative}");
            return text;
        };
        let _ = write!(
            text,
            "\n  largest child: children[{index}] ({}), {extent} {}",
            self.widget_site(child),
            pixels(size)
        );
        let reason = if axis.is_horizontal() && self.shows_text(child) {
            "so its text wraps"
        } else {
            "so it takes only the space that is left"
        };
        let fix = if self.flex_factor(child).is_some() {
            format!("give children[{index}] a flex above 0")
        } else {
            format!("wrap children[{index}] in Expanded")
        };
        let _ = write!(text, "\n  fix: {fix} {reason}, or {alternative}");
        text
    }

    /// Explains a child larger than the `UnconstrainedBox` around it.
    pub(super) fn explain_constraint_overflow(
        &self,
        render: RenderObjectId,
        amount: &str,
    ) -> String {
        let mut text = self.overflow_header(render, Axis::Horizontal, amount);
        let _ = write!(
            text,
            "\n  fix: make the child smaller, or cut it off with clip_behavior(Clip::HardEdge)"
        );
        text
    }

    fn overflow_header(&self, render: RenderObjectId, axis: Axis, amount: &str) -> String {
        let mut text = format!("{} overflowed by {amount}.", self.widget_site(render));
        let Some(node) = self.renders.get(render.0) else {
            return text;
        };
        if let Some(constraints) = node.constraints {
            let _ = write!(text, "\n  received: {}", describe_constraints(constraints));
            if let Some(site) = self.limiting_ancestor(render, axis) {
                let _ = write!(text, "\n  limited by: {site}");
            }
        }
        text
    }

    /// The ancestor that took most of the space away, unless none took much.
    fn limiting_ancestor(&self, render: RenderObjectId, axis: Axis) -> Option<WidgetSite> {
        // Padding and the like are not worth naming.
        const NOTABLE: f32 = 0.75;
        let mut inner = limit(self.renders.get(render.0)?.constraints?, axis);
        let mut found = None;
        let mut smallest = NOTABLE;
        let mut current = self.renders.get(render.0)?.parent;
        while let Some(id) = current {
            let node = self.renders.get(id.0)?;
            let outer = limit(node.constraints?, axis);
            let kept = inner / outer;
            if inner.is_finite() && kept < smallest {
                smallest = kept;
                found = Some(id);
            }
            inner = outer;
            current = node.parent;
        }
        found.map(|id| self.widget_site(id))
    }

    /// Whether a widget is text, perhaps with padding or a gesture around it.
    fn shows_text(&self, render: RenderObjectId) -> bool {
        let mut current = render;
        while let Some(node) = self.renders.get(current.0) {
            if matches!(
                node.object.kind(),
                RenderKind::Text { .. } | RenderKind::SelectableText { .. }
            ) {
                return true;
            }
            let [child] = node.children.as_slice() else {
                break;
            };
            current = *child;
        }
        false
    }
}
