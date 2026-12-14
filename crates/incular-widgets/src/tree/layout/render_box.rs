//! Layout, dry measurement and baselines of application render boxes.

use super::intrinsics::IntrinsicKind;
use super::*;
use crate::render_box::{
    DryChildHost, DryLayoutUnavailable, IntrinsicDimension, LayoutChildHost, RenderBoxCell,
    RenderBoxChildren, RenderBoxDryChildren, RenderBoxLayout,
};
use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};
use incular_text::TextBaseline;

struct DryHost<'a> {
    tree: &'a WidgetTree,
    children: &'a [RenderObjectId],
}

fn dry_layout(tree: &WidgetTree, child: RenderObjectId, constraints: Constraints) -> Option<Size> {
    with_recursive_tree_stack(|| tree.dry_layout_size(child, constraints))
}

fn dry_baseline(
    tree: &WidgetTree,
    child: RenderObjectId,
    constraints: Constraints,
    baseline: TextBaseline,
) -> Option<Option<f32>> {
    with_recursive_tree_stack(|| {
        tree.dry_size_and_selected_baseline(child, constraints, Some(baseline))
            .map(|(_, baseline)| baseline)
    })
}

fn intrinsic(
    tree: &WidgetTree,
    child: RenderObjectId,
    dimension: IntrinsicDimension,
    extent: f32,
) -> Option<f32> {
    let (axis, kind) = match dimension {
        IntrinsicDimension::MinWidth => (Axis::Horizontal, IntrinsicKind::Min),
        IntrinsicDimension::MaxWidth => (Axis::Horizontal, IntrinsicKind::Max),
        IntrinsicDimension::MinHeight => (Axis::Vertical, IntrinsicKind::Min),
        IntrinsicDimension::MaxHeight => (Axis::Vertical, IntrinsicKind::Max),
    };
    with_recursive_tree_stack(|| tree.dry_intrinsic_extent(child, axis, kind, extent))
}

impl DryChildHost for DryHost<'_> {
    fn child_count(&self) -> usize {
        self.children.len()
    }

    fn dry_layout(&self, index: usize, constraints: Constraints) -> Option<Size> {
        dry_layout(self.tree, self.children[index], constraints)
    }

    fn dry_baseline(
        &self,
        index: usize,
        constraints: Constraints,
        baseline: TextBaseline,
    ) -> Option<Option<f32>> {
        dry_baseline(self.tree, self.children[index], constraints, baseline)
    }

    fn intrinsic(&self, index: usize, dimension: IntrinsicDimension, extent: f32) -> Option<f32> {
        intrinsic(self.tree, self.children[index], dimension, extent)
    }
}

struct LayoutHost<'a> {
    tree: &'a mut WidgetTree,
    children: &'a [RenderObjectId],
    error: Option<TreeError>,
}

impl DryChildHost for LayoutHost<'_> {
    fn child_count(&self) -> usize {
        self.children.len()
    }

    fn dry_layout(&self, index: usize, constraints: Constraints) -> Option<Size> {
        dry_layout(self.tree, self.children[index], constraints)
    }

    fn dry_baseline(
        &self,
        index: usize,
        constraints: Constraints,
        baseline: TextBaseline,
    ) -> Option<Option<f32>> {
        dry_baseline(self.tree, self.children[index], constraints, baseline)
    }

    fn intrinsic(&self, index: usize, dimension: IntrinsicDimension, extent: f32) -> Option<f32> {
        intrinsic(self.tree, self.children[index], dimension, extent)
    }
}

impl LayoutChildHost for LayoutHost<'_> {
    fn layout(&mut self, index: usize, constraints: Constraints) -> Size {
        let child = self.children[index];
        if self.error.is_some() {
            return Size::ZERO;
        }
        match self.tree.layout_render(child, constraints) {
            Ok(()) => {
                self.tree
                    .render_live(child, "render box child remains live")
                    .size
            }
            Err(error) => {
                self.error = Some(error);
                Size::ZERO
            }
        }
    }

    fn baseline(&self, index: usize, baseline: TextBaseline) -> Option<f32> {
        self.tree
            .renders
            .get(self.children[index].0)?
            .selected_baseline(baseline)
    }
}

fn busy(name: &'static str) -> TreeError {
    TreeError::InvalidWidgetConfiguration {
        widget: name,
        reason: "the render box was laid out while it was already running".to_owned(),
    }
}

fn size_diagnostic(name: &str, constraints: Constraints, size: Size) -> Option<FlutterError> {
    let finite = size.width.is_finite() && size.height.is_finite();
    let (summary, description) = if !finite {
        (
            format!("{name} object was given an infinite size during layout."),
            "This probably means that it is a render object that tries to be as big as \
             possible, but it was put inside another render object that allows its \
             children to pick their own size.",
        )
    } else if !(constraints.min_width() <= size.width
        && size.width <= constraints.max_width()
        && constraints.min_height() <= size.height
        && size.height <= constraints.max_height())
    {
        (
            format!("{name} does not meet its constraints."),
            "If you are not writing your own RenderBox subclass, then this is not your fault.",
        )
    } else {
        return None;
    };
    Some(
        FlutterError::try_from_parts([
            ErrorDiagnostic::new(summary, DiagnosticLevel::Summary),
            ErrorDiagnostic::new(format!("Constraints: {constraints}"), DiagnosticLevel::Info),
            ErrorDiagnostic::new(format!("Size: {size:?}"), DiagnosticLevel::Info),
            ErrorDiagnostic::new(description, DiagnosticLevel::Hint),
        ])
        .expect("render box size diagnostics lead with a summary"),
    )
}

/// A Dart `double?` as Flutter interpolates it.
#[cfg(debug_assertions)]
fn dart_double(value: Option<f32>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| format!("{value:?}"))
}

impl WidgetTree {
    /// Flutter's `RenderBox.layout` for an application render box.
    pub(super) fn layout_render_box(
        &mut self,
        id: RenderObjectId,
        cell: &RenderBoxCell,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        let name = cell.type_name();
        // Do not allocate a dependency vector for the usual proxy/leaf.
        let inline = [Cell::new(crate::render_box::ChildReads::default())];
        let many;
        let reads = if children.len() <= inline.len() {
            &inline[..children.len()]
        } else {
            many = vec![Cell::new(crate::render_box::ChildReads::default()); children.len()];
            &many
        };
        let mut sizes = vec![None; children.len()];
        let mut offsets = vec![Offset::ZERO; children.len()];
        let preview = self.preview_layout_active;
        let mut host = LayoutHost {
            tree: self,
            children,
            error: None,
        };
        let size = Self::run_preview_layout_callback(preview, || {
            cell.write(|render| {
                render.perform_layout(
                    constraints,
                    &mut RenderBoxChildren::new(&mut host, &mut sizes, reads, &mut offsets),
                )
            })
        })?
        .ok_or_else(|| busy(name))?;
        if let Some(error) = host.error {
            return Err(error);
        }
        if let Some(missing) = sizes.iter().position(Option::is_none) {
            return Err(TreeError::InvalidWidgetConfiguration {
                widget: name,
                reason: format!("performLayout did not lay out child {missing}"),
            });
        }
        if let Some(error) = size_diagnostic(name, constraints, size) {
            return Err(TreeError::LayoutDiagnostics(error));
        }
        let sizes = sizes.into_iter().flatten().collect::<Vec<_>>();
        let baseline_of = |index: usize, baseline: TextBaseline| {
            self.renders
                .get(children[index].0)?
                .selected_baseline(baseline)
        };
        let layout = RenderBoxLayout::new(size, &sizes, reads, &offsets, &baseline_of);
        let (alphabetic, ideographic) = cell
            .read(|render| {
                (
                    render.compute_distance_to_actual_baseline(TextBaseline::Alphabetic, &layout),
                    render.compute_distance_to_actual_baseline(TextBaseline::Ideographic, &layout),
                )
            })
            .ok_or_else(|| busy(name))?;
        #[cfg(debug_assertions)]
        if self.debug_check_intrinsic_sizes {
            self.verify_dry_baselines(cell, children, constraints, [alphabetic, ideographic]);
        }
        // Commit only after both layout and baseline callbacks succeeded.
        for (&child, read) in children.iter().zip(reads) {
            self.render_live_mut(child, "laid out child remains live")
                .parent_reads = read.get();
        }
        self.render_live_mut(id, "render box remains live")
            .set_baseline_metrics(alphabetic, ideographic);
        // The box's own picture can depend on anything its layout computed.
        self.mark_render_paint(id);
        Ok((size, offsets.into_iter().collect()))
    }

    /// Flutter's `_debugVerifyDryBaselines`: an available dry baseline at
    /// the layout's constraints must equal the actual one.
    #[cfg(debug_assertions)]
    fn verify_dry_baselines(
        &self,
        cell: &RenderBoxCell,
        children: &[RenderObjectId],
        constraints: Constraints,
        actual: [Option<f32>; 2],
    ) {
        use incular_core::FlutterErrorDetails;
        let name = cell.type_name();
        for (baseline, real) in [TextBaseline::Alphabetic, TextBaseline::Ideographic]
            .into_iter()
            .zip(actual)
        {
            let Some(Ok(dry)) = self.render_box_dry_baseline(cell, children, constraints, baseline)
            else {
                continue;
            };
            if dry == real {
                continue;
            }
            let label = match baseline {
                TextBaseline::Alphabetic => "TextBaseline.alphabetic",
                TextBaseline::Ideographic => "TextBaseline.ideographic",
            };
            let description = match (dry, real) {
                (None, Some(value)) | (Some(value), None) => {
                    let (null, non_null) = if dry.is_none() {
                        ("computeDryBaseline", "computeDistanceToActualBaseline")
                    } else {
                        ("computeDistanceToActualBaseline", "computeDryBaseline")
                    };
                    format!(
                        "The {null} method returned null while the {non_null} returned a non-null {label} of {value:?}. Did you forget to implement {null} for {name}?"
                    )
                }
                _ => format!(
                    "The computeDryBaseline method returned {},\nwhile the computeDistanceToActualBaseline method returned {}.",
                    dart_double(dry),
                    dart_double(real)
                ),
            };
            let error = FlutterError::try_from_parts([
                ErrorDiagnostic::new(
                    format!(
                        "The {label} location returned by {name}.computeDistanceToActualBaseline differs from the baseline location computed by computeDryBaseline."
                    ),
                    DiagnosticLevel::Summary,
                ),
                ErrorDiagnostic::new(description, DiagnosticLevel::Info),
                ErrorDiagnostic::new(
                    format!("The constraints used were {constraints}."),
                    DiagnosticLevel::Info,
                ),
            ])
            .expect("dry baseline diagnostics lead with a summary");
            // Flutter throws at the first inconsistent baseline.
            FlutterError::report_error(
                &FlutterErrorDetails::from_flutter_error(error).library("rendering library"),
            );
            return;
        }
    }

    /// Flutter's `computeDryLayout` on an application render box, constrained.
    pub(super) fn render_box_dry_layout(
        &self,
        cell: &RenderBoxCell,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Option<Size> {
        let host = DryHost {
            tree: self,
            children,
        };
        cell.read(|render| {
            RenderBoxDryChildren::run(&host, |children| {
                render.compute_dry_layout(constraints, children)
            })
        })??
        .ok()
        .map(|size| constraints.constrain(size))
    }

    /// Flutter's `computeDryBaseline` on an application render box: `None`
    /// when a child could not answer, otherwise the box's own answer.
    pub(super) fn render_box_dry_baseline(
        &self,
        cell: &RenderBoxCell,
        children: &[RenderObjectId],
        constraints: Constraints,
        baseline: TextBaseline,
    ) -> Option<Result<Option<f32>, DryLayoutUnavailable>> {
        let host = DryHost {
            tree: self,
            children,
        };
        cell.read(|render| {
            RenderBoxDryChildren::run(&host, |children| {
                render.compute_dry_baseline(constraints, baseline, children)
            })
        })?
    }

    /// Flutter's intrinsic dimension getters on an application render box.
    pub(super) fn render_box_intrinsic(
        &self,
        cell: &RenderBoxCell,
        children: &[RenderObjectId],
        axis: Axis,
        kind: IntrinsicKind,
        cross: f32,
    ) -> Option<f32> {
        let host = DryHost {
            tree: self,
            children,
        };
        cell.read(|render| {
            RenderBoxDryChildren::run(&host, |children| match (axis, kind) {
                (Axis::Horizontal, IntrinsicKind::Min) => {
                    render.compute_min_intrinsic_width(cross, children)
                }
                (Axis::Horizontal, IntrinsicKind::Max) => {
                    render.compute_max_intrinsic_width(cross, children)
                }
                (Axis::Vertical, IntrinsicKind::Min) => {
                    render.compute_min_intrinsic_height(cross, children)
                }
                (Axis::Vertical, IntrinsicKind::Max) => {
                    render.compute_max_intrinsic_height(cross, children)
                }
            })
        })?
    }

    /// Whether a debug frame checks that application render boxes report
    /// the same dry and actual baselines, Flutter's `debugCheckIntrinsicSizes`.
    #[must_use]
    pub fn debug_check_intrinsic_sizes(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.debug_check_intrinsic_sizes
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Enables Flutter's `debugCheckIntrinsicSizes` for later layouts in a
    /// debug build. Returns whether the setting changed; release builds
    /// never check and return false.
    pub fn set_debug_check_intrinsic_sizes(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            std::mem::replace(&mut self.debug_check_intrinsic_sizes, enabled) != enabled
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = enabled;
            false
        }
    }
}
