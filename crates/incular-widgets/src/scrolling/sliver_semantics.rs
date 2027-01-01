//! Flutter's `SliverSemantics` and `SliverEnsureSemantics`
//! (`widgets/sliver.dart`, `widgets/basic.dart`).
//!
//! A viewport's sliver children are siblings of one retained element, so a
//! sliver has no element of its own to carry a semantic node. A semantics
//! sliver therefore adds an anchor child that covers the sliver's scroll
//! extent and carries the annotations; the semantics pass places the
//! sliver's other children under the anchor's node.

use std::any::Any;

use super::*;
use crate::{Semantics, tree::Key};

/// Reserve high local ids for annotation anchors, independent of the
/// sliver path in the high half. Depth zero keeps the existing identity;
/// each same-sliver wrapper below it uses the next lower value.
const ANCHOR: u64 = u32::MAX as u64;
const DEEPEST_ANCHOR: u64 = ANCHOR - u16::MAX as u64;

fn anchor_ordinal(id: SliverChildId) -> Option<u64> {
    let local = id.0 & u32::MAX as u64;
    (local >= DEEPEST_ANCHOR).then_some(local)
}

/// Whether `id` is the anchor a [`SliverSemantics`] adds.
pub(crate) fn is_semantics_anchor(id: SliverChildId) -> bool {
    anchor_ordinal(id).is_some()
}

/// Whether `child` was produced by the sliver whose anchor is `anchor`: the
/// anchor's scope path, outermost scope in the lowest byte, is a suffix of
/// the child's.
pub(crate) fn in_semantics_group(anchor: SliverChildId, child: SliverChildId) -> bool {
    let path = anchor.0 >> 32;
    let child_path = child.0 >> 32;
    if child_path == path
        && let (Some(parent), Some(child)) = (anchor_ordinal(anchor), anchor_ordinal(child))
    {
        // Same-path annotation wrappers form a chain, not sibling anchors.
        return child < parent;
    }
    let bits = 64 - path.leading_zeros();
    let width = bits.div_ceil(8) * 8;
    let mask = if width >= 64 {
        u64::MAX
    } else {
        (1_u64 << width) - 1
    };
    child != anchor && child_path & mask == path
}

/// Flutter's `SliverSemantics`: annotates a sliver with one semantic node
/// whose children are the sliver's children. The node takes the
/// `semantics` properties; its child is ignored.
pub struct SliverSemantics {
    semantics: Rc<dyn Fn() -> Semantics>,
    sliver: Box<dyn Sliver>,
    key: Option<Key>,
    exclude_semantics: bool,
}

impl SliverSemantics {
    #[must_use]
    pub fn new(semantics: impl Fn() -> Semantics + 'static, sliver: impl Sliver + 'static) -> Self {
        Self {
            semantics: Rc::new(semantics),
            sliver: Box::new(sliver),
            key: None,
            exclude_semantics: false,
        }
    }

    /// Evaluates the current descriptor's heading and validity metadata.
    /// For the last render snapshot, query the laid-out render sliver.
    #[must_use]
    pub fn annotation_metadata(&self) -> incular_semantics::SemanticAnnotationMetadata {
        (self.semantics)().annotation_metadata()
    }

    /// Gives a retained identity to the semantic boundary, including
    /// when it moves in or out of another sliver annotation.
    #[must_use]
    pub fn key(mut self, key: impl Into<Key>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Keep the sliver's own annotation but omit all descendant annotations,
    /// without changing layout, paint, or pointer dispatch.
    #[must_use]
    pub fn exclude_semantics(mut self, exclude: bool) -> Self {
        self.exclude_semantics = exclude;
        self
    }
}

impl Sliver for SliverSemantics {
    fn build(&self, controller: &ScrollController) -> Widget {
        let child = self.sliver.build(controller);
        let child = if self.exclude_semantics {
            child.exclude_semantics()
        } else {
            child
        };
        let widget: Widget = (self.semantics)().with_child(child).into();
        if let Some(key) = &self.key {
            widget.with_key(key.clone())
        } else {
            widget
        }
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(SemanticsRenderSliver {
            inner: RefCell::new(self.sliver.create_render_sliver(controller, axis, reverse)),
            semantics: self.semantics.clone(),
            key: self.key.clone(),
            exclude_semantics: self.exclude_semantics,
            metadata: None,
        })
    }
}

pub(super) struct SemanticsRenderSliver {
    inner: RefCell<Box<dyn RenderSliver>>,
    semantics: Rc<dyn Fn() -> Semantics>,
    key: Option<Key>,
    exclude_semantics: bool,
    metadata: Option<incular_semantics::SemanticAnnotationMetadata>,
}

impl super::layout::SingleInnerSliver for SemanticsRenderSliver {
    fn inner_cell(&mut self) -> &RefCell<Box<dyn RenderSliver>> {
        &self.inner
    }
}

impl RenderSliver for SemanticsRenderSliver {
    fn visit_item_slivers(
        &self,
        place: super::ItemSliverPlace,
        visit: &mut dyn FnMut(&Rc<super::ItemSliver>, super::ItemSliverPlace),
    ) {
        self.inner.borrow().visit_item_slivers(place, visit);
    }

    fn packed_grids(&self, out: &mut Vec<super::PackedGridReport>) {
        self.inner.borrow().packed_grids(out);
    }

    fn has_open_trailing_extent(&self) -> bool {
        self.inner.borrow().has_open_trailing_extent()
    }

    fn append_padding_hit_path(
        &self,
        child: SliverChildId,
        path: &mut Vec<super::SliverPaddingExtents>,
    ) {
        if let Ok(inner) = self.inner.try_borrow() {
            inner.append_padding_hit_path(child, path);
        }
    }

    fn semantic_annotation_metadata(
        &self,
    ) -> Option<incular_semantics::SemanticAnnotationMetadata> {
        self.metadata
    }

    fn reveal_child(
        &mut self,
        child: SliverChildId,
        rect: Rect,
        options: &ShowOnScreen,
    ) -> Option<Rect> {
        self.inner.get_mut().reveal_child(child, rect, options)
    }

    fn update_child_retention(
        &mut self,
        child: SliverChildId,
        grid_tile: Option<usize>,
        source: super::SliverKeepAliveSource,
        keep_alive: bool,
    ) -> bool {
        !is_semantics_anchor(child)
            && self
                .inner
                .borrow_mut()
                .update_child_retention(child, grid_tile, source, keep_alive)
    }

    fn scroll_layout_dependency(&self) -> SliverScrollDependency {
        self.inner.borrow().scroll_layout_dependency()
    }

    fn perform_layout(&mut self, constraints: SliverConstraints) -> SliverLayout {
        let mut layout = self.inner.borrow_mut().perform_layout(constraints);
        let extent = layout.geometry.scroll_extent.max(0.);
        let semantics = (self.semantics)();
        self.metadata = Some(semantics.annotation_metadata());
        let block_user_actions = semantics.blocks_user_actions();
        for child in &mut layout.children {
            if self.exclude_semantics {
                child.widget = child.widget.clone().exclude_semantics();
            }
            if block_user_actions {
                // The grouped child renders beside the annotation anchor,
                // so carry its suppression along the real ancestor path.
                child.widget = child.widget.clone().with_blocked_semantic_user_actions();
            }
            if child.id.0 >> 32 == 0 && is_semantics_anchor(child.id) {
                // Proxies can nest without introducing an indexed sliver
                // scope. Shift only those direct anchor ids: regular box
                // children and anchors beneath groups must retain theirs.
                assert!(
                    child.id.0 > DEEPEST_ANCHOR,
                    "sliver annotation nesting exceeds the reserved id range"
                );
                child.id.0 -= 1;
            }
        }
        let mut anchor: Widget = semantics.with_child(crate::SizedBox::expand()).into();
        if let Some(key) = &self.key {
            anchor = anchor.with_key(key.clone());
        }
        // The anchor covers the whole sliver behind its children, so its
        // bounds are the sliver's and it neither paints nor takes hits.
        layout.children.insert(
            0,
            SliverChildLayout {
                id: SliverChildId(ANCHOR),
                widget: anchor,
                semantic_index: None,
                offset: 0.,
                cross_offset: 0.,
                constraints: sliver_child_constraints(
                    constraints.axis,
                    constraints.cross_axis_extent,
                    Some(extent),
                ),
                extent,
                placement: SliverChildPlacement::Flow,
            },
        );
        layout
    }

    fn child_count(&self) -> Option<usize> {
        self.inner.borrow().child_count()
    }

    fn invalidate_child_measurement(&mut self, child: SliverChildId) {
        if !is_semantics_anchor(child) {
            self.inner.borrow_mut().invalidate_child_measurement(child);
        }
    }

    fn set_child_extent(&mut self, child: SliverChildId, extent: f32) -> bool {
        !is_semantics_anchor(child) && self.inner.borrow_mut().set_child_extent(child, extent)
    }

    fn revision(&self) -> u64 {
        self.inner.borrow().revision()
    }

    fn tick(&mut self, now: Instant) -> bool {
        self.inner.borrow_mut().tick(now)
    }

    fn is_animating(&self) -> bool {
        self.inner.borrow().is_animating()
    }

    fn set_reduced_motion(&mut self, reduced: bool) {
        self.inner.borrow_mut().set_reduced_motion(reduced);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Flutter's `SliverEnsureSemantics`: keeps a sliver in the semantics tree
/// even while it is outside the viewport and its cache extent.
pub struct SliverEnsureSemantics {
    sliver: Box<dyn Sliver>,
}

impl SliverEnsureSemantics {
    #[must_use]
    pub fn new(sliver: impl Sliver + 'static) -> Self {
        Self {
            sliver: Box::new(sliver),
        }
    }
}

impl Sliver for SliverEnsureSemantics {
    fn build(&self, controller: &ScrollController) -> Widget {
        self.sliver.build(controller)
    }

    fn cross_axis_flex(&self) -> Option<usize> {
        self.sliver.cross_axis_flex()
    }

    fn build_with_config(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Widget {
        self.sliver.build_with_config(controller, axis, reverse)
    }

    fn create_render_sliver(
        &self,
        controller: &ScrollController,
        axis: Axis,
        reverse: bool,
    ) -> Box<dyn RenderSliver> {
        Box::new(WidgetWrapRenderSliver {
            inner: RefCell::new(self.sliver.create_render_sliver(controller, axis, reverse)),
            wrap: Rc::new(Widget::with_ensured_sliver_semantics),
            hidden: false,
        })
    }
}
