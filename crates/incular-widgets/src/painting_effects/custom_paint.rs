//! Renderer-independent custom painting contract.

use std::{
    any::{Any, type_name},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_core::{
    DiagnosticLevel, ErrorDescription, ErrorDiagnostic, FlutterError, FlutterErrorDetails, Offset,
    Rect, Size,
};
use incular_rendering::{DisplayList, PaintCommand, PictureCacheHints};

use crate::Semantics;
use crate::tree::Key;

/// Flutter's `CustomPainterSemantics` (`rendering/custom_paint.dart`): one
/// region of a painting that assistive technology sees as its own node.
///
/// `semantics` carries the region's properties; build it with
/// `Semantics::builder()` and leave its child unset, since the region has
/// no widget content.
#[derive(Clone)]
pub struct CustomPainterSemantics {
    rect: Rect,
    key: Option<Key>,
    semantics: Semantics,
}

impl CustomPainterSemantics {
    /// A region covering `rect`, in the painter's coordinates.
    #[must_use]
    pub fn new(rect: Rect, semantics: Semantics) -> Self {
        Self {
            rect,
            key: None,
            semantics: semantics.into_custom_painter_region(),
        }
    }

    /// Flutter `key`: keeps the region's node across rebuilds when the
    /// region list changes order.
    #[must_use]
    pub fn key(mut self, key: impl Into<Key>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The region, in the painter's coordinates.
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub(crate) fn into_parts(self) -> (Rect, Option<Key>, Semantics) {
        (self.rect, self.key, self.semantics)
    }
}

impl std::fmt::Debug for CustomPainterSemantics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomPainterSemantics")
            .field("rect", &self.rect)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Flutter's `SemanticsBuilderCallback`: the semantic regions of a painting
/// at its laid-out size.
pub type SemanticsBuilder = Rc<dyn Fn(Size) -> Vec<CustomPainterSemantics>>;

/// A delegate that produces custom display-list drawing commands.
pub trait CustomPainter {
    /// Draws visual content into `canvas` bounds.
    fn paint(&self, size: incular_core::Size) -> DisplayList;
    /// Decides whether a repaint is required when compared to a previous painter instance.
    fn should_repaint(&self, old: &Self) -> bool
    where
        Self: Sized;
    /// Tests a point in the painter's local coordinates. Returning `None`
    /// uses Flutter's default: a background painter accepts it, while a
    /// foreground painter leaves it to the child.
    fn hit_test(&self, _position: Offset) -> Option<bool> {
        None
    }

    /// An optional repaint source, like Flutter's painter Listenable.
    /// A notification repaints the mounted picture without rebuilding
    /// its widget, layout, or accessibility regions.
    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        None
    }

    /// Whether this replacement changes its accessibility regions. By
    /// default this follows `should_repaint`, but either can be independent.
    fn should_rebuild_semantics(&self, old: &Self) -> bool
    where
        Self: Sized,
    {
        self.should_repaint(old)
    }

    /// Flutter `semanticsBuilder`: the painting's semantic regions, or `None`
    /// (the default) when the painting has none. `CustomPaint` rebuilds the
    /// regions whenever it rebuilds or its size changes.
    fn semantics_builder(&self) -> Option<SemanticsBuilder> {
        None
    }
}

/// A type-erased painter retained by a `CustomPaint` widget.
///
/// Painting runs at the laid-out size, so the display list is produced at
/// paint time. Equality is identity; a changed delegate asks its own
/// `should_repaint` before the render object repaints.
#[derive(Clone)]
pub struct PainterDelegate(Rc<dyn PainterOperations>);

struct RetainedPainter<P> {
    painter: P,
    semantics: Option<SemanticsBuilder>,
    repaint_source: Option<incular_core::reactivity::DependencySource>,
}

trait PainterOperations {
    fn value(&self) -> &dyn Any;
    fn paint(&self, size: Size) -> DisplayList;
    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource>;
    fn hit_test(&self, position: Offset) -> Option<bool>;
    fn semantics_builder(&self) -> Option<SemanticsBuilder>;
    fn should_rebuild_semantics(&self, old: &dyn Any) -> bool;
    fn should_repaint(&self, old: &dyn Any) -> bool;
}

impl<P: CustomPainter + 'static> PainterOperations for RetainedPainter<P> {
    fn value(&self) -> &dyn Any {
        &self.painter
    }

    fn paint(&self, size: Size) -> DisplayList {
        paint_erased::<P>(&self.painter, size)
    }

    fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        self.repaint_source.clone()
    }

    fn hit_test(&self, position: Offset) -> Option<bool> {
        self.painter.hit_test(position)
    }

    fn semantics_builder(&self) -> Option<SemanticsBuilder> {
        self.semantics.clone()
    }

    fn should_rebuild_semantics(&self, old: &dyn Any) -> bool {
        should_rebuild_semantics_erased::<P>(&self.painter, old)
    }

    fn should_repaint(&self, old: &dyn Any) -> bool {
        should_repaint_erased::<P>(&self.painter, old)
    }
}

fn paint_erased<P: CustomPainter + 'static>(
    painter: &dyn Any,
    size: incular_core::Size,
) -> DisplayList {
    let Some(painter) = painter.downcast_ref::<P>() else {
        return DisplayList::default();
    };
    let painter_name = type_name::<P>()
        .rsplit("::")
        .next()
        .unwrap_or("CustomPainter");
    guarded_paint(painter_name, || painter.paint(size))
}

/// Runs application paint code, reporting a panic or an unbalanced canvas
/// scope as a paint error and painting nothing instead.
pub(crate) fn guarded_paint(
    painter_name: &str,
    paint: impl FnOnce() -> DisplayList,
) -> DisplayList {
    match catch_unwind(AssertUnwindSafe(paint)) {
        Ok(list) => match canvas_scope_violation(&list) {
            None => list,
            Some(violation) => {
                report_scope_violation(painter_name, violation);
                DisplayList::default()
            }
        },
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("custom painter panicked");
            FlutterError::report_error(&paint_error(format!(
                "The {painter_name} custom painter failed: {message}",
            )));
            DisplayList::default()
        }
    }
}

#[derive(Clone, Copy)]
enum ScopeViolation {
    ExtraSaves(usize),
    ExtraRestores(usize),
}

fn canvas_scope_violation(list: &DisplayList) -> Option<ScopeViolation> {
    match list.recording_scope_imbalance() {
        count if count < 0 => {
            return Some(ScopeViolation::ExtraRestores(count.unsigned_abs() as usize));
        }
        count if count > 0 => return Some(ScopeViolation::ExtraSaves(count as usize)),
        _ => {}
    }
    let mut depths = [0_usize; 6];
    let mut underflows = 0usize;
    for command in list.commands() {
        let (scope, opens) = match command {
            PaintCommand::PushTransform { .. } => (0, true),
            PaintCommand::PopTransform => (0, false),
            PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. } => (1, true),
            PaintCommand::PopClip => (1, false),
            PaintCommand::PushOpacity { .. } => (2, true),
            PaintCommand::PopOpacity => (2, false),
            PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PushCanvasLayer { .. }
            | PaintCommand::PushCanvasFilterLayer { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. } => (3, true),
            PaintCommand::PopEffect => (3, false),
            PaintCommand::PushSurfacePartition { .. } => (4, true),
            PaintCommand::PopSurfacePartition => (4, false),
            PaintCommand::PushSlot { .. } => (5, true),
            PaintCommand::PopSlot => (5, false),
            PaintCommand::Rect { .. }
            | PaintCommand::CanvasRect { .. }
            | PaintCommand::CanvasColor { .. }
            | PaintCommand::CanvasShader { .. }
            | PaintCommand::HardEdgeRect { .. }
            | PaintCommand::ClipBacking { .. }
            | PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::SolidVertices { .. }
            | PaintCommand::ColoredVertices { .. }
            | PaintCommand::GradientVertices { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::HardEdgePath { .. }
            | PaintCommand::FilteredPath { .. }
            | PaintCommand::Image { .. }
            | PaintCommand::TintedAtlasSprite { .. }
            | PaintCommand::LayerImage { .. }
            | PaintCommand::ExternalTexture { .. }
            | PaintCommand::GlyphRun { .. }
            | PaintCommand::ClearGlyphRun { .. }
            // A shared picture is balanced: it opens no scope it does not close.
            | PaintCommand::Picture { .. } => continue,
        };
        let depth = &mut depths[scope];
        if opens {
            *depth += 1;
        } else if *depth == 0 {
            underflows += 1;
        } else {
            *depth -= 1;
        }
    }
    // Even an underflow canceled by a later save crossed the recording
    // boundary: it might pop a clip or transform owned by another widget.
    if underflows != 0 {
        return Some(ScopeViolation::ExtraRestores(underflows));
    }
    let unclosed = depths.into_iter().sum();
    (unclosed != 0).then_some(ScopeViolation::ExtraSaves(unclosed))
}

#[cold]
fn paint_error(message: String) -> FlutterErrorDetails {
    FlutterErrorDetails::new(message)
        .library("rendering library")
        .context(ErrorDescription::new("during paint()"))
        .capture_native_stack()
}

#[cold]
fn report_scope_violation(painter: &str, violation: ScopeViolation) {
    let (count, saves) = match violation {
        ScopeViolation::ExtraSaves(count) => (count, true),
        ScopeViolation::ExtraRestores(count) => (count, false),
    };
    let times = if count == 1 { "time" } else { "times" };
    let (summary, hint) = if saves {
        (
            format!(
                "The {painter} custom painter called canvas.save() or canvas.saveLayer() at least {count} more {times} than it called canvas.restore().",
            ),
            "You must pair each call to save()/saveLayer() with a later matching call to restore().",
        )
    } else {
        (
            format!(
                "The {painter} custom painter called canvas.restore() {count} more {times} than it called canvas.save() or canvas.saveLayer().",
            ),
            "You should only call restore() if you first called save() or saveLayer().",
        )
    };
    FlutterError::report_error(&paint_error(summary).information_collector(move || {
        vec![
            ErrorDiagnostic::new(
                "This leaves the canvas in an inconsistent state and can result in broken display.",
                DiagnosticLevel::Info,
            ),
            ErrorDiagnostic::new(hint, DiagnosticLevel::Hint),
        ]
    }));
}

fn should_repaint_erased<P: CustomPainter + 'static>(new: &dyn Any, old: &dyn Any) -> bool {
    match (new.downcast_ref::<P>(), old.downcast_ref::<P>()) {
        (Some(new), Some(old)) => new.should_repaint(old),
        _ => true,
    }
}

fn should_rebuild_semantics_erased<P: CustomPainter + 'static>(
    new: &dyn Any,
    old: &dyn Any,
) -> bool {
    match (new.downcast_ref::<P>(), old.downcast_ref::<P>()) {
        (Some(new), Some(old)) => new.should_rebuild_semantics(old),
        _ => true,
    }
}

impl PainterDelegate {
    /// Retains a painter delegate. Its state and captured callbacks share
    /// one allocation rather than enlarging every render descriptor.
    #[must_use]
    pub fn new<P: CustomPainter + 'static>(painter: P) -> Self {
        let semantics = painter.semantics_builder();
        let repaint_source = painter.repaint_source();
        Self(Rc::new(RetainedPainter {
            painter,
            semantics,
            repaint_source,
        }))
    }

    /// Produces the display list for a laid-out size.
    #[must_use]
    pub(crate) fn paint(&self, size: Size) -> DisplayList {
        self.0.paint(size)
    }

    pub(crate) fn repaint_source(&self) -> Option<incular_core::reactivity::DependencySource> {
        self.0.repaint_source()
    }

    pub(crate) fn hit_test(&self, position: Offset) -> Option<bool> {
        self.0.hit_test(position)
    }

    /// The painter's semantics builder, read once when it was retained.
    #[must_use]
    pub(crate) fn semantics_builder(&self) -> Option<SemanticsBuilder> {
        self.0.semantics_builder()
    }

    pub(crate) fn should_rebuild_semantics_over(&self, old: &Self) -> bool {
        self.0.should_rebuild_semantics(old.0.value())
    }

    /// Flutter's `shouldRepaint` gate: whether this painter requires a repaint
    /// over `old`. A changed painter type always repaints.
    #[must_use]
    pub(crate) fn should_repaint_over(&self, old: &Self) -> bool {
        self.0.should_repaint(old.0.value())
    }
}

impl std::fmt::Debug for PainterDelegate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PainterDelegate").finish_non_exhaustive()
    }
}

impl PartialEq for PainterDelegate {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What a custom paint draws besides its painters. Few have one, so it is
/// kept out of line.
#[derive(Debug, PartialEq)]
pub struct FixedDrawing {
    pub(crate) list: DisplayList,
    /// The painted area, when it isn't the bounds of the list.
    pub(crate) bounds: Option<Rect>,
}

impl FixedDrawing {
    /// `None` if `list` neither draws nor has cache hints for the painters.
    pub(crate) fn of(list: DisplayList) -> Option<Rc<Self>> {
        let plain = list.is_empty() && list.picture_cache_hints() == PictureCacheHints::NONE;
        (!plain).then(|| Rc::new(Self { list, bounds: None }))
    }

    pub(crate) fn draws(&self) -> bool {
        !self.list.is_empty()
    }
}
