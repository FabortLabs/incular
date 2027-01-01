//! Display-list painting, compositing, hit testing, and scrollbar geometry.

use super::*;
use crate::advanced_scrolling::scrollbar_rect_contains;
use incular_semantics::SemanticAction;

mod behavior;
pub(super) mod snapshot;

use super::rendering::{image_fit_rects_scaled, image_repeat_destinations};
use super::text::{
    selection_rects, text_field_content_top, text_field_display_offset, with_text_field_display,
};

/// A zero-paint viewport keeps its laid-out children but submits none.
pub(super) fn children_hidden_by_empty_extent(node: &RenderNode) -> bool {
    match node.object.kind() {
        RenderKind::SliverViewport { config } => config.axis.main_extent(node.size) <= 0.,
        RenderKind::Flex { .. } => {
            // Flutter skips overflowing children of a zero-area RenderFlex,
            // independently of the configured overflow clip policy.
            (node.size.width <= 0. || node.size.height <= 0.)
                && node.object.layers.has_layout_overflow()
        }
        _ => false,
    }
}

/// The paintable subset. Hidden viewport, IndexedStack and paragraph
/// children keep retained state and pending paint until reattached.
pub(super) fn visible_paint_children(node: &RenderNode) -> &[RenderObjectId] {
    if children_hidden_by_empty_extent(node) {
        &[]
    } else if let Some(order) = node
        .ordered_paint_children()
        .or_else(|| node.inline_visible_children())
    {
        order
    } else if let Some(wheel) = node.wheel_state() {
        &wheel.front_facing_children
    } else if let RenderKind::IndexedStack { index, .. } = node.object.kind() {
        index
            .and_then(|slot| node.children.get(slot))
            .map(std::slice::from_ref)
            .unwrap_or_default()
    } else {
        &node.children
    }
}

type PopupSlot = (RenderObjectId, RenderObjectId);

/// The popups painting above one overlay entry, in their show order.
/// Layout groups these pairs by owner. Only visible entries are visited.
fn popups_for(slots: &[PopupSlot], entry: RenderObjectId) -> &[PopupSlot] {
    let start = slots.partition_point(|&(owner, _)| owner < entry);
    let tail = &slots[start..];
    &tail[..tail.partition_point(|&(owner, _)| owner == entry)]
}

/// Children from the top of the paint order down. Keep the walk borrowed
/// so a hit near the top of a large stack need not build the entire order.
enum HitChildren<'a> {
    Listed(&'a [RenderObjectId]),
    Viewport(&'a [RenderObjectId], &'a [usize]),
    Excluding(&'a [RenderObjectId], RenderObjectId),
    Overlay {
        entries: &'a [RenderObjectId],
        slots: &'a [PopupSlot],
        pending: Option<&'a [PopupSlot]>,
    },
}

impl HitChildren<'_> {
    fn contains(mut self, child: RenderObjectId) -> bool {
        match self {
            // Viewport slots are a permutation of the child list.
            Self::Listed(children) | Self::Viewport(children, _) => children.contains(&child),
            Self::Excluding(children, popup) => popup != child && children.contains(&child),
            Self::Overlay { .. } => self.any(|entry| entry == child),
        }
    }
}

impl Iterator for HitChildren<'_> {
    type Item = RenderObjectId;

    #[inline]
    fn next(&mut self) -> Option<RenderObjectId> {
        match self {
            Self::Listed(children) => children.split_off_last().copied(),
            Self::Viewport(children, slots) => loop {
                let &slot = slots.split_off_last()?;
                if let Some(&child) = children.get(slot) {
                    return Some(child);
                }
            },
            Self::Excluding(children, popup) => loop {
                let &child = children.split_off_last()?;
                if child != *popup {
                    return Some(child);
                }
            },
            Self::Overlay {
                entries,
                slots,
                pending,
            } => {
                let &entry = entries.last()?;
                let remaining = pending.get_or_insert_with(|| popups_for(slots, entry));
                if let Some(&(_, popup)) = remaining.split_off_last() {
                    return Some(popup);
                }
                *pending = None;
                entries.split_off_last().copied()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpanPointerHit {
    pub(super) element: ElementId,
    pub(super) span: MouseSpanTarget,
    raw_before: usize,
}

pub(super) struct ParagraphGestureHit {
    pub(super) owner: ElementId,
    pub(super) span: usize,
    pub(super) gesture: incular_text::TextSpanGesture,
}

pub(super) enum MouseHit<'a> {
    Region(ElementId),
    Span(&'a SpanPointerHit),
}

/// Both hit-test results for one pointer position, from one walk of the
/// retained tree: see [`WidgetTree::pointer_hit_test`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PointerHitTest {
    raw: Vec<ElementId>,
    pointer_spans: Vec<SpanPointerHit>,
    target: Option<RenderObjectId>,
    // Translucent siblings, scroll surfaces and pointer-only taps share
    // the ordinary arena.
    coincident_gestures: Vec<ElementId>,
}

/// A retained SliverPadding participant on a box's pointer hit path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverPaddingHit {
    /// Viewport owning this sliver.
    pub viewport: ElementId,
    /// Slot of the outermost sliver in that viewport.
    pub sliver_index: usize,
    pub padding: crate::SliverPaddingExtents,
}

impl PointerHitTest {
    /// The retained hit target: the render [`WidgetTree::hit_test`] returns
    /// for the same position.
    #[must_use]
    pub const fn target(&self) -> Option<RenderObjectId> {
        self.target
    }

    /// Literal rich-text spans under this point, frontmost first. A hit
    /// follows a grapheme's whole advance, not just its visible ink.
    /// Mouse cursors and callbacks are not required for a span to be hit.
    pub fn text_span_targets(&self) -> impl Iterator<Item = &incular_text::TextSpan> {
        self.pointer_spans.iter().map(|hit| hit.span.text_span())
    }

    pub(super) fn paragraph_gesture(
        &self,
        phase: incular_core::PointerPhase,
    ) -> Option<ParagraphGestureHit> {
        if phase != incular_core::PointerPhase::Down {
            return None;
        }
        let hit = self.pointer_spans.first()?;
        let gesture = hit
            .span
            .text_span()
            .gesture
            .as_ref()
            .filter(|gesture| gesture.has_handler())?;
        Some(ParagraphGestureHit {
            owner: hit.element,
            span: hit.span.index,
            gesture: gesture.clone(),
        })
    }

    pub(super) fn coincident_gestures(&self) -> &[ElementId] {
        &self.coincident_gestures
    }

    pub(super) fn mouse_hits(&self) -> impl Iterator<Item = MouseHit<'_>> {
        let mut raw = self.raw.iter().copied().enumerate();
        let mut region = raw.next();
        let mut spans = self
            .pointer_spans
            .iter()
            .filter(|hit| hit.span.annotation().is_some())
            .peekable();
        std::iter::from_fn(move || {
            if let Some(span) = spans.peek()
                && region.is_none_or(|(index, _)| span.raw_before <= index)
            {
                return spans.next().map(MouseHit::Span);
            }
            let (_, element) = region?;
            region = raw.next();
            Some(MouseHit::Region(element))
        })
    }

    /// Raw-input annotations in hit-test order, deepest/frontmost first.
    pub(super) fn raw(&self) -> &[ElementId] {
        &self.raw
    }
}

thread_local! {
    static SCROLL_VIEW_SCRATCH: std::cell::RefCell<Vec<RenderObjectId>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Owning iterator over scroll-view render ids that returns its buffer to
/// the thread-local pool when dropped.
pub(super) struct ScrollViewRenders {
    renders: Vec<RenderObjectId>,
    next: usize,
}

impl Iterator for ScrollViewRenders {
    type Item = RenderObjectId;
    fn next(&mut self) -> Option<RenderObjectId> {
        let render = self.renders.get(self.next).copied()?;
        self.next += 1;
        Some(render)
    }
}

impl Drop for ScrollViewRenders {
    fn drop(&mut self) {
        let mut renders = std::mem::take(&mut self.renders);
        renders.clear();
        let _ = SCROLL_VIEW_SCRATCH.try_with(|scratch| {
            let mut slot = scratch.borrow_mut();
            if slot.capacity() < renders.capacity() {
                *slot = renders;
            }
        });
    }
}

/// Whether a transient popup's raw hit result ends the search. An overlay
/// built from its layout info fills the view, so only its content counts:
/// a retained target or a raw annotation.
fn claims_overlay_hit(precise: bool, result: &RawHitResult) -> bool {
    if precise {
        result.content_hit
    } else {
        result.subtree_hit || !result.elements.is_empty()
    }
}

fn navigation_fence(kind: &WidgetKind) -> Option<&crate::internal::RouteInputFence> {
    let WidgetKind::RawInput { kind, .. } = kind else {
        return None;
    };
    let RawInputKind::MetaData { data, .. } = &**kind else {
        return None;
    };
    data.downcast_ref()
}

/// Whether a mounted route is temporarily absorbing hits before its rebuild.
fn stale_navigation_fence(kind: Option<&WidgetKind>) -> bool {
    kind.and_then(navigation_fence)
        .is_some_and(|fence| !fence.is_current())
}

/// Kinds whose hit-test behavior can claim their own bounds whatever their
/// children do.
fn claims_own_bounds(kind: Option<&WidgetKind>) -> bool {
    matches!(
        kind,
        Some(
            WidgetKind::Gesture { .. }
                | WidgetKind::Draggable { .. }
                | WidgetKind::DragTarget { .. }
                | WidgetKind::RawInput { .. }
                | WidgetKind::Scroll { .. }
                | WidgetKind::SliverViewport { .. }
                | WidgetKind::ListWheelScrollView { .. }
                | WidgetKind::TwoDimensionalScrollView { .. }
        )
    )
}

fn scroll_view_hit_policy(kind: Option<&WidgetKind>) -> Option<crate::HitTestBehavior> {
    match kind? {
        WidgetKind::Scroll {
            hit_test_behavior, ..
        } => Some(*hit_test_behavior),
        WidgetKind::SliverViewport { config } => Some(config.hit_test_behavior),
        WidgetKind::ListWheelScrollView { config } => Some(config.hit_test_behavior()),
        WidgetKind::TwoDimensionalScrollView { config } => Some(config.hit_test_behavior),
        _ => None,
    }
}

/// Kinds that paint a surface of their own and therefore hit themselves even
/// where their children miss, like Flutter's `RenderDecoratedBox`,
/// `RenderColoredBox`, `RenderCustomPaint`, `RenderParagraph` and
/// `RenderImage`. Layout and proxy wrappers (`Stack`, `Align`, `Padding`,
/// `SizedBox`, transforms, effects, ...) are not among them: with children
/// they are hit only through those children, so a full-size wrapper around
/// a small child never swallows taps meant for the siblings behind it.
fn paints_own_hit_surface(kind: Option<&WidgetKind>) -> bool {
    // A transparent `Box` is the layout placeholder of a childless
    // `SizedBox`, `ConstrainedBox` or `Container` (Flutter's childless
    // `RenderConstrainedBox`, which never hits itself). ColoredBox is
    // separately opaque to hit testing regardless of its paint alpha.
    if let Some(WidgetKind::Box { color, .. }) = kind {
        return color.alpha > 0;
    }
    matches!(
        kind,
        Some(
            WidgetKind::Shape { .. }
                | WidgetKind::CustomPaint { .. }
                | WidgetKind::Colored { .. }
                | WidgetKind::Decorated { .. }
                | WidgetKind::Button(_)
                | WidgetKind::Text { .. }
                | WidgetKind::SelectableText { .. }
                | WidgetKind::Image { .. }
                | WidgetKind::TextField(_)
        )
    )
}

// Flutter Size.contains is half-open at the lower and right edges.
fn half_open_hit(size: Size, local: Offset) -> bool {
    local.x >= 0.0 && local.y >= 0.0 && local.x < size.width && local.y < size.height
}

/// Whether the foreground painter of a custom paint takes the hit before the
/// child is asked (`RenderCustomPaint.hitTestChildren`).
fn foreground_painter_hit(kind: Option<&WidgetKind>, local: Offset) -> bool {
    matches!(
        kind,
        Some(WidgetKind::CustomPaint { foreground_painter: Some(painter), .. })
            if painter.hit_test(local) == Some(true)
    )
}

/// Whether a node whose bounds hold the point is hit itself once its
/// children declined it: only when its hit-test behavior claims its bounds
/// or it paints its own surface. A childless layout (an empty `Column`,
/// `Stack` or sized placeholder) is not hit, like Flutter's render boxes
/// whose `hitTestSelf` is false.
fn self_hit_after_children(
    kind: Option<&WidgetKind>,
    size: Size,
    local: Offset,
    direction: impl FnOnce() -> Option<TextDirection>,
) -> bool {
    if let Some(WidgetKind::CustomPaint {
        painter, drawing, ..
    }) = kind
    {
        return foreground_painter_hit(kind, local)
            || painter
                .as_ref()
                .map_or(drawing.as_ref().is_some_and(|it| it.draws()), |painter| {
                    painter.hit_test(local).unwrap_or(true)
                });
    }
    if let Some(WidgetKind::CustomLayout {
        delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(cell),
        ..
    }) = kind
    {
        // RenderBox.hitTest: the children declined, so ask hitTestSelf.
        return half_open_hit(size, local)
            && cell
                .read(|render| render.hit_test_self(local, size))
                .unwrap_or(false);
    }
    if let Some(WidgetKind::Decorated {
        hit_decoration: Some(decoration),
        ..
    }) = kind
    {
        // RenderDecoratedBox.hitTestSelf is geometry, not a content clip.
        // A child can still accept a point outside the painted shape.
        return decoration.hit_test(size, local, direction);
    }
    retained_self_hit(kind) && (claims_own_bounds(kind) || paints_own_hit_surface(kind))
}

#[derive(Default)]
pub(super) struct RawHitResult {
    elements: Vec<ElementId>,
    pointer_spans: Vec<SpanPointerHit>,
    coincident_gestures: Vec<ElementId>,
    /// A descendant already claimed exclusive tooltip hover. Other mouse
    /// annotations are unaffected.
    has_tooltip_annotation: bool,
    subtree_hit: bool,
    /// A render target accepted the hit, not just a layout box containing
    /// the point or a translucent annotation adding itself to the path.
    accepts_hit: bool,
    /// Something in the subtree was hit itself: a leaf, or a widget whose
    /// hit-test behavior claims its bounds. A container's bounds alone do
    /// not count.
    pub(super) content_hit: bool,
    blocks_siblings: bool,
}

/// Most ancestors pass through a single annotated path. Move its buffer
/// up the tree; only overlapping siblings need to concatenate their hits.
fn append_hits<T>(hits: &mut Vec<T>, child: Vec<T>) {
    if child.is_empty() {
        return;
    }
    if hits.is_empty() {
        *hits = child;
    } else {
        hits.extend(child);
    }
}

fn editable_pointer_annotation<'a>(
    node: &RenderNode,
    field: &'a TextFieldRender,
    local: Offset,
) -> Option<(&'a Arc<ParagraphMouseSpans>, usize)> {
    let spans = field.literal_spans.as_ref()?;
    if !half_open_hit(node.size, local)
        || field.obscure_text
        || !spans.is_current(&field.controller)
    {
        return None;
    }
    let state = node.text_field_state()?;
    let layout = node.text_layout()?;
    let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
    let top = text_field_content_top(
        field,
        node.size.height,
        layout.metrics.line_height,
        field.content_padding,
    );
    let content = Offset::new(
        local.x + scroll.x - field.content_padding.left,
        local.y + scroll.y - top,
    );
    let index = paragraph_pointer_annotation(node, &spans.hits.ranges, content)?;
    Some((&spans.hits, index))
}

fn paragraph_pointer_annotation(
    node: &RenderNode,
    ranges: &[ParagraphMouseRange],
    local: Offset,
) -> Option<usize> {
    let layout = node.text_layout()?;
    let row = layout
        .lines
        .partition_point(|line| line.top <= local.y)
        .checked_sub(1)?;
    let line = &layout.lines[row];
    let cluster = line
        .clusters
        .iter()
        .find(|span| span.left <= local.x && local.x < span.right)?;
    let byte = cluster.start as usize;
    if byte >= layout.retained_source_end() {
        return None;
    }
    let index = ranges.partition_point(|span| span.source.end <= byte);
    let range = ranges.get(index)?;
    if !range.source.contains(&byte) {
        return None;
    }

    // Paragraph hit-testing uses glyph bounds, not the whole line box.
    // In particular, inter-line spacing should not trigger the cursor.
    let (top, bottom) =
        layout
            .font_run_at(byte)
            .map_or((line.top, line.top + line.height), |run| {
                let top = line.baseline - run.caret_ascent;
                (top, top + run.caret_height)
            });
    (top <= local.y && local.y < bottom).then_some(index)
}

pub(super) fn is_repaint_boundary(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::RepaintBoundary
            | RenderKind::ConditionalRepaintBoundary { enabled: true }
            | RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. }
    )
}

pub(super) fn repaint_boundary_layer(node: &RenderNode) -> Option<incular_rendering::LayerId> {
    let layers = &node.object.layers;
    match node.object.kind() {
        RenderKind::RepaintBoundary
        | RenderKind::TwoDimensionalScrollView { .. }
        | RenderKind::TwoDimensionalViewport { .. } => Some(layers.root),
        RenderKind::ConditionalRepaintBoundary { enabled: true } => {
            layers.attachment.primary_layer()
        }
        _ => None,
    }
}

pub(super) fn effective_opacity(kind: &RenderKind) -> Option<f32> {
    let RenderKind::Opacity { alpha, controller } = kind else {
        return None;
    };
    Some(
        controller
            .as_ref()
            .map_or(*alpha, OpacityController::opacity),
    )
}

impl WidgetTree {
    /// Invalidates a composited layer without recording a new picture.
    /// A render without an active repaint boundary instead dirties its
    /// shared paint region, including any ordinary descendants.
    pub fn mark_composited_layer_update(&mut self, element: ElementId) -> Result<(), TreeError> {
        let render = self
            .render_id(element)
            .ok_or(TreeError::MissingElement(element))?;
        let node = self.render_live(render, "composited render must remain live");
        if repaint_boundary_layer(node).is_none() || node.dirty.contains(DirtyFlags::PAINT) {
            self.mark_paint(element)?;
            self.queue_proxy_repaint(render);
        }
        self.composited_layer_updates.insert(render);
        Ok(())
    }

    /// Whether a composited-layer refresh is pending for a live render.
    #[must_use]
    pub fn render_needs_composited_layer_update(&self, render: RenderObjectId) -> Option<bool> {
        self.renders.get(render.0)?;
        Some(self.composited_layer_updates.contains(&render))
    }

    fn flush_composited_layer_updates(&mut self) {
        let mut pending = std::mem::take(&mut self.composited_layer_updates);
        for id in pending.drain() {
            if let Some(node) = self.renders.get(id.0)
                && node.participates_in_paint()
                && let Some(layer) = repaint_boundary_layer(node)
            {
                self.compositor.mark_layer_needs_composition(layer);
            }
        }
        self.composited_layer_updates = pending;
    }

    /// Paints a runtime scene and checks Flutter's invalid nested and
    /// unresolved duplicate leader links in debug builds. Independent
    /// siblings still use the compositor's order-independent publication.
    pub fn try_paint(&mut self) -> Result<DisplayList, TreeError> {
        let (list, overlay_semantics) = self.paint_frame();
        if self.has_snapshot_platform_error() {
            return Err(TreeError::InvalidWidgetConfiguration {
                widget: "SnapshotWidget",
                reason: "SnapshotWidget used with a child that contains a PlatformView.".into(),
            });
        }
        if self.compositor.has_enclosed_linked_leader() {
            return Err(TreeError::LeaderAfterFollower);
        }
        if self.compositor.has_duplicate_leader_link() {
            return Err(TreeError::DuplicateLeaderLink);
        }
        overlay_semantics?;
        Ok(list)
    }

    /// Whether this view currently paints Flutter-style debug focus outlines.
    #[must_use]
    pub fn debug_paint_focus_boxes_enabled(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.debug_focus_boxes
                .as_ref()
                .is_some_and(|state| state.enabled)
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Toggles Flutter-style focus outlines in debug builds. Disabled by
    /// default; this never affects layout, focus or accessibility.
    pub fn set_debug_paint_focus_boxes(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if self
                .debug_focus_boxes
                .as_ref()
                .is_some_and(|state| state.enabled)
                != enabled
            {
                self.debug_focus_boxes
                    .get_or_insert_with(Box::default)
                    .enabled = enabled;
                return true;
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = enabled;
        false
    }

    /// Gets the box-decoration shadow-mask debug switch.
    #[must_use]
    pub fn debug_disable_box_shadow_blur(&self) -> bool {
        cfg!(debug_assertions)
            && self
                .dependency_root
                .read::<crate::painting_effects::DebugDisableBoxShadowBlur>()
                .is_some_and(|setting| setting.0)
    }

    /// Suppresses blur on BoxDecoration shadows in debug builds. Only
    /// mounted painters that read this switch are invalidated.
    pub fn set_debug_disable_box_shadow_blur(&mut self, disabled: bool) -> bool {
        if cfg!(debug_assertions) {
            self.dependency_root
                .set(crate::painting_effects::DebugDisableBoxShadowBlur(disabled))
        } else {
            false
        }
    }

    /// Gets the debug switch for physical elevation shadows.
    #[must_use]
    pub fn debug_disable_physical_shadows(&self) -> bool {
        cfg!(debug_assertions)
            && self
                .dependency_root
                .read::<crate::painting_effects::DebugDisablePhysicalShadows>()
                .is_some_and(|setting| setting.0)
    }

    /// Replaces physical shadows with hard strokes on the next debug frame.
    pub fn set_debug_disable_physical_shadows(&mut self, disabled: bool) -> bool {
        if cfg!(debug_assertions) {
            self.dependency_root
                .set(crate::painting_effects::DebugDisablePhysicalShadows(
                    disabled,
                ))
        } else {
            false
        }
    }

    /// Changes the debug scene's fractional opacity bypass without
    /// rebuilding, laying out, or repainting retained children.
    pub fn set_debug_disable_opacity_layers(&mut self, disabled: bool) -> bool {
        self.compositor.set_debug_disable_opacity_layers(disabled)
    }

    /// By-passes retained clip layers in the next debug scene without
    /// relayout or rerecording child pictures.
    pub fn set_debug_disable_clip_layers(&mut self, disabled: bool) -> bool {
        self.compositor.set_debug_disable_clip_layers(disabled)
    }

    /// Toggles paint diagnostics for active explicit clip shapes. The
    /// diagnostic outlines don't change hit testing or release rendering.
    pub fn set_debug_paint_clip_shapes(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if std::mem::replace(&mut self.debug_paint_clip_shapes, enabled) == enabled {
                return false;
            }
            self.invalidate_debug_clip_shapes();
            true
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = enabled;
            false
        }
    }

    /// Toggles debug padding rings for mounted boxes and padding slivers.
    /// This does not invalidate layout or apply to release painting.
    pub fn set_debug_paint_padding(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if std::mem::replace(&mut self.debug_paint_padding, enabled) == enabled {
                return false;
            }
            let targets: Vec<_> = self
                .renders
                .iter()
                .filter_map(|(id, node)| {
                    match node.object.kind() {
                        RenderKind::Padding { .. } => true,
                        RenderKind::SliverViewport { config } => {
                            // A scrolled-out padding may be back in view by now.
                            config.delegate.has_debug_padding_sources()
                                || node.object.layers.has_debug_foreground_picture()
                        }
                        _ => false,
                    }
                    .then_some(RenderObjectId(id))
                })
                .collect();
            for id in targets {
                self.refresh_debug_padding_target(id);
            }
            true
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = enabled;
            false
        }
    }

    #[cfg(debug_assertions)]
    fn refresh_debug_padding_target(&mut self, id: RenderObjectId) {
        let stale_sliver = self.renders.get(id.0).is_some_and(|node| {
            let RenderKind::SliverViewport { config } = node.object.kind() else {
                return false;
            };
            self.viewport_needs_debug_padding(config)
                && self
                    .element_for_render(id)
                    .and_then(|element| {
                        self.elements
                            .get(element.0)?
                            .scrolling_state
                            .as_ref()?
                            .sliver_layout_offset
                    })
                    .is_some_and(|offset| offset != config.controller.offset())
        });
        if stale_sliver {
            // While the overlay was off, the cache could have scrolled
            // by compositor translation without updating visible insets.
            self.mark_render_dirty(id, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        } else {
            self.mark_render_paint(id);
        }
    }

    pub(super) fn viewport_needs_debug_padding(
        &self,
        config: &crate::scrolling::SliverViewportConfig,
    ) -> bool {
        #[cfg(debug_assertions)]
        {
            self.debug_paint_size
                || self.debug_paint_padding && config.delegate.has_debug_padding_sources()
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = config;
            false
        }
    }

    /// Whether mounted boxes draw their debug size outlines.
    #[must_use]
    pub fn debug_paint_size_enabled(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.debug_paint_size
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Toggles measured render box outlines and their padding diagnostics.
    pub fn set_debug_paint_size(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if std::mem::replace(&mut self.debug_paint_size, enabled) == enabled {
                return false;
            }
            let changed = self
                .renders
                .iter()
                .filter_map(|(id, node)| {
                    (node.constraints.is_some()
                        || node.object.layers.has_debug_foreground_picture())
                    .then_some(RenderObjectId(id))
                })
                .collect::<Vec<_>>();
            for id in changed {
                self.refresh_debug_padding_target(id);
            }
            true
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = enabled;
            false
        }
    }

    /// Whether the current debug scene draws measured text baselines.
    #[must_use]
    pub fn debug_paint_baselines_enabled(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.debug_paint_baselines
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    /// Enables baseline diagrams without invalidating layout or changing
    /// input, accessibility, or any other runtime's scene.
    pub fn set_debug_paint_baselines(&mut self, enabled: bool) -> bool {
        #[cfg(debug_assertions)]
        {
            if std::mem::replace(&mut self.debug_paint_baselines, enabled) == enabled {
                return false;
            }
            let changed = self
                .renders
                .iter()
                .filter_map(|(id, node)| {
                    (node.baseline.is_some() || node.object.layers.has_debug_foreground_picture())
                        .then_some(RenderObjectId(id))
                })
                .collect::<Vec<_>>();
            for id in changed {
                self.mark_render_paint(id);
            }
            true
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = enabled;
            false
        }
    }

    #[cfg(debug_assertions)]
    fn paint_debug_baselines(&self, id: RenderObjectId, width: f32, picture: &mut DisplayList) {
        use incular_text::TextBaseline::{Alphabetic, Ideographic};
        let node = self.render_live(id, "debug baseline render remains live");
        let mut canvas = incular_rendering::Canvas::default();
        for (policy, color) in [
            (Ideographic, Color::from_argb32(0xffff_d000)),
            (Alphabetic, Color::from_argb32(0xff00_ff00)),
        ] {
            if let Some(y) = node.selected_baseline(policy).filter(|y| y.is_finite()) {
                let mut path = incular_rendering::PathBuilder::default();
                path.move_to(Offset::new(0., y))
                    .line_to(Offset::new(width, y));
                canvas.stroke_path(
                    Arc::new(path.build()),
                    color,
                    incular_rendering::Stroke {
                        width: 0.25,
                        ..Default::default()
                    },
                );
            }
        }
        picture.extend_from(&canvas.finish());
    }

    #[cfg(debug_assertions)]
    fn paint_debug_box_outline(bounds: Rect, picture: &mut DisplayList) {
        let mut canvas = incular_rendering::Canvas::default();
        if let Some(inset) = EdgeInsets::all(0.5).deflate_rect(bounds) {
            let mut shape = incular_rendering::PathBuilder::default();
            shape.rounded_rect(inset, CornerRadii::ZERO);
            canvas.stroke_path(
                Arc::new(shape.build()),
                Color::rgba(0, 255, 255, 255),
                incular_rendering::Stroke {
                    width: 1.,
                    ..Default::default()
                },
            );
        }
        picture.extend_from(&canvas.finish());
    }

    #[cfg(debug_assertions)]
    fn paint_debug_padding_box(
        &self,
        id: RenderObjectId,
        bounds: Rect,
        padding: EdgeInsets,
        picture: &mut DisplayList,
    ) {
        let node = self.render_live(id, "debug padding render remains live");
        let mut canvas = incular_rendering::Canvas::default();
        let inner = (!node.children.is_empty())
            .then(|| padding.deflate_rect(bounds))
            .flatten();
        incular_rendering::debug_paint_padding(&mut canvas, bounds, inner);
        picture.extend_from(&canvas.finish());
    }

    /// Records a painted RepaintBoundary for image rasterization. The
    /// default Flutter pixel ratio is 1, independent of the window scale.
    /// An unpainted, invalidated, or unmounted boundary has no recording.
    #[must_use]
    pub fn record_repaint_boundary_for_image(
        &mut self,
        boundary: ElementId,
        pixel_ratio: f64,
    ) -> Option<incular_rendering::LayerImageScene> {
        let render = self.render_id(boundary)?;
        let node = self.renders.get(render.0)?;
        if !node.participates_in_paint()
            || node.geometry.constraints.is_none()
            || node.dirty.contains(DirtyFlags::LAYOUT)
            || node.subtree_needs_paint
            || (node.sliver_scope_hides_paint() && self.has_parked_paint(render))
        {
            return None;
        }
        let layer = repaint_boundary_layer(node)?;
        let bounds = Rect::from_origin_size(Offset::ZERO, node.size);
        self.compositor
            .record_offset_layer_for_image(layer, bounds, pixel_ratio)
    }

    /// Records the entire last painted view without inserting a repaint
    /// boundary or advancing the frame. Native surfaces outside the retained
    /// compositor are not part of this recording.
    #[must_use]
    pub fn record_painted_view_for_image(
        &mut self,
        pixel_ratio: f64,
    ) -> Option<incular_rendering::LayerImageScene> {
        let render = self.render_id(self.root?)?;
        let node = self.renders.get(render.0)?;
        if !node.participates_in_paint()
            || node.geometry.constraints.is_none()
            || node.dirty.contains(DirtyFlags::LAYOUT)
            || node.subtree_needs_paint
        {
            return None;
        }
        let viewport = self.environment().viewport;
        let size = if viewport.width > 0. && viewport.height > 0. {
            viewport
        } else {
            node.size
        };
        let layer = self.compositor.root()?;
        let bounds = Rect::from_origin_size(Offset::ZERO, size);
        self.compositor
            .record_offset_layer_for_image(layer, bounds, pixel_ratio)
    }

    fn release_closed_detached_overlay_layers(
        &mut self,
        detached: &[super::retained::DetachedOverlayRoot],
    ) {
        let Some(mut host) = self.detached_overlay_compositor.take() else {
            return;
        };
        host.popup_layers.retain(|popup, (stack, layer)| {
            if detached.iter().any(|candidate| candidate.popup == *popup) {
                return true;
            }
            self.compositor.remove(*layer);
            if self.elements.get(stack.0).is_some() {
                // Once visible again, the logical stack owns this layer.
                self.sync_render_children(*stack);
            }
            false
        });
        if detached.is_empty() {
            self.compositor.set_children(host.root, []);
            if let Some(root) = self.root.and_then(|id| self.render_id(id)) {
                self.compositor
                    .set_root(self.render_live(root, "live view root").object.layers.root);
            }
            self.compositor.remove(host.root);
        } else {
            self.detached_overlay_compositor = Some(host);
        }
    }

    fn compose_detached_overlay_layers(
        &mut self,
        root: RenderObjectId,
        detached: &[super::retained::DetachedOverlayRoot],
    ) {
        if detached.is_empty() {
            return;
        }
        let mut host = self.detached_overlay_compositor.take().unwrap_or_else(|| {
            Box::new(super::retained::DetachedOverlayCompositor {
                root: self
                    .compositor
                    .create_transform(incular_core::Transform::IDENTITY),
                popup_layers: FastHashMap::default(),
            })
        });
        let mut children = vec![self.render_live(root, "live view root").object.layers.root];
        for entry in detached {
            let Some(popup) = self.render_id(entry.popup) else {
                continue;
            };
            self.paint_render(popup);
            let layer = self
                .render_live(popup, "live detached overlay")
                .object
                .layers
                .root;
            let (_, parent) = *host.popup_layers.entry(entry.popup).or_insert_with(|| {
                (
                    entry.stack,
                    self.compositor.create_transform(entry.parent_world),
                )
            });
            self.compositor.update_transform(parent, entry.parent_world);
            self.compositor.set_children(parent, [layer]);
            children.push(parent);
        }
        self.compositor.set_children(host.root, children);
        self.compositor.set_root(host.root);
        self.detached_overlay_compositor = Some(host);
    }

    fn graft_measured_overlay_layers(&mut self) {
        if self.rendered_overlay_spaces.is_empty() && self.measured_overlay_declarations.is_empty()
        {
            return;
        }
        let declarations: FastHashMap<_, _> = self
            .rendered_overlay_spaces
            .iter()
            .filter_map(|(&popup, space)| Some((popup, space.graft?.declaration)))
            .collect();
        let previous = std::mem::replace(&mut self.measured_overlay_declarations, declarations);
        for (popup, declaration) in previous {
            if !self.measured_overlay_declarations.contains_key(&popup)
                && self.renders.get(popup.0).is_some()
                && let Some(element) = self.element_for_render(declaration)
            {
                // Returning to an anchored/view portal restores its scene
                // parent, without remounting the logical popup or its focus.
                self.sync_render_children(element);
            }
        }
        let roots: Vec<_> = self.measured_overlay_declarations.keys().copied().collect();
        for popup in roots {
            self.paint_render(popup);
        }
        for (&host, popups) in &self.measured_overlay_slots {
            let Some(node) = self.renders.get(host.0) else {
                continue;
            };
            let mut layers = Vec::with_capacity(node.children.len() + popups.len());
            for &entry in &node.children {
                if let Some(entry_node) = self.renders.get(entry.0)
                    && entry_node.participates_in_paint()
                {
                    layers.push(entry_node.object.layers.root);
                    layers.extend(popups_for(popups, entry).iter().filter_map(|&(_, popup)| {
                        self.renders
                            .get(popup.0)
                            .map(|node| node.object.layers.root)
                    }));
                }
            }
            let overlay = super::reconciliation::editable_overlay_child_layer(&self.renders, node);
            node.object.layers.set_render_children(
                &mut self.compositor,
                node.object.kind(),
                &mut layers,
                overlay,
            );
        }
    }

    #[must_use]
    pub fn paint(&mut self) -> DisplayList {
        self.paint_frame().0
    }

    fn paint_frame(&mut self) -> (DisplayList, Result<(), TreeError>) {
        self.flush_sliver_reclips();
        self.flush_visual_properties(false);
        self.flush_custom_painter_repaints();
        #[cfg(debug_assertions)]
        self.refresh_debug_overflow_phases();
        self.flush_proxy_repaints();
        #[cfg(debug_assertions)]
        self.sync_debug_focus_boxes();
        // A retained picture is not necessarily a retained scene: flatten
        // still publishes moved slots, linked followers and composition
        // callbacks. Never reuse a lifted/debugger/transition output here.
        if self
            .root
            .and_then(|id| self.render_id(id))
            .and_then(|id| self.renders.get(id.0))
            .is_some_and(|node| !node.subtree_needs_paint)
            && self.tracked.transient_portals.is_empty()
            && self.detached_overlay_compositor.is_none()
            && self.raised.is_empty()
            && self.rendered_overlay_spaces.is_empty()
            && self.measured_overlay_declarations.is_empty()
            && !self.compositor.has_surface_partitions()
            && self.lifted_scene.is_none()
            && !self.has_semantics_debugger()
            && self.view_transitions.is_empty()
            && self.pending_editable_scroll_reveals.is_empty()
        {
            self.diagnostics.display_lists_reused += 1;
            self.flush_composited_layer_updates();
            return (self.compositor.flatten(), Ok(()));
        }
        self.record_frame_paint()
    }

    fn record_frame_paint(&mut self) -> (DisplayList, Result<(), TreeError>) {
        let _span = tracing::info_span!("incular.paint").entered();
        let phase_guard = self.guard_phase_root(FramePhase::Paint);
        let detached = self.detached_overlay_roots();
        self.release_closed_detached_overlay_layers(&detached);
        if let Some(root) = self.root.and_then(|id| self.render_id(id)) {
            // Painting clears marks all over the tree.
            let period = self.marked_paths.replace(0);
            self.paint_render(root);
            self.compose_detached_overlay_layers(root, &detached);
            self.start_marked_paths(period);
        }
        #[cfg(debug_assertions)]
        self.finish_image_paint_diagnostics();
        self.flush_composited_layer_updates();
        self.graft_measured_overlay_layers();
        let show_order = self.sync_transient_surface_partitions();
        let scene = self.compositor.flatten();
        // Open popups paint above everything after their anchors, as
        // entries of Flutter's `Overlay` do. Only a scene with a popup has
        // anything to lift, and an unchanged scene is lifted once.
        let mut output = if !self.compositor.has_surface_partitions() {
            self.lifted_scene = None;
            scene
        } else if let Some((source, lifted, previous_order)) = &self.lifted_scene
            && source.shares_buffer(&scene)
            && previous_order == &show_order
        {
            lifted.clone()
        } else {
            let lifted = match show_order.as_ref() {
                Some(order) => scene
                    .clone()
                    .lift_surface_partitions_with_hoisted_order(&order.sequence, &order.hoisted),
                None => scene.clone().lift_surface_partitions(),
            };
            self.lifted_scene = Some((scene, lifted.clone(), show_order));
            lifted
        };
        let overlay_semantics =
            if self.has_semantics_debugger() && self.has_pending_semantics_update() {
                // Paint-time positioning must agree with the graph that the
                // debugger will use to route the next pointer action.
                self.try_update_semantics()
            } else {
                Ok(())
            };
        if overlay_semantics.is_ok() {
            self.paint_semantics_debugger_overlay(&mut output);
        }
        if !self.view_transitions.is_empty() {
            let size = self
                .root
                .and_then(|root| self.element_bounds(root))
                .map_or(Size::ZERO, |bounds| bounds.size);
            crate::dx::view_transition::paint(
                &mut self.view_transitions,
                &mut self.compositor,
                &mut output,
                size,
            );
        }
        // Position listeners may change widgets. Release the paint phase
        // before notifying them of an automatic caret reveal, and discard
        // any proposal superseded by a newer owner or position revision.
        drop(phase_guard);
        let mut reveals = std::mem::take(&mut self.pending_editable_scroll_reveals);
        for (render, scroll, revision, target) in reveals.drain(..) {
            if scroll.revision() == revision
                && self
                    .element_for_render(render)
                    .is_some_and(|element| self.viewport_lease_live(element, &scroll))
            {
                scroll.reveal_at(target);
            }
        }
        self.pending_editable_scroll_reveals = reveals;
        (output, overlay_semantics)
    }
    /// Repaints the shared paint region containing a non-painting proxy.
    /// Deduplicated at the boundary so two updates in one frame replay it
    /// only once; deeper explicit RepaintBoundaries keep their own pictures.
    pub(super) fn queue_proxy_repaint(&mut self, mut id: RenderObjectId) {
        while let Some(node) = self.renders.get(id.0) {
            if is_repaint_boundary(node.object.kind()) {
                break;
            }
            let Some(parent) = node.parent else {
                break;
            };
            id = parent;
        }
        if self.proxy_repaint_regions.insert(id) {
            self.propagate_subtree_paint(id);
        }
    }

    fn flush_proxy_repaints(&mut self) {
        if self.proxy_repaint_regions.is_empty() {
            return;
        }
        let mut regions = std::mem::take(&mut self.proxy_repaint_regions);
        let mut work = Vec::new();
        for region in regions.drain() {
            work.push(region);
            while let Some(id) = work.pop() {
                let Some(node) = self.renders.get_mut(id.0) else {
                    continue;
                };
                if !node.participates_in_paint()
                    || (id != region && is_repaint_boundary(node.object.kind()))
                {
                    continue;
                }
                node.subtree_needs_paint = true;
                self.paint_marks += 1;
                if node.object.layers.picture.is_some()
                    || node.object.layers.foreground_picture.is_some()
                {
                    node.dirty.insert(DirtyFlags::PAINT);
                }
                work.extend(visible_paint_children(node));
            }
        }
        self.proxy_repaint_regions = regions;
    }

    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<RenderObjectId> {
        // Native transient input arrives in the owning view's logical
        // coordinate space and may legitimately lie outside every ancestor's
        // layout bounds. Test visible transient roots first so Clip::None popup
        // content remains interactive without weakening ordinary ancestor hit
        // testing for the rest of the tree.
        for (_, _, _, stack, _, popup) in self.hit_test_portal_entries().into_iter().rev() {
            let Some(render) = self.render_id(popup) else {
                continue;
            };
            if self.popup_is_grafted(render)
                || (!self.rendered_overlay_spaces.contains_key(&render)
                    && !self
                        .element_bounds(popup)
                        .is_some_and(|bounds| bounds.contains(point)))
            {
                continue;
            }
            let Some((point, origin)) = self.transient_hit_geometry(stack, render, point) else {
                continue;
            };
            if !self.visit_transient_pointer_ancestors(popup, |_| {}) {
                continue;
            }
            if let Some(hit) = self.overlay_hit_target(render, point, origin) {
                return Some(hit);
            }
        }
        self.root
            .and_then(|id| self.render_id(id))
            .and_then(|id| self.hit_test_render(id, point, Offset::ZERO))
    }

    /// Hit-tests completed layout, distinguishing an unlaid mounted root from
    /// an empty tree, an ordinary miss, or a valid zero-size layout.
    pub fn try_hit_test(
        &self,
        point: Offset,
    ) -> Result<Option<RenderObjectId>, incular_core::FlutterError> {
        use incular_core::{DiagnosticLevel, ErrorDiagnostic, FlutterError};

        let Some(root) = self.root.and_then(|id| self.render_id(id)) else {
            return Ok(None);
        };
        if self
            .renders
            .get(root.0)
            .is_some_and(|node| node.constraints.is_none())
        {
            return Err(FlutterError::try_from_parts([
                ErrorDiagnostic::new(
                    "Cannot hit test a render box that has never been laid out.",
                    DiagnosticLevel::Summary,
                ),
                ErrorDiagnostic::new(
                    format!("The mounted render root {root:?} has no layout geometry."),
                    DiagnosticLevel::Info,
                ),
                ErrorDiagnostic::new(
                    "If you are trying to perform a hit test during the layout phase itself, make sure you only hit test nodes that have completed layout (e.g. the node's children, after their layout() method has been called).",
                    DiagnosticLevel::Hint,
                ),
            ])
            .expect("hit-test diagnostics have one leading summary"));
        }
        Ok(self.hit_test(point))
    }

    /// The hit policy of this exact retained scroll view, excluding layout
    /// wrappers or underlying viewports that do not own a scroll gesture.
    #[must_use]
    pub fn scroll_hit_test_behavior(&self, element: ElementId) -> Option<crate::HitTestBehavior> {
        scroll_view_hit_policy(
            self.elements
                .get(element.0)
                .map(|entry| entry.widget.kind()),
        )
    }

    /// View-space popup hits start at the popup render root, bypassing
    /// the declaration's ordinary geometry. They still respect logical
    /// input boundaries and belong to live navigation on that path.
    fn visit_transient_pointer_ancestors(
        &self,
        popup: ElementId,
        mut visit_navigation_fence: impl FnMut(ElementId),
    ) -> bool {
        let mut ancestor = self.parent(popup);
        while let Some(id) = ancestor {
            let Some(element) = self.elements.get(id.0) else {
                return false;
            };
            let kind = element.widget.kind();
            if matches!(
                kind,
                WidgetKind::IgnorePointer { ignoring: true, .. }
                    | WidgetKind::AbsorbPointer {
                        absorbing: true,
                        ..
                    }
                    | WidgetKind::SemanticsDebugger { .. }
            ) {
                return false;
            }
            if let Some(fence) = navigation_fence(kind) {
                if !fence.is_current() {
                    return false;
                }
                visit_navigation_fence(id);
            }
            ancestor = element.parent;
        }
        true
    }

    /// The retained target in a transient popup. An overlay built from its
    /// layout info fills the view, so it has one only where its content is
    /// hit.
    fn overlay_hit_target(
        &self,
        render: RenderObjectId,
        point: Offset,
        origin: Offset,
    ) -> Option<RenderObjectId> {
        if !self.layout_overlay_popups.contains(&render) {
            return self.hit_test_render(render, point, origin);
        }
        let (result, target) = self.collect_pointer_hit_render(render, point, origin, true, true);
        result.content_hit.then_some(target).flatten()
    }

    /// Hit-tests `point` once for both pointer routes: the raw-input
    /// annotations in hit-test order and the retained target that
    /// [`Self::hit_test`] returns. One pointer event shares the result
    /// between mouse regions, listeners, tap regions, raw recognizers, text
    /// editing and buttons instead of walking the tree for each of them.
    #[must_use]
    pub fn pointer_hit_test(&self, point: Offset) -> PointerHitTest {
        let mut raw = None;
        let mut pointer_spans = Vec::new();
        let mut target = None;
        let mut coincident_gestures = Vec::new();
        for (_, _, _, stack, _, popup) in self.hit_test_portal_entries().into_iter().rev() {
            if raw.is_some() && target.is_some() {
                break;
            }
            let Some(render) = self.render_id(popup) else {
                continue;
            };
            if self.popup_is_grafted(render)
                || (!self.rendered_overlay_spaces.contains_key(&render)
                    && !self
                        .element_bounds(popup)
                        .is_some_and(|bounds| bounds.contains(point)))
            {
                continue;
            }
            let Some((point, origin)) = self.transient_hit_geometry(stack, render, point) else {
                continue;
            };
            let mut navigation_ancestors = Vec::new();
            if !self.visit_transient_pointer_ancestors(popup, |id| navigation_ancestors.push(id)) {
                continue;
            }
            if raw.is_none() {
                let precise = self.layout_overlay_popups.contains(&render);
                let (result, hit) = self.collect_pointer_hit_render(
                    render,
                    point,
                    origin,
                    target.is_none(),
                    precise,
                );
                if claims_overlay_hit(precise, &result) {
                    let mut elements = result.elements;
                    elements.extend(navigation_ancestors);
                    raw = Some(elements);
                    pointer_spans = result.pointer_spans;
                    coincident_gestures = result.coincident_gestures;
                    target = target.or(hit);
                } else if !precise {
                    target = target.or(hit);
                }
            } else {
                target = self.overlay_hit_target(render, point, origin);
            }
        }
        if (raw.is_none() || target.is_none())
            && let Some(root) = self.root.and_then(|id| self.render_id(id))
        {
            if raw.is_none() {
                let (result, hit) = self.collect_pointer_hit_render(
                    root,
                    point,
                    Offset::ZERO,
                    target.is_none(),
                    false,
                );
                raw = Some(result.elements);
                pointer_spans = result.pointer_spans;
                coincident_gestures = result.coincident_gestures;
                target = target.or(hit);
            } else {
                target = self.hit_test_render(root, point, Offset::ZERO);
            }
        }
        PointerHitTest {
            raw: raw.unwrap_or_default(),
            pointer_spans,
            target,
            coincident_gestures,
        }
    }

    /// Whether the frontmost real hit lies in a mounted text toolbar.
    /// Transparent padding in its overlay does not claim an input target.
    #[doc(hidden)]
    #[must_use]
    pub fn hits_text_toolbar(&self, hit: &PointerHitTest) -> bool {
        let mut element = hit
            .target()
            .and_then(|target| self.element_for_render(target));
        while let Some(id) = element {
            if self.is_text_toolbar_surface(id) {
                return true;
            }
            element = self.parent(id);
        }
        false
    }

    /// Whether `id` is the scope around a mounted text toolbar.
    pub(super) fn is_text_toolbar_surface(&self, id: ElementId) -> bool {
        self.elements
            .get(id.0)
            .and_then(|node| node.environment_override.as_deref())
            .is_some_and(|scope| scope.value.is::<crate::context_menu::TextToolbarSurface>())
    }

    /// Reports layout-only padding slivers on a real pointer hit, from
    /// the deepest through the outermost padding. A padding gap gets no
    /// entry. This is opt-in so ordinary pointer routing adds no work.
    #[must_use]
    pub fn sliver_padding_hit_path(&self, hit: &PointerHitTest) -> Vec<SliverPaddingHit> {
        let Some(target) = hit
            .target()
            .and_then(|render| self.element_for_render(render))
        else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        let mut padding_path = Vec::new();
        let mut ancestor = self.parent(target);
        while let Some(viewport) = ancestor {
            ancestor = self.parent(viewport);
            let Some(RenderKind::SliverViewport { config }) = self
                .render_id(viewport)
                .and_then(|render| self.render_object_kind(render))
            else {
                continue;
            };
            let Some((_, child)) = self.viewport_sliver_child(viewport, target) else {
                continue;
            };
            config
                .delegate
                .append_padding_hit_path(child, &mut padding_path);
            entries.extend(padding_path.drain(..).map(|padding| SliverPaddingHit {
                viewport,
                sliver_index: child.scope(),
                padding,
            }));
        }
        entries
    }

    /// Whether the view's pointer hit path contains a native platform
    /// surface. A translucent target in front does not hide the answer.
    #[must_use]
    pub fn hit_test_contains_platform_view(&self, point: Offset) -> bool {
        self.raw_hit_elements(point).into_iter().any(|id| {
            let Some(element) = self.elements.get(id.0) else {
                return false;
            };
            let WidgetKind::RawInput { kind, .. } = element.widget.kind() else {
                return false;
            };
            matches!(
                &**kind,
                RawInputKind::MetaData { data, behavior }
                    if *behavior != crate::gestures::HitTestBehavior::DeferToChild
                        && data.is::<crate::platform_view::PlatformViewMarker>()
            )
        })
    }

    /// The Darwin interceptor receives a native down even when another
    /// framework surface covers the view. Decline that current contact
    /// before it can reach the native gesture recognizer behind the cover.
    #[doc(hidden)]
    pub fn reject_unrouted_platform_view_touches(
        &self,
        hit: &PointerHitTest,
        event: incular_gestures::RawPointerEvent,
    ) {
        if event.phase != incular_core::PointerPhase::Down
            || event.kind != incular_core::PointerDeviceKind::Touch
        {
            return;
        }
        let point =
            incular_core::Point64::new(f64::from(event.position.x), f64::from(event.position.y));
        for &id in &self.tracked.platform_views {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            // A transparent view can leave metadata in the raw path without
            // owning a gesture arena member or buffering the down.
            if hit.raw().contains(&id)
                && matches!(
                    element.widget.kind(),
                    WidgetKind::RawInput { kind, .. }
                        if matches!(
                            &**kind,
                            RawInputKind::MetaData { behavior, .. }
                                if *behavior != crate::gestures::HitTestBehavior::DeferToChild
                        )
                )
            {
                continue;
            }
            let Some(marker) = crate::platform_view::platform_view_marker(element.widget.kind())
            else {
                continue;
            };
            if !marker.presentation || !marker.controller.intercepts_native_touches() {
                continue;
            }
            let Some(render) = self.renders.get(element.render.0) else {
                continue;
            };
            if render.geometry.constraints.is_none() || !render.participates_in_paint() {
                continue;
            }
            if self
                .render_world_paint_matrix(element.render)
                .unproject_xy_plane(point)
                .is_some_and(|local| {
                    half_open_hit(render.size, Offset::new(local.x as f32, local.y as f32))
                })
            {
                marker
                    .controller
                    .reject_intercepted_darwin_touch(event.embedder_id);
            }
        }
    }

    /// Typed annotations on an already computed pointer route.
    #[doc(hidden)]
    pub fn pointer_hit_metadata<'a, T: std::any::Any>(
        &'a self,
        hit: &'a PointerHitTest,
    ) -> impl Iterator<Item = Rc<T>> + 'a {
        hit.raw.iter().filter_map(|element| {
            let WidgetKind::RawInput { kind, .. } = self.elements.get(element.0)?.widget.kind()
            else {
                return None;
            };
            let RawInputKind::MetaData { data, .. } = &**kind else {
                return None;
            };
            data.clone().downcast::<T>().ok()
        })
    }

    /// Flutter's `RenderMetaData` lookup on a hit-test result: the data of
    /// every [`MetaData`](crate::MetaData) under `point`, deepest and
    /// frontmost first, in the same order pointer listeners receive events.
    #[must_use]
    pub fn hit_test_meta_data(&self, point: Offset) -> Vec<Rc<dyn std::any::Any>> {
        self.raw_hit_elements(point)
            .into_iter()
            .filter_map(
                |element| match self.elements.get(element.0)?.widget.kind() {
                    WidgetKind::RawInput { kind, .. } => match &**kind {
                        RawInputKind::MetaData { data, .. } => Some(data.clone()),
                        _ => None,
                    },
                    _ => None,
                },
            )
            .collect()
    }

    /// Returns raw-input annotations in hit-test order (deepest/frontmost
    /// first). Raw annotations deliberately use their own traversal: a
    /// translucent raw region must still see a sibling behind an opaque
    /// visual child, while ordinary retained hit testing continues to return
    /// one target for buttons and text editing.
    pub(super) fn raw_hit_elements(&self, point: Offset) -> Vec<ElementId> {
        for (_, _, _, stack, _, popup) in self.hit_test_portal_entries().into_iter().rev() {
            let Some(render) = self.render_id(popup) else {
                continue;
            };
            if self.popup_is_grafted(render)
                || (!self.rendered_overlay_spaces.contains_key(&render)
                    && !self
                        .element_bounds(popup)
                        .is_some_and(|bounds| bounds.contains(point)))
            {
                continue;
            }
            let Some((point, origin)) = self.transient_hit_geometry(stack, render, point) else {
                continue;
            };
            if !self.visit_transient_pointer_ancestors(popup, |_| {}) {
                continue;
            }
            let precise = self.layout_overlay_popups.contains(&render);
            let (result, _) =
                self.collect_pointer_hit_render(render, point, origin, false, precise);
            if claims_overlay_hit(precise, &result) {
                return result.elements;
            }
        }
        let Some(root) = self.root.and_then(|id| self.render_id(id)) else {
            return Vec::new();
        };
        self.collect_pointer_hit_render(root, point, Offset::ZERO, false, false)
            .0
            .elements
    }

    /// Hit-tests a single render subtree in its own coordinates. Unlike a
    /// window-wide hit test, an overlapping sibling cannot drop this root.
    pub(super) fn raw_hit_elements_within(
        &self,
        root: ElementId,
        point: Offset,
    ) -> Option<Vec<ElementId>> {
        let render = self.render_id(root)?;
        let node = self.renders.get(render.0)?;
        let local = self
            .render_world_transform(render)
            .inverse_transform_point(point)?;
        if !Rect::from_origin_size(Offset::ZERO, node.size).contains(local) {
            return None;
        }
        // The point is already relative to this node's origin, so
        // cancel the layout offset the subtree traversal would add.
        Some(
            self.collect_pointer_hit_render(
                render,
                local,
                Offset::ZERO - node.offset,
                false,
                false,
            )
            .0
            .elements,
        )
    }

    /// Collects the raw annotations under `point` and, while `want_target`
    /// holds, the retained target in the same visit. The target is exactly
    /// what [`Self::hit_test_render`] returns for this subtree: where the raw
    /// route stops early (a blocking sibling, a hidden follower) the rest of
    /// the retained search continues on its own.
    pub(super) fn collect_pointer_hit_render(
        &self,
        id: RenderObjectId,
        point: Offset,
        origin: Offset,
        want_target: bool,
        precise: bool,
    ) -> (RawHitResult, Option<RenderObjectId>) {
        let Some(node) = self.renders.get(id.0) else {
            return (RawHitResult::default(), None);
        };
        if !precise && self.view_space_overlay_roots.contains(&id) {
            return (RawHitResult::default(), None);
        }
        if self.misses_outside_bounds(id, node, point, origin) {
            return (RawHitResult::default(), None);
        }
        // A view-filling overlay reached from an ancestor takes only hits on
        // its content, as when it is tested on its own.
        if !precise && self.layout_overlay_popups.contains(&id) {
            let (result, target) =
                self.collect_pointer_hit_render(id, point, origin, want_target, true);
            return if result.content_hit {
                (result, target)
            } else {
                (RawHitResult::default(), None)
            };
        }
        let element = self.element_for_render(id);
        let mounted = element.and_then(|element| self.elements.get(element.0));
        let kind = mounted.map(|element| element.widget.kind());
        if matches!(kind, Some(WidgetKind::IgnorePointer { ignoring: true, .. }))
            || matches!(
                node.object.kind(),
                RenderKind::Visibility {
                    visible: false,
                    interactive: false,
                    ..
                }
            )
            || flow_child_hidden(node.object.kind())
        {
            return (RawHitResult::default(), None);
        }
        if matches!(node.object.kind(), RenderKind::Follower { .. })
            && !self.follower_content_visible(id)
        {
            return (RawHitResult::default(), None);
        }
        if stale_navigation_fence(kind)
            || matches!(
                kind,
                Some(
                    WidgetKind::AbsorbPointer {
                        absorbing: true,
                        ..
                    } | WidgetKind::SemanticsDebugger { .. }
                )
            )
        {
            if !half_open_hit(node.size, point - self.hit_origin(id, node, origin)) {
                return (RawHitResult::default(), None);
            }
            return (
                RawHitResult {
                    subtree_hit: true,
                    accepts_hit: true,
                    content_hit: true,
                    blocks_siblings: true,
                    ..RawHitResult::default()
                },
                want_target.then_some(id),
            );
        }
        // Positioned is parent data in Flutter, not an intervening hit
        // boundary. Its child may paint (and receive hits) outside the
        // nominal position while still inside the enclosing Stack.
        if matches!(node.object.kind(), RenderKind::Positioned { .. }) {
            let mut result = RawHitResult::default();
            let (_, target) = self.collect_pointer_hit_children(
                id,
                node.children.iter().rev().copied(),
                None,
                point,
                origin + node.offset,
                want_target,
                precise,
                &mut result,
            );
            return (result, target);
        }
        if delegates_transformed_hits(node.object.kind()) {
            let Some((local, claims_bounds)) =
                self.transformed_hit_position(id, node, point, origin)
            else {
                return (RawHitResult::default(), None);
            };
            let mut result = RawHitResult {
                subtree_hit: claims_bounds,
                ..RawHitResult::default()
            };
            let (child_hit, target) = self.collect_pointer_hit_children(
                id,
                node.children.iter().rev().copied(),
                None,
                local,
                Offset::ZERO,
                want_target,
                precise,
                &mut result,
            );
            result.subtree_hit |= child_hit;
            return (result, target);
        }
        let current = self.hit_origin(id, node, origin);
        let child_origin = match node.object.kind() {
            RenderKind::TextField(field) => {
                current + super::text::editable_inline_origin(node, field).unwrap_or(Offset::ZERO)
            }
            kind => hit_child_origin(kind, current),
        };
        let hit_children = if foreground_painter_hit(kind, point - current) {
            HitChildren::Listed(&[])
        } else {
            self.hit_children(id, node)
        };
        let children_point = self.matrix_scroll_child_point(node, point, current, child_origin);
        let mut result = RawHitResult {
            subtree_hit: true,
            ..RawHitResult::default()
        };
        let (child_hit, mut target) =
            match self.indexed_hit_order(id, node, &hit_children, children_point, child_origin) {
                Some(order) => self.collect_pointer_hit_children(
                    id,
                    order,
                    node.wheel_state(),
                    children_point,
                    child_origin,
                    want_target,
                    precise,
                    &mut result,
                ),
                None => self.collect_pointer_hit_children(
                    id,
                    hit_children,
                    node.wheel_state(),
                    children_point,
                    child_origin,
                    want_target,
                    precise,
                    &mut result,
                ),
            };
        let local = point - current;
        let span_hit = if result.accepts_hit {
            None
        } else if let Some(WidgetKind::Text {
            pointer_spans: Some(ranges),
            ..
        }) = kind
        {
            paragraph_pointer_annotation(node, &ranges.ranges, local).map(|index| (ranges, index))
        } else if let RenderKind::TextField(field) = node.object.kind() {
            editable_pointer_annotation(node, field, local)
        } else {
            None
        };
        if let (Some(element), Some((ranges, index))) = (element, span_hit) {
            result.pointer_spans.push(SpanPointerHit {
                element,
                span: MouseSpanTarget {
                    paragraph: ranges.clone(),
                    index,
                },
                raw_before: result.elements.len(),
            });
            // A hit on a literal span is a real paragraph child hit.
            result.blocks_siblings = true;
        }
        let self_hit = self_hit_after_children(kind, node.size, local, || {
            mounted.and_then(|element| element.render_context.read::<TextDirection>())
        });
        if want_target && target.is_none() {
            target = self_hit.then_some(id);
        }
        // Text cursor annotations have the same paint order as MouseRegion.
        // A literal TextSpan cursor at this point still precedes the cursor
        // of the enclosing selectable paragraph.
        if let (Some(element), Some(kind)) = (element, kind)
            && half_open_hit(node.size, point - current)
            && (matches!(kind, WidgetKind::TextField(_))
                || matches!(kind, WidgetKind::Text { .. }) && self.is_selection_label(element))
        {
            result.elements.push(element);
        }
        // A SelectableRegion has a translucent pointer surface independent
        // of its paragraphs. Record it even where no child accepts the hit.
        if let (Some(element), Some(WidgetKind::SelectionArea { .. })) = (element, kind)
            && half_open_hit(node.size, local)
        {
            result.elements.push(element);
        }
        if let (Some(element), Some(WidgetKind::DragTarget { behavior, .. })) = (element, kind)
            && (*behavior != crate::gestures::HitTestBehavior::DeferToChild || result.accepts_hit)
        {
            // RenderMetaData adds the target even without a hitting child
            // when translucent. Lower siblings remain in the path.
            result.elements.push(element);
        }
        if let (Some(element), Some(WidgetKind::RawInput { kind, .. })) = (element, kind) {
            use crate::gestures::HitTestBehavior::{DeferToChild, Opaque};
            let behavior = kind.hit_test_behavior();
            let annotation_child_hit = if kind.mouse_region_opaque().is_some()
                || matches!(
                    &**kind,
                    RawInputKind::TapRegionSurface
                        | RawInputKind::TapRegion { .. }
                        | RawInputKind::TextFieldTapRegion { .. }
                ) {
                // These annotations defer to a child that actually
                // accepted the hit, not to a proxy that only occupies
                // the point over a non-hitting child.
                result.accepts_hit
            } else {
                child_hit
            };
            let include = kind.is_enabled() && (behavior != DeferToChild || annotation_child_hit);
            if include {
                let tooltip = kind.is_tooltip_region();
                if !tooltip || !result.has_tooltip_annotation {
                    result.elements.push(element);
                    result.has_tooltip_annotation |= tooltip;
                }
                let hit_target = annotation_child_hit || behavior == Opaque;
                result.content_hit |= behavior != DeferToChild;
                result.blocks_siblings = match kind.mouse_region_opaque() {
                    // RenderMouseRegion.hitTest: `super.hitTest(..) && _opaque`.
                    // The region is always recorded, but only an opaque region
                    // absorbs the pointer for the siblings behind it.
                    Some(opaque) => hit_target && opaque,
                    // A Listener or other raw proxy returning a child hit
                    // still blocks siblings that the child already excluded.
                    // Only MouseRegion's separate opaque flag can override it.
                    None => result.blocks_siblings || behavior == Opaque,
                };
            }
            result.accepts_hit |= behavior == Opaque;
            if kind.mouse_region_opaque() == Some(false) {
                result.accepts_hit = false;
            }
        } else {
            use crate::gestures::HitTestBehavior::{Opaque, Translucent};
            let scroll_behavior = scroll_view_hit_policy(kind);
            if let (
                Some(element),
                Some(WidgetKind::Gesture {
                    behavior,
                    callbacks,
                    ..
                }),
            ) = (element, kind)
                && (*behavior == Translucent || callbacks.on_any_tap.is_some())
            {
                result.coincident_gestures.push(element);
            }
            if let (
                Some(element),
                Some(WidgetKind::Draggable {
                    behavior: Translucent,
                    ..
                }),
            ) = (element, kind)
            {
                result.coincident_gestures.push(element);
            }
            if let Some(element) = element
                && scroll_behavior == Some(Translucent)
            {
                result.coincident_gestures.push(element);
            }
            // An opaque gesture surface ends the sibling search for raw
            // listeners too. Translucent gestures still get their own
            // contender without blocking the hit behind an empty child.
            result.blocks_siblings |= matches!(
                kind,
                Some(
                    WidgetKind::Gesture {
                        behavior: Opaque,
                        ..
                    } | WidgetKind::Draggable {
                        behavior: Opaque,
                        ..
                    } | WidgetKind::DragTarget {
                        behavior: Opaque,
                        ..
                    }
                )
            );
            result.accepts_hit |= if let Some(policy) = scroll_behavior {
                policy == Opaque
            } else {
                match kind {
                    Some(WidgetKind::Gesture { behavior, .. }) => *behavior == Opaque,
                    _ => self_hit,
                }
            };
            result.blocks_siblings |= scroll_behavior.is_some() && result.accepts_hit;
            // RenderColoredBox uses an opaque hit surface, even at zero
            // paint alpha. A filled primitive Box is the same; a layout-only
            // transparent Box does not claim a hit in the first place.
            result.blocks_siblings |= self_hit
                && matches!(
                    kind,
                    Some(WidgetKind::Colored { .. } | WidgetKind::Box { .. })
                );
        }
        // Flutter's rule for overlays: leaves hit themselves, and a widget
        // with children only through them unless its hit-test behavior
        // claims its own bounds.
        result.content_hit |= self_hit;
        (result, target)
    }

    /// Visits `children` frontmost first. Raw annotations stop at the first
    /// child that blocks its siblings; the retained target keeps searching
    /// the children behind it until one claims the point. Returns whether
    /// any child's bounds held the point, and the retained target.
    #[expect(
        clippy::too_many_arguments,
        reason = "the recursive hit walk threads its target, wheel, origin and precision state"
    )]
    fn collect_pointer_hit_children(
        &self,
        parent: RenderObjectId,
        children: impl Iterator<Item = RenderObjectId>,
        wheel: Option<&crate::render_object::RenderWheelState>,
        point: Offset,
        origin: Offset,
        mut want_target: bool,
        precise: bool,
        result: &mut RawHitResult,
    ) -> (bool, Option<RenderObjectId>) {
        let mut child_hit = false;
        let mut target = None;
        let mut coincident_path_blocked = false;
        let mut children = children;
        for child in children.by_ref() {
            let grafted_here = self.popup_is_grafted_in(child, parent);
            if !grafted_here && self.view_space_overlay_roots.contains(&child) {
                continue;
            }
            let Some(child_point) = wheel_child_hit_point(wheel, child, point, origin) else {
                continue;
            };
            let (child_result, child_target) = self.collect_pointer_hit_render(
                child,
                child_point,
                origin,
                want_target,
                precise || grafted_here,
            );
            if grafted_here && !child_result.content_hit {
                continue;
            }
            child_hit |= if precise || grafted_here {
                child_result.content_hit
            } else {
                child_result.subtree_hit
            };
            if !coincident_path_blocked {
                append_hits(
                    &mut result.coincident_gestures,
                    child_result.coincident_gestures,
                );
                coincident_path_blocked = child_result.accepts_hit;
            }
            result.content_hit |= child_result.content_hit;
            result.accepts_hit |= child_result.accepts_hit;
            result.has_tooltip_annotation |= child_result.has_tooltip_annotation;
            let mut spans = child_result.pointer_spans;
            if !result.elements.is_empty() {
                for span in &mut spans {
                    span.raw_before += result.elements.len();
                }
            }
            append_hits(&mut result.pointer_spans, spans);
            append_hits(&mut result.elements, child_result.elements);
            if child_target.is_some() {
                target = child_target;
                want_target = false;
            }
            if child_result.blocks_siblings {
                result.blocks_siblings = true;
                break;
            }
        }
        if want_target {
            target = children.find_map(|child| {
                let child_point = wheel_child_hit_point(wheel, child, point, origin)?;
                self.hit_test_render(child, child_point, origin)
            });
        }
        (child_hit, target)
    }
    pub(super) fn paint_render(&mut self, id: RenderObjectId) {
        with_recursive_tree_stack(|| {
            self.paint_render_inner(id);
        });
    }

    fn hides_render_paint(&self, id: RenderObjectId, kind: &RenderKind) -> bool {
        self.parks_hidden_child_paint(id, kind)
    }

    pub(super) fn parks_hidden_child_paint(&self, id: RenderObjectId, kind: &RenderKind) -> bool {
        match kind {
            RenderKind::Visibility { visible, .. } => !visible,
            RenderKind::Opacity { .. } => {
                effective_opacity(kind).is_some_and(incular_rendering::opacity_is_transparent)
            }
            RenderKind::FittedBox { .. } => !self.fitted_content_is_visible(id),
            RenderKind::Transform { .. } => {
                flow_child_hidden(kind)
                    || kind.collapses_source_matrix_paint()
                    || self.hides_transform_paint(id)
            }
            RenderKind::Affine { .. } | RenderKind::Scale { .. } | RenderKind::Rotation { .. } => {
                self.hides_transform_paint(id)
            }
            _ => false,
        }
    }

    pub(super) fn resume_geometry_paint(&mut self, id: RenderObjectId, kind: &RenderKind) {
        if !matches!(
            kind,
            RenderKind::Transform { .. }
                | RenderKind::Affine { .. }
                | RenderKind::Scale { .. }
                | RenderKind::Rotation { .. }
        ) {
            // FittedBox geometry changes go through layout, which already
            // schedules the branch and reconnects its pictures.
            return;
        }
        if self.has_parked_paint(id) && !self.parks_hidden_child_paint(id, kind) {
            // A compositor-only change can make deferred child paint
            // visible without ever dirtying layout or replacing its painter.
            self.propagate_subtree_paint(id);
        }
    }

    pub(super) fn resume_parked_paint(&mut self, id: RenderObjectId) {
        if self.has_parked_paint(id) {
            self.propagate_subtree_paint(id);
        }
    }

    fn has_parked_paint(&self, id: RenderObjectId) -> bool {
        let node = self.render_live(id, "deferred paint render remains live");
        !node.subtree_needs_paint
            && (node.dirty.contains(DirtyFlags::PAINT)
                || visible_paint_children(node).iter().any(|child| {
                    self.renders.get(child.0).is_some_and(|child| {
                        child.participates_in_paint() && child.subtree_needs_paint
                    })
                }))
    }

    pub(super) fn update_render_opacity(&mut self, id: RenderObjectId, alpha: f32) -> bool {
        let alpha = incular_rendering::flutter_layer_opacity(alpha);
        let layer = self
            .render_live(id, "opacity render remains live")
            .object
            .layers
            .opacity();
        match (layer, alpha == 0.) {
            (None, true) => return false,
            (Some(layer), false) => return self.compositor.update_opacity(layer, alpha),
            _ => {}
        }
        let next = (alpha != 0.).then(|| self.compositor.create_opacity(alpha));
        self.render_live_mut(id, "opacity render remains live")
            .object
            .layers
            .set_opacity_layer(next);
        let element = self
            .element_for_render(id)
            .expect("opacity has a live element");
        self.sync_render_children(element);
        if let Some(retired) = layer {
            // Detach its children, not their retained pictures. The next
            // frame releases the renderer's cached source for this layer.
            self.compositor.set_children(retired, []);
            self.compositor.remove(retired);
        }
        if next.is_some() {
            let node = self.render_live(id, "revealed opacity remains live");
            if node.dirty.contains(DirtyFlags::PAINT) {
                // Sync already restores descendant dirt; the opacity proxy
                // itself can still have pending work from its first frame.
                self.propagate_subtree_paint(id);
            }
            #[cfg(debug_assertions)]
            {
                let widget = self
                    .element_live(element, "opacity remains live")
                    .widget
                    .clone();
                self.register_layer_debug_creator(element, &widget);
            }
        }
        true
    }

    fn hides_transform_paint(&self, id: RenderObjectId) -> bool {
        let Some(transform) = self.content_transform(id) else {
            return false;
        };
        if transform.has_drawable_area() {
            return false;
        }
        if !transform.to_kurbo().is_finite() {
            return true;
        }
        // A finite singular ImageFilter.matrix has no raster output, but
        // Flutter still records its untransformed child in the filter layer.
        !self
            .renders
            .get(id.0)
            .and_then(|node| node.object.layers.content())
            .and_then(|layer| self.compositor.layer(layer))
            .is_some_and(|(kind, _)| {
                matches!(
                    kind,
                    incular_rendering::LayerKind::Transform {
                        sampling: Some(_),
                        ..
                    }
                )
            })
    }

    /// Whether a render object paints the given direct child at its
    /// current state. A controlled opacity's child query is based on its
    /// animation value; raster work itself starts at the first nonzero byte.
    #[must_use]
    pub fn paints_child(&self, parent: RenderObjectId, child: RenderObjectId) -> bool {
        self.renders.get(parent.0).is_some_and(|node| {
            let visible = match node.object.kind() {
                RenderKind::Opacity {
                    controller: Some(controller),
                    ..
                } => controller.opacity() > 0.,
                kind => !self.hides_render_paint(parent, kind),
            };
            node.participates_in_paint()
                && visible
                && visible_paint_children(node).contains(&child)
                && self
                    .renders
                    .get(child.0)
                    .is_some_and(RenderNode::participates_in_paint)
        })
    }

    /// Repaints dirty pictures into their retained compositor layers.
    /// Placement and clipping live in the compositor, so this pass assembles
    /// no display list of its own, and a subtree without a pending paint is
    /// skipped whole: its retained pictures stay attached as they are.
    pub(super) fn paint_render_inner(&mut self, id: RenderObjectId) {
        let node = self.render_live(id, "retained render must remain live");
        if !node.participates_in_paint() || !node.subtree_needs_paint {
            self.diagnostics.display_lists_reused += 1;
            return;
        }
        let constraints = node.constraints;
        let _node_guard = self.guard_render(FramePhase::Paint, id, constraints);
        self.diagnostics.paint_visits += 1;
        let node = self.render_live(id, "retained render must remain live");
        if self.parks_hidden_child_paint(id, node.object.kind()) || node.sliver_scope_hides_paint()
        {
            // Keep the branch's dirty flags for reveal, but do not
            // leave visible ancestor boundaries waiting on it.
            self.render_live_mut(id, "hidden render must remain live")
                .subtree_needs_paint = false;
            return;
        }
        let needs_snapshot = matches!(node.object.kind(), RenderKind::RepaintBoundary)
            && ((!self.snapshot_boundaries.is_empty() && self.snapshot_boundaries.contains(&id))
                || (!self.frozen_snapshots.is_empty() && self.frozen_snapshots.contains_key(&id)));
        let capture = if needs_snapshot {
            match self.begin_snapshot_paint(id) {
                snapshot::SnapshotPaint::Retained => return,
                snapshot::SnapshotPaint::Live(Some(painter)) => {
                    self.paint_snapshot_live(id, &painter);
                    return;
                }
                snapshot::SnapshotPaint::Live(None) => None,
                snapshot::SnapshotPaint::Capture(config) => Some(config),
            }
        } else {
            None
        };
        let node = self.render_live(id, "retained render must remain live");
        let foreground_painter = node.dirty.contains(DirtyFlags::PAINT)
            && matches!(
                node.object.kind(),
                RenderKind::CustomPaint {
                    foreground_painter: Some(_),
                    ..
                }
            );
        if node.dirty.contains(DirtyFlags::PAINT) {
            if node.flow_paint_order().is_some() {
                self.paint_flow(id);
            }
            #[cfg(feature = "devtools")]
            let trace = self
                .element_for_render(id)
                .and_then(|element| self.devtools_trace_begin_element(element, TracePhase::Paint));
            let span = self.debug_paint_span(id);
            self.repaint_pictures(id);
            drop(span);
            #[cfg(feature = "devtools")]
            self.devtools_trace_end(trace);
        } else if self.editable_paint_pending(id) {
            self.repaint_editable_painter_parts(id);
        } else {
            self.diagnostics.display_lists_reused += 1;
        }
        // Invoke child painters in the same back-to-front order that the
        // compositor uses for their layers. Only mixed sliver viewports
        // whose children need reordering allocate a slot list.
        let slots = self
            .viewport_paint_slots(id, self.render_live(id, "retained render must remain live"))
            .map(<[usize]>::to_vec);
        // A long list repaints one row among thousands: the clean children
        // are skipped in one pass over the child list, read again only after
        // a child paints, since paint callbacks may change it. A child left
        // pending after its own paint is remembered, and while nothing was
        // marked for paint during this loop (`paint_marks` stands), those
        // are the only children that can be pending at the end.
        let marks = self.paint_marks;
        let mut still_pending = Vec::new();
        let mut index = 0;
        loop {
            let next = {
                let children = visible_paint_children(
                    self.render_live(id, "retained render must remain live"),
                );
                let len = slots.as_ref().map_or(children.len(), Vec::len);
                let mut next = None;
                let mut reused = 0;
                while index < len {
                    let slot = slots.as_ref().map_or(index, |slots| slots[index]);
                    index += 1;
                    let Some(&child) = children.get(slot) else {
                        index = len;
                        break;
                    };
                    if self.renders.get(child.0).is_some_and(|child| {
                        !child.participates_in_paint() || !child.subtree_needs_paint
                    }) {
                        reused += 1;
                        continue;
                    }
                    next = Some(child);
                    break;
                }
                self.diagnostics.display_lists_reused += reused;
                next
            };
            let Some(child) = next else {
                break;
            };
            self.paint_render(child);
            if self.child_paint_pending(child) {
                still_pending.push(child);
            }
        }
        if foreground_painter {
            self.repaint_foreground_painter(id);
        }
        if let Some(config) = capture {
            self.finish_snapshot_paint(id, config);
        }
        // Read the children again rather than trusting their returns: paint
        // callbacks may request paint on a sibling that was already visited.
        let node = self.render_live(id, "retained render must remain live");
        let any_child_pending = || {
            visible_paint_children(node)
                .iter()
                .any(|&child| self.child_paint_pending(child))
        };
        let pending = node.dirty.contains(DirtyFlags::PAINT)
            || self.editable_paint_pending(id)
            || if self.paint_marks == marks {
                let remembered = still_pending
                    .iter()
                    .any(|&child| self.child_paint_pending(child));
                // Skipping the full scan is sound only while every place
                // that sets `subtree_needs_paint` also bumps `paint_marks`.
                debug_assert_eq!(
                    remembered,
                    any_child_pending(),
                    "a child was marked for paint without bumping `paint_marks`"
                );
                remembered
            } else {
                any_child_pending()
            };
        self.render_live_mut(id, "retained render must remain live")
            .subtree_needs_paint = pending;
    }

    /// Whether `child` is a painting render that still needs a paint visit.
    fn child_paint_pending(&self, child: RenderObjectId) -> bool {
        self.renders
            .get(child.0)
            .is_some_and(|child| child.participates_in_paint() && child.subtree_needs_paint)
    }

    fn paint_paragraph_selection(
        &self,
        id: RenderObjectId,
        layout: &incular_text::TextLayout,
        cache: &mut DisplayList,
    ) {
        // A Text under a SelectionArea paints its registered range below
        // the glyphs and outside any TextOverflow::Fade isolation.
        if self.static_selections.is_empty() {
            return;
        }
        let Some(selection) = self
            .element_for_render(id)
            .and_then(|element| self.static_selection_range(element))
        else {
            return;
        };
        let RenderKind::Text {
            selection_color,
            text,
            ..
        } = self.render_live(id, "selected paragraph").object.kind()
        else {
            return;
        };
        for rect in self
            .paragraph_fragment_ranges(id, text.len())
            .filter_map(|fragment| super::text::intersect_paragraph_selection(fragment, selection))
            .flat_map(|range| selection_rects(layout, range, 0., 0., 0.))
        {
            cache.push(PaintCommand::Rect {
                rect,
                color: *selection_color,
            });
        }
    }

    fn editable_paint_pending(&self, id: RenderObjectId) -> bool {
        let node = self.render_live(id, "retained render must remain live");
        node.text_field_state()
            .and_then(|state| state.editable_paint.as_ref())
            .is_some_and(|record| record.pending != 0)
    }

    fn repaint_editable_painter_parts(&mut self, id: RenderObjectId) {
        use incular_rendering::LayerKind;
        let node = self.render_live(id, "retained editor must remain live");
        let kind = node.object.shared_kind();
        let size = node.size;
        let layer = node.object.layers.picture.expect("editor picture layer");
        let Some((LayerKind::Picture { display_list, .. }, _)) = self.compositor.layer(layer)
        else {
            self.repaint_pictures(id);
            return;
        };
        let source = display_list.clone();
        let RenderKind::TextField(field) = &*kind else {
            unreachable!()
        };
        let Some(painters) = &field.painters else {
            self.repaint_pictures(id);
            return;
        };
        let state = self.text_field_state_live_mut(id);
        let mut recording = state
            .editable_paint
            .take()
            .expect("recorded editor painter passes");
        let generation = recording.isolated_clip.map(|_| {
            state.clip_picture_generation = state.clip_picture_generation.wrapping_add(1);
            state.clip_picture_generation
        });
        let mut picture = std::mem::take(&mut self.paint_scratch);
        picture.clear();
        let copy = |target: &mut DisplayList, range: std::ops::Range<usize>| {
            for i in range {
                let mut command = source.commands()[i].clone();
                if recording.isolated_clip == Some(i)
                    && let Some(generation) = generation
                    && let PaintCommand::PushClipRRect {
                        isolation: Some(ref mut clip),
                        ..
                    } = command
                {
                    clip.generation = generation;
                }
                target.push(command);
            }
        };
        let old = recording.slots.clone();
        copy(&mut picture, 0..old[0].start);
        for (slot, delegate) in [painters.background.as_ref(), painters.foreground.as_ref()]
            .into_iter()
            .enumerate()
        {
            let start = picture.commands().len();
            if recording.pending & (1 << slot) == 0 {
                copy(&mut picture, old[slot].clone());
            } else if let Some(delegate) = delegate {
                delegate.record(recording.context, &mut picture);
            }
            recording.slots[slot] = start..picture.commands().len();
            let next = if slot == 0 {
                old[1].start
            } else {
                source.commands().len()
            };
            copy(&mut picture, old[slot].end..next);
        }
        recording.pending = 0;
        self.text_field_state_live_mut(id).editable_paint = Some(recording);
        let bounds = painted_bounds(picture.commands(), size);
        self.compositor
            .update_picture_if_changed(layer, &picture, bounds);
        self.paint_scratch = picture;
    }

    fn update_editable_handle_leaders(
        &mut self,
        id: RenderObjectId,
        field: &TextFieldRender,
        size: Size,
    ) {
        let Some(element) = self.element_for_render(id) else {
            return;
        };
        let links = field.selection_handle_links.as_deref();
        let positions = links
            .and_then(|_| {
                let selection = field.controller.selection_if_set()?;
                let points = self.editable_selection_endpoints(
                    element,
                    selection,
                    field.controller.caret_affinity(),
                )?;
                let clamp = |point: crate::TextSelectionPoint| {
                    Offset::new(
                        point.point.x.clamp(0., size.width),
                        point.point.y.clamp(0., size.height),
                    )
                };
                let start = points.first().copied().map(clamp);
                let end = if selection.is_collapsed() {
                    start
                } else {
                    points.get(1).copied().map(clamp)
                };
                Some([start, end])
            })
            .unwrap_or([None; 2]);
        let node = self
            .renders
            .get_mut(id.0)
            .expect("editable remains live during painting");
        if node
            .object
            .layers
            .update_editable_handle_leaders(&mut self.compositor, links, positions)
        {
            self.sync_render_children(element);
        }
    }

    fn update_paragraph_handle_leaders(&mut self, id: RenderObjectId) {
        use crate::render_object::RenderFeatureState;
        use incular_text::{TextAffinity, TextSelection};

        let node = self.render_live(id, "paragraph remains live during paint");
        let RenderFeatureState::Text(state) = &node.object.feature else {
            return;
        };
        let bindings = state.paragraph_handle_bindings().cloned();
        if bindings.is_none()
            && node
                .object
                .layers
                .paragraph_handle_layer_ids()
                .next()
                .is_none()
        {
            return;
        }
        let Some(element) = self.element_for_render(id) else {
            return;
        };
        let retired = bindings.as_ref().is_some_and(|bindings| {
            self.paragraph_handle_owner(element).as_ref() != Some(&bindings.owner)
        });
        let selections = self.retained_paragraph_selections(element);
        let logical_edges = self
            .selection_area_ancestor(element)
            .and_then(|area| self.static_selections.get(&area).copied());
        let mut endpoints = Vec::new();
        for binding in bindings
            .as_deref()
            .filter(|_| !retired)
            .into_iter()
            .flat_map(|bindings| &bindings.ranges)
        {
            let range = binding.range;
            let Some(selection) = selections.iter().find_map(|selection| {
                if selection.is_collapsed() {
                    (range.start..=range.end)
                        .contains(&selection.extent)
                        .then_some(*selection)
                } else {
                    let intersection = super::text::intersect_paragraph_selection(
                        range,
                        TextRange::new(selection.start(), selection.end()),
                    )?;
                    Some(if selection.base <= selection.extent {
                        TextSelection::new(intersection.start, intersection.end)
                    } else {
                        TextSelection::new(intersection.end, intersection.start)
                    })
                }
            }) else {
                continue;
            };
            let fallbacks = if selection.base <= selection.extent {
                [TextAffinity::Downstream, TextAffinity::Upstream]
            } else {
                [TextAffinity::Upstream, TextAffinity::Downstream]
            };
            for (index, (link, byte)) in binding
                .links
                .iter()
                .zip([selection.base, selection.extent])
                .enumerate()
            {
                let Some(link) = link else {
                    continue;
                };
                let affinity = logical_edges
                    .and_then(|edges| {
                        let point = if index == 0 || selection.is_collapsed() {
                            edges.anchor
                        } else {
                            edges.extent
                        };
                        (point.element == element && point.byte == byte).then_some(point.affinity)
                    })
                    .unwrap_or(fallbacks[if selection.is_collapsed() { 0 } else { index }]);
                if let Some((point, height)) =
                    self.paragraph_caret_metrics(element, byte, affinity, 0.)
                {
                    endpoints.push((link.clone(), point + Offset::new(0., height)));
                }
            }
        }
        let node = self
            .renders
            .get_mut(id.0)
            .expect("paragraph remains live during painting");
        if retired && let RenderFeatureState::Text(state) = &mut node.object.feature {
            state.set_paragraph_handle_bindings(None);
        }
        if node
            .object
            .layers
            .update_paragraph_handle_leaders(&mut self.compositor, endpoints)
        {
            self.sync_render_children(element);
        }
    }

    fn repaint_foreground_painter(&mut self, id: RenderObjectId) {
        let node = self.render_live(id, "custom paint remains live while painting");
        let (kind, size) = (node.object.shared_kind(), node.size);
        let RenderKind::CustomPaint {
            foreground_painter: Some(painter),
            drawing,
            ..
        } = &*kind
        else {
            return;
        };
        let layer = node
            .object
            .layers
            .foreground_picture
            .expect("a foreground painter has a picture layer");
        let mut picture = painter.paint(size);
        if let Some(drawing) = drawing {
            picture.set_picture_cache_hints(drawing.list.picture_cache_hints());
        }
        let bounds = painted_bounds(picture.commands(), size);
        self.compositor
            .update_picture_if_changed(layer, &picture, bounds);
    }

    fn repaint_pictures(&mut self, id: RenderObjectId) {
        let node = self.render_live(id, "retained render must remain live");
        let (kind, size) = (node.object.shared_kind(), node.size);
        let (picture_layer, mut foreground_layer) = (
            node.object.layers.picture,
            node.object.layers.foreground_picture,
        );
        // Taken rather than borrowed: paint callbacks may repaint another
        // node, which then records into a fresh buffer.
        let mut picture = std::mem::take(&mut self.paint_scratch);
        picture.clear();
        #[cfg(debug_assertions)]
        let debug_image_flip = match kind.as_ref() {
            RenderKind::Image {
                image: Some(image),
                debug_image_label,
                ..
            } if self.report_image_paint(image, size, debug_image_label.as_ref()) => Some(
                CoreTransform::translation(Offset::new(0., size.height))
                    .then(CoreTransform::scale_non_uniform(1., -1.)),
            ),
            _ => None,
        };
        #[cfg(debug_assertions)]
        if let Some(transform) = debug_image_flip {
            picture.push(PaintCommand::PushTransform { transform });
        }
        let focus_ring = self.paint_kind(id, &kind, size, &mut picture);
        #[cfg(debug_assertions)]
        if debug_image_flip.is_some() {
            picture.push(PaintCommand::PopTransform);
        }
        // A picture may paint past its box (an offset box shadow, a stroke on
        // the edge); effect layers above it size their input from these
        // bounds, so they cover what was painted, as Flutter's layers do.
        let bounds = if let RenderKind::CustomPaint {
            drawing: Some(drawing),
            ..
        } = &*kind
            && let Some(bounds) = drawing.bounds
        {
            // Static framework masks specify what they paint independently
            // of the layout size their siblings use.
            bounds
        } else if matches!(&*kind, RenderKind::Image { .. }) {
            #[cfg(debug_assertions)]
            let bounds = if let Some(transform) = debug_image_flip {
                let commands = picture.commands();
                transform
                    .transform_rect_bbox(image_picture_bounds(&commands[1..commands.len() - 1]))
            } else {
                image_picture_bounds(picture.commands())
            };
            #[cfg(not(debug_assertions))]
            let bounds = image_picture_bounds(picture.commands());
            bounds
        } else {
            painted_bounds(picture.commands(), size)
        };
        self.render_live_mut(id, "retained render must remain live")
            .dirty
            .remove(DirtyFlags::PAINT);
        if matches!(&*kind, RenderKind::TwoDimensionalScrollView { .. }) {
            let node = self
                .renders
                .get_mut(id.0)
                .expect("painted grid must remain live");
            if node
                .object
                .layers
                .update_grid_edge_picture(&mut self.compositor, &picture, bounds)
                && let Some(element) = self.element_for_render(id)
            {
                self.sync_render_children(element);
            }
        } else if let Some(layer) = picture_layer {
            self.compositor
                .update_picture_if_changed(layer, &picture, bounds);
        }
        match &*kind {
            RenderKind::TextField(field) => self.update_editable_handle_leaders(id, field, size),
            RenderKind::Text { .. } => self.update_paragraph_handle_leaders(id),
            _ => {}
        }
        #[cfg(debug_assertions)]
        if matches!(&*kind, RenderKind::Image { .. }) {
            let node = self
                .renders
                .get_mut(id.0)
                .expect("image remains live while painting");
            if node
                .object
                .layers
                .update_debug_image_filter(&mut self.compositor, debug_image_flip.is_some())
                && let Some(element) = self.element_for_render(id)
            {
                self.sync_render_children(element);
            }
        }
        let node = self.render_live(id, "retained render must remain live");
        if let Some(layer) = node.object.layers.paragraph_selection_picture()
            && let Some(layout) = node.text_layout()
        {
            let bounds = Rect::from_origin_size(Offset::ZERO, size);
            picture.clear();
            picture.push(PaintCommand::PushClip { rect: bounds });
            self.paint_paragraph_selection(id, layout, &mut picture);
            picture.push(PaintCommand::PopClip);
            // Skip an otherwise empty clip pair and its scene commands.
            if picture.commands().len() == 2 {
                picture.clear();
            }
            self.compositor
                .update_picture_if_changed(layer, &picture, bounds);
        }
        let focus_ring = focus_ring.filter(|color| color.alpha > 0);
        if focus_ring.is_some() && foreground_layer.is_none() {
            let node = self
                .renders
                .get_mut(id.0)
                .expect("focused button remains live while painting");
            foreground_layer = Some(
                node.object
                    .layers
                    .ensure_focus_ring_picture(&mut self.compositor),
            );
        }
        // A foreground painter runs after the children have painted.
        if let Some(layer) = foreground_layer
            && !matches!(&*kind, RenderKind::CustomPaint { .. })
        {
            picture.clear();
            let mut foreground_bounds = bounds;
            if let RenderKind::Table {
                border: Some(border),
                ..
            } = &*kind
                && let crate::render_object::RenderFeatureState::TableBorder(geometry) = &self
                    .render_live(id, "bordered table remains live")
                    .object
                    .feature
            {
                // The grid height can be zero even though its explicit
                // border paints. In particular a square top edge extends
                // into the first pixel row and a divider can lie at y=0.
                let mut canvas = incular_rendering::Canvas::default();
                let rect = Rect::from_origin_size(Offset::ZERO, geometry.size);
                border.paint(&mut canvas, rect, &geometry.rows, &geometry.columns);
                picture.extend_from(&canvas.finish());
                foreground_bounds = painted_bounds(picture.commands(), size);
            } else if let RenderKind::RawScrollbar { shape, .. } = &*kind {
                self.paint_explicit_scrollbar(
                    id,
                    size,
                    shape.as_ref().map(|shape| shape.0.as_ref()),
                    &mut picture,
                );
                foreground_bounds = painted_bounds(picture.commands(), size);
            } else if let Some(focus_ring) = focus_ring
                && let RenderKind::Button { border_radius, .. } = *kind
            {
                let inset = 1.0;
                let ring_size = Size::new(
                    (size.width - 2. * inset).max(0.),
                    (size.height - 2. * inset).max(0.),
                );
                picture.push(PaintCommand::Border {
                    rrect: RRect::new(
                        Rect::from_origin_size(Offset::new(inset, inset), ring_size),
                        border_radius,
                    ),
                    border: Border::new(2.0, focus_ring),
                });
            }
            self.compositor
                .update_picture_if_changed(layer, &picture, foreground_bounds);
        }
        #[cfg(debug_assertions)]
        {
            let focus_color = self.debug_focus_color(id);
            let overflow = matches!(
                kind.as_ref(),
                RenderKind::Flex { .. } | RenderKind::Unconstrained { .. }
            );
            let existing = self
                .render_live(id, "retained render must remain live")
                .object
                .layers
                .has_debug_foreground_picture();
            let clip_outline = self.debug_clip_outline(id);
            let debug_padding = match kind.as_ref() {
                RenderKind::Padding { padding }
                    if self.debug_paint_padding || self.debug_paint_size =>
                {
                    Some(*padding)
                }
                _ => None,
            };
            let debug_sliver_padding = matches!(
                kind.as_ref(),
                RenderKind::SliverViewport { config } if self.viewport_needs_debug_padding(config)
            );
            let debug_size = self.debug_paint_size && size.width > 1. && size.height > 1.;
            let debug_baselines = self.debug_paint_baselines
                && size.width > 0.
                && self
                    .render_live(id, "debug baseline render remains live")
                    .baseline
                    .is_some();
            if overflow
                || focus_color.is_some()
                || existing
                || clip_outline.is_some()
                || debug_padding.is_some()
                || debug_sliver_padding
                || debug_size
                || debug_baselines
            {
                picture.clear();
                let mut sliver_guides = Vec::new();
                let clip_label =
                    clip_outline.map(|outline| self.paint_debug_clip_shape(outline, &mut picture));
                if debug_size || debug_padding.is_some() {
                    Self::paint_debug_box_outline(bounds, &mut picture);
                }
                if let Some(padding) = debug_padding {
                    self.paint_debug_padding_box(id, bounds, padding, &mut picture);
                }
                if debug_sliver_padding && let RenderKind::SliverViewport { config } = kind.as_ref()
                {
                    let mut canvas = incular_rendering::Canvas::default();
                    config.delegate.visit_debug_slivers(&mut |sliver| {
                        if let Some(inner) = sliver.padding {
                            incular_rendering::debug_paint_padding(
                                &mut canvas,
                                sliver.bounds,
                                inner,
                            );
                        }
                        if self.debug_paint_size {
                            sliver_guides.push(sliver);
                        }
                    });
                    picture.extend_from(&canvas.finish());
                }
                if overflow {
                    self.paint_debug_overflow_indicator(id, &kind, size, &mut picture);
                }
                if debug_baselines {
                    self.paint_debug_baselines(id, size.width, &mut picture);
                }
                if let Some(color) = focus_color
                    && size.width > 0.0
                    && size.height > 0.0
                {
                    picture.push(PaintCommand::Border {
                        rrect: RRect::uniform(Rect::from_origin_size(Offset::ZERO, size), 0.),
                        border: Border::new(3.0, color),
                    });
                }
                let mut bounds = painted_bounds(picture.commands(), size);
                if let Some(label) = clip_label {
                    let left = bounds.origin.x.min(label.origin.x);
                    let top = bounds.origin.y.min(label.origin.y);
                    let right = (bounds.origin.x + bounds.size.width)
                        .max(label.origin.x + label.size.width);
                    let bottom = (bounds.origin.y + bounds.size.height)
                        .max(label.origin.y + label.size.height);
                    bounds = Rect::from_origin_size(
                        Offset::new(left, top),
                        Size::new(right - left, bottom - top),
                    );
                }
                let node = self
                    .renders
                    .get_mut(id.0)
                    .expect("render remains live while painting");
                let resync = node.object.layers.update_debug_foreground_picture(
                    &mut self.compositor,
                    &picture,
                    bounds,
                    &sliver_guides,
                );
                if resync && let Some(element) = self.element_for_render(id) {
                    self.sync_render_children(element);
                }
            }
        }
        self.paint_scratch = picture;
        self.diagnostics.paints += 1;
        #[cfg(feature = "devtools")]
        if let Some(element) = self.element_for_render(id)
            && let Some(element) = self.elements.get_mut(element.0)
        {
            element.dev.paints += 1;
        }
    }

    /// Paints the opt-in SemanticsDebugger over the already flattened child
    /// scene. Semantic bounds are world-space snapshots, so this overlay does
    /// not participate in the child's retained transform/clip layers and
    /// remains visible when the child picture is reused.
    fn paint_semantics_debugger_overlay(&mut self, output: &mut DisplayList) {
        let Some((label_style, requested_limit, pointer)) = self.semantics_debugger_config() else {
            return;
        };
        let limit =
            requested_limit.min(crate::semantics_debugger::DEFAULT_SEMANTICS_DEBUGGER_NODE_LIMIT);
        let Some(view) = self.root.and_then(|root| self.element_bounds(root)) else {
            return;
        };
        if limit == 0 {
            return;
        }
        // The graph is a forest under the view, which has a node of its own
        // in Flutter: it is the outermost box.
        let paint_order = |tree: &Self, parent, children: &[SemanticNodeId]| {
            tree.semantic_point_order.get(&parent).map_or_else(
                || children.to_vec(),
                |order| order.iter().map(|&(_, child)| child).collect::<Vec<_>>(),
            )
        };
        let roots = paint_order(self, None, self.semantics.roots());
        // The nodes from the front, each with its depth and place among its
        // siblings. A parent comes before its children.
        let mut nodes = Vec::new();
        let mut stack: Vec<_> = roots
            .iter()
            .enumerate()
            .rev()
            .map(|(index, &root)| (root, 1usize, index))
            .collect();
        while nodes.len() < limit
            && let Some((id, level, index)) = stack.pop()
        {
            let Some(node) = self.semantics.node(id) else {
                continue;
            };
            nodes.push((id, level, index));
            let children = paint_order(self, Some(id), &node.children);
            stack.extend(
                children
                    .into_iter()
                    .enumerate()
                    .rev()
                    .map(|(index, child)| (child, level + 1, index)),
            );
        }
        // An outline is as thick as there are levels below the node's own.
        let depth = 1 + nodes.iter().map(|&(_, level, _)| level).max().unwrap_or(0);
        paint_semantics_debug_box(output, view, depth, 0, 0);
        let platform = incular_config::TargetPlatform::current();
        let mut message = String::new();
        for (id, level, index) in nodes {
            let Some(node) = self.semantics.node(id) else {
                continue;
            };
            let bounds = node.bounds;
            if bounds.size.width <= 0. || bounds.size.height <= 0. {
                continue;
            }
            paint_semantics_debug_box(output, bounds, depth - level, index, level);
            message.clear();
            crate::semantics_debugger::write_message(node, platform, &mut message);
            if !message.is_empty() {
                self.paint_semantics_debug_label(output, &label_style, bounds, &message);
            }
        }
        if let Some(pointer) = pointer {
            let disc = Rect::from_origin_size(
                Offset::new(pointer.x - 10., pointer.y - 10.),
                Size::new(20., 20.),
            );
            output.push(PaintCommand::RRect {
                rrect: RRect::uniform(disc, 10.),
                brush: Brush::Solid(Color::rgba(0, 0x90, 0xff, 0x7f)),
            });
        }
    }

    /// Whether a debugger is mounted and needs an accessibility owner.
    #[doc(hidden)]
    #[must_use]
    pub fn has_semantics_debugger(&self) -> bool {
        !self.tracked.semantics_debuggers.is_empty()
    }

    /// Returns actions from recognised debugger gestures, without holding
    /// references into the widget arena while callbacks are dispatched.
    #[doc(hidden)]
    #[must_use]
    pub fn take_semantics_debugger_actions(&self) -> Vec<(Offset, SemanticAction)> {
        let mut actions = Vec::new();
        for &id in &self.tracked.semantics_debuggers {
            if let Some(element) = self.elements.get(id.0)
                && let WidgetKind::SemanticsDebugger { input, .. } = element.widget.kind()
            {
                input.drain_into(&mut actions);
            }
        }
        actions
    }

    pub(super) fn semantics_debugger_config(&self) -> Option<(TextStyle, usize, Option<Offset>)> {
        self.tracked.semantics_debuggers.iter().find_map(|id| {
            let element = self.elements.get(id.0)?;
            if let WidgetKind::SemanticsDebugger {
                label_style,
                max_nodes,
                input,
                ..
            } = element.widget.kind()
            {
                let render = self.renders.get(element.render.0)?;
                if render.size.width <= 0. || render.size.height <= 0. {
                    return None;
                }
                let mut parent = element.parent;
                while let Some(ancestor) = parent {
                    if self.elements.get(ancestor.0).is_some_and(|element| {
                        matches!(element.widget.kind(), WidgetKind::SemanticsDebugger { .. })
                    }) {
                        return None;
                    }
                    parent = self
                        .elements
                        .get(ancestor.0)
                        .and_then(|element| element.parent);
                }
                Some((TextStyle::clone(label_style), *max_nodes, input.pointer()))
            } else {
                None
            }
        })
    }

    fn paint_semantics_debug_label(
        &mut self,
        output: &mut DisplayList,
        style: &TextStyle,
        bounds: Rect,
        message: &str,
    ) {
        let _external_call = self
            .recursion_diagnostics
            .external_text_call("TextEngine::layout_with_options", message);
        let layout = self.text_engine.get_mut().layout_with_options(
            message,
            style,
            TextLayoutOptions::new(Some(bounds.size.width), TextAlign::Center).soft_wrap(true),
        );
        let size = layout.metrics.size;
        let origin = Offset::new(
            bounds.origin.x + (bounds.size.width - size.width) / 2.,
            bounds.origin.y + (bounds.size.height - size.height) / 2.,
        );
        output.push(PaintCommand::PushClip { rect: bounds });
        output.push(PaintCommand::PushTransform {
            transform: CoreTransform::translation(origin),
        });
        for line in layout.lines.iter() {
            for run in line.runs.iter() {
                output.push(PaintCommand::GlyphRun {
                    run: run.clone(),
                    color: style.effective_foreground_color(),
                });
            }
        }
        output.push(PaintCommand::PopTransform);
        output.push(PaintCommand::PopClip);
    }

    /// Paints a scroll view's overscroll glow over its content. Only a
    /// scroll view with a glow indicator has one, so no other view pays for it.
    pub(super) fn paint_overscroll_glow(&self, id: RenderObjectId, cache: &mut DisplayList) {
        let Some(indicator) = self
            .element_for_render(id)
            .and_then(|element| self.scroll_overscroll_indicator(element))
        else {
            return;
        };
        let size = self.renders.get(id.0).map_or(Size::ZERO, |node| node.size);
        indicator.paint_glow(cache, size);
    }

    /// A scroll view's scrollbar as it paints now: geometry and the faded
    /// track and thumb colors.
    fn scrollbar_paint(&self, id: RenderObjectId) -> Option<(ScrollbarGeometry, Color, Color)> {
        // The same geometry pointer handling uses: along the scroll axis, and
        // absent where the scroll behavior gives the view no scrollbar.
        let (controller, geometry) = self.scrollbar_local_geometry(id)?;
        if !geometry.visible {
            return None;
        }
        // Flutter's ScrollbarPainter paints nothing at opacity 0 and scales
        // the track and thumb colors by the fade otherwise.
        let opacity = self.scroll_state_live(id).fade.opacity();
        if opacity <= 0.0 {
            return None;
        }
        let style = controller.scrollbar_style();
        let faded = |color: Color| Color {
            alpha: (f32::from(color.alpha) * opacity).round() as u8,
            ..color
        };
        Some((geometry, faded(style.track_color), faded(style.thumb_color)))
    }

    /// Paints a scroll view's scrollbar track into its picture. The thumb
    /// lives on its own layer ([`Self::sync_scrollbar_thumb`]).
    ///
    /// The neutral desktop ScrollBehavior creates a RawScrollbar without a
    /// radius or shape. Rounded thumbs belong to explicitly styled controls
    /// and must not change this decoration's edges.
    pub(super) fn paint_scrollbar(&self, id: RenderObjectId, cache: &mut DisplayList) {
        if let Some((geometry, track, _)) = self.scrollbar_paint(id)
            && track.alpha > 0
        {
            cache.push(PaintCommand::Rect {
                rect: geometry.track,
                color: track,
            });
        }
    }

    /// Whether a scroll view's scrollbar paints a track now.
    pub(super) fn scrollbar_track_visible(&self, id: RenderObjectId) -> bool {
        self.scrollbar_paint(id)
            .is_some_and(|(_, track, _)| track.alpha > 0)
    }

    /// Moves a scroll view's scrollbar thumb layer to where the thumb is
    /// now. A thumb that only moves leaves every picture as it is.
    pub(super) fn sync_scrollbar_thumb(&mut self, id: RenderObjectId) {
        let thumb = self
            .scrollbar_paint(id)
            .filter(|(.., thumb)| thumb.alpha > 0)
            .map(
                |(geometry, _, color)| crate::render_object::ScrollbarThumbPaint {
                    rect: geometry.thumb,
                    color,
                },
            );
        if let Some(node) = self.renders.get_mut(id.0) {
            node.object
                .layers
                .update_scrollbar_thumb(&mut self.compositor, thumb);
        }
    }

    fn paint_explicit_scrollbar(
        &self,
        id: RenderObjectId,
        size: Size,
        shape: Option<&dyn crate::ShapeBorder>,
        cache: &mut DisplayList,
    ) {
        let Some(scrollbar) = self
            .renders
            .get(id.0)
            .and_then(|node| node.raw_scrollbar_state())
            .and_then(|state| state.scrollbar.as_ref())
        else {
            return;
        };
        let geometry = scrollbar.geometry(size);
        if !geometry.visible {
            return;
        }
        let style = scrollbar.style();
        crate::advanced_scrolling::paint_scrollbar(
            cache,
            geometry,
            style,
            scrollbar.track_paint_colors(),
            scrollbar.track_inner_edge(geometry.track),
            shape,
        );
    }
    /// Finds all paint-visible candidates for an explicit inspector pick.
    /// This is deliberately separate from pointer hit testing: an ignored
    /// gesture target can still draw and should be inspectable.
    #[cfg(feature = "devtools")]
    pub fn devtools_inspector_candidates(&self, point: Offset) -> Vec<(ElementId, Rect, f64)> {
        use incular_core::{Matrix4, Point64, Rect64};

        enum Walk {
            Enter(RenderObjectId, Matrix4),
            Exit {
                element: Option<ElementId>,
                start: usize,
                size: Size,
                paint: Matrix4,
                own_hit: bool,
                edge: bool,
            },
        }

        let Some(root) = self.root.and_then(|root| self.render_id(root)) else {
            return Vec::new();
        };
        let point = Point64::new(f64::from(point.x), f64::from(point.y));
        let mut work = vec![Walk::Enter(root, self.render_world_paint_matrix(root))];
        let mut candidates = Vec::new();
        while let Some(work_item) = work.pop() {
            match work_item {
                Walk::Enter(id, world) => {
                    let Some(node) = self.renders.get(id.0) else {
                        continue;
                    };
                    let kind = node.object.kind();
                    if node.constraints.is_none()
                        || !node.participates_in_paint()
                        || self.hides_render_paint(id, kind)
                        || (matches!(kind, RenderKind::Follower { .. })
                            && !self.follower_content_visible(id))
                    {
                        continue;
                    }
                    let Some(inverse) = world.inverse_xy_plane() else {
                        continue;
                    };
                    let projected = inverse.transform_point(point);
                    let local = Offset::new(projected.x as f32, projected.y as f32);
                    if !local.x.is_finite()
                        || !local.y.is_finite()
                        || !node.object.layers.accepts_clip_hit(kind, node.size, local)
                        || node
                            .parent_sliver_layers
                            .as_ref()
                            .is_some_and(|clips| clips.iter().any(|clip| !clip.contains(local)))
                    {
                        continue;
                    }
                    let own_hit = half_open_hit(node.size, local);
                    // Flutter gives the two logical pixels nearest each edge
                    // priority so a larger widget can still be selected.
                    let edge = own_hit
                        && (local.x < 2.
                            || local.y < 2.
                            || local.x >= node.size.width - 2.
                            || local.y >= node.size.height - 2.);
                    work.push(Walk::Exit {
                        element: self.element_for_render(id),
                        start: candidates.len(),
                        size: node.size,
                        paint: world,
                        own_hit,
                        edge,
                    });
                    let parent_content = world.multiply(self.inspector_content_paint_matrix(id));
                    let child = |child| {
                        Walk::Enter(
                            child,
                            self.inspector_child_paint_matrix(id, child, parent_content),
                        )
                    };
                    if let Some(slots) = self.viewport_paint_slots(id, node) {
                        work.extend(
                            slots
                                .iter()
                                .filter_map(|&slot| node.children.get(slot))
                                .copied()
                                .map(child),
                        );
                    } else {
                        // Stack traversal is last-in, first-out: topmost
                        // paint children are considered first.
                        work.extend(visible_paint_children(node).iter().copied().map(child));
                    }
                }
                Walk::Exit {
                    element,
                    start,
                    size,
                    paint,
                    own_hit,
                    edge,
                } => {
                    if let Some(element) = element
                        && (own_hit || start != candidates.len())
                    {
                        let (width, height) = (f64::from(size.width), f64::from(size.height));
                        let coefficients = paint.columns();
                        let w = coefficients[15];
                        if [
                            w,
                            w + coefficients[3] * width,
                            w + coefficients[7] * height,
                            w + coefficients[3] * width + coefficients[7] * height,
                        ]
                        .iter()
                        .any(|&weight| !weight.is_finite() || weight <= 0.)
                        {
                            continue;
                        }
                        let rect = paint.transform_rect(Rect64::new(0., 0., width, height));
                        let origin = Offset::new(rect.x0 as f32, rect.y0 as f32);
                        if origin.x.is_finite()
                            && origin.y.is_finite()
                            && let Some(size) =
                                Size::maybe_new(rect.width() as f32, rect.height() as f32)
                        {
                            candidates.push((
                                element,
                                edge,
                                width * height,
                                Rect::from_origin_size(origin, size),
                            ));
                        }
                    }
                }
            }
        }
        // Stable sort retains paint traversal among edges and among equal
        // areas. The primary key is edge priority; other hits sort by area.
        candidates.compact_sort_by(|(_, edge_a, area_a, _), (_, edge_b, area_b, _)| {
            edge_b.cmp(edge_a).then_with(|| {
                if *edge_a && *edge_b {
                    std::cmp::Ordering::Equal
                } else {
                    area_a.total_cmp(area_b)
                }
            })
        });
        candidates
            .into_iter()
            .map(|(element, _, area, bounds)| (element, bounds, area))
            .collect()
    }

    pub(super) fn hit_test_render(
        &self,
        id: RenderObjectId,
        point: Offset,
        origin: Offset,
    ) -> Option<RenderObjectId> {
        if self.view_space_overlay_roots.contains(&id) {
            return None;
        }
        let node = self.renders.get(id.0)?;
        if self.misses_outside_bounds(id, node, point, origin) {
            return None;
        }
        if self.layout_overlay_popups.contains(&id) {
            let (result, target) = self.collect_pointer_hit_render(id, point, origin, true, true);
            return result.content_hit.then_some(target).flatten();
        }
        let mounted = self
            .element_for_render(id)
            .and_then(|element| self.elements.get(element.0));
        let kind = mounted.map(|element| element.widget.kind());
        if stale_navigation_fence(kind) {
            return half_open_hit(node.size, point - self.hit_origin(id, node, origin))
                .then_some(id);
        }
        match kind {
            Some(WidgetKind::IgnorePointer { ignoring: true, .. }) => return None,
            Some(
                WidgetKind::AbsorbPointer {
                    absorbing: true, ..
                }
                | WidgetKind::SemanticsDebugger { .. },
            ) => {
                return half_open_hit(node.size, point - self.hit_origin(id, node, origin))
                    .then_some(id);
            }
            _ => {}
        }
        if flow_child_hidden(node.object.kind()) {
            return None;
        }
        if matches!(node.object.kind(), RenderKind::Positioned { .. }) {
            return node
                .children
                .iter()
                .rev()
                .find_map(|child| self.hit_test_render(*child, point, origin + node.offset));
        }
        // A hidden follower has no input subtree. Check this before the
        // transform path (which otherwise falls back to layout placement).
        if matches!(node.object.kind(), RenderKind::Follower { .. })
            && !self.follower_content_visible(id)
        {
            return None;
        }
        if delegates_transformed_hits(node.object.kind()) {
            let (local, _) = self.transformed_hit_position(id, node, point, origin)?;
            for child in node.children.iter().rev() {
                if let Some(hit) = self.hit_test_render(*child, local, Offset::ZERO) {
                    return Some(hit);
                }
            }
            return None;
        }
        let current = self.hit_origin(id, node, origin);
        if matches!(
            node.object.kind(),
            RenderKind::Visibility {
                visible: false,
                interactive: false,
                ..
            }
        ) {
            return None;
        }
        let child_origin = match node.object.kind() {
            RenderKind::TextField(field) => {
                current + super::text::editable_inline_origin(node, field).unwrap_or(Offset::ZERO)
            }
            kind => hit_child_origin(kind, current),
        };
        let hit_children = if foreground_painter_hit(kind, point - current) {
            HitChildren::Listed(&[])
        } else {
            self.hit_children(id, node)
        };
        let children_point = self.matrix_scroll_child_point(node, point, current, child_origin);
        let child_hit =
            match self.indexed_hit_order(id, node, &hit_children, children_point, child_origin) {
                Some(order) => {
                    self.hit_test_children(id, node, order, children_point, child_origin)
                }
                None => {
                    self.hit_test_children(id, node, hit_children, children_point, child_origin)
                }
            };
        if child_hit.is_some() {
            return child_hit;
        }
        self_hit_after_children(kind, node.size, point - current, || {
            mounted.and_then(|element| element.render_context.read::<TextDirection>())
        })
        .then_some(id)
    }
    /// The first of `children` (last painted first) that takes a hit at
    /// `point`, given in `node`'s child space.
    fn hit_test_children(
        &self,
        id: RenderObjectId,
        node: &RenderNode,
        children: impl Iterator<Item = RenderObjectId>,
        point: Offset,
        origin: Offset,
    ) -> Option<RenderObjectId> {
        for child in children {
            let Some(child_point) = wheel_child_hit_point(node.wheel_state(), child, point, origin)
            else {
                continue;
            };
            if self.popup_is_grafted_in(child, id) {
                let (result, target) =
                    self.collect_pointer_hit_render(child, child_point, origin, true, true);
                if result.content_hit && target.is_some() {
                    return target;
                }
            } else if let Some(hit) = self.hit_test_render(child, child_point, origin) {
                return Some(hit);
            }
        }
        None
    }

    /// Whether `point` lies outside `node`'s box and that alone rules out a
    /// hit anywhere in its subtree. Most children of a long list are rejected
    /// here, before any widget lookup. Nodes that hit-test through a
    /// transform can place their content elsewhere. A normal RenderBox
    /// includes its top and left edges but not its right or bottom edges.
    fn misses_outside_bounds(
        &self,
        id: RenderObjectId,
        node: &RenderNode,
        point: Offset,
        origin: Offset,
    ) -> bool {
        if !node.participates_in_paint() {
            return true;
        }
        if let Some(clips) = &node.parent_sliver_layers {
            let local = point - self.hit_origin(id, node, origin);
            if clips.iter().any(|clip| !clip.contains(local)) {
                return true;
            }
        }
        if matches!(node.object.kind(), RenderKind::Positioned { .. })
            || (delegates_transformed_hits(node.object.kind())
                && !matches!(node.object.kind(), RenderKind::FittedBox { .. }))
        {
            return false;
        }
        let local = point - self.hit_origin(id, node, origin);
        let outside = !half_open_hit(node.size, local);
        if outside
            && matches!(node.object.kind(), RenderKind::LayoutBuilder)
            && self.element_for_render(id).is_some_and(|element| {
                matches!(
                    self.elements
                        .get(element.0)
                        .map(|entry| entry.widget.kind()),
                    Some(WidgetKind::LayoutBuilder {
                        constraint_dependent: false,
                        environment: None,
                        ..
                    })
                )
            })
        {
            // A component builder has no Flutter render box of its own.
            // Its synthetic geometry must not block a transformed child
            // outside the component's untransformed layout bounds.
            return false;
        }
        outside
            || (!matches!(node.object.kind(), RenderKind::Gesture)
                && !node
                    .object
                    .layers
                    .accepts_clip_hit(node.object.kind(), node.size, local))
    }

    fn transformed_hit_position(
        &self,
        id: RenderObjectId,
        node: &RenderNode,
        point: Offset,
        origin: Offset,
    ) -> Option<(Offset, bool)> {
        let kind = node.object.kind();
        let local = point - (origin + node.offset);
        let local = if hit_test_transforms_children(kind) {
            if let Some(matrix) = kind.projective_content(node.size) {
                let position = matrix.unproject_xy_plane(incular_core::Point64::new(
                    f64::from(local.x),
                    f64::from(local.y),
                ))?;
                // Like Flutter's inverse planar hit map, either finite
                // nonzero divisor is valid. Camera clipping is paint-only;
                // unproject_xy_plane already rejects the inverse horizon.
                let local = Offset::new(position.x as f32, position.y as f32);
                return (local.x.is_finite() && local.y.is_finite()).then_some((local, false));
            }
            let transform = self.child_content_transform(id);
            let unprojected = transform.inverse_transform_point(local)?;
            if matches!(kind, RenderKind::Transform { .. })
                && (unprojected.x < 0. || unprojected.y < 0.)
                && local == transform.transform_point(Offset::ZERO)
            {
                // The reported top-left is rounded to a view-space Offset.
                // Its inverse can be just below zero on either axis. Preserve
                // the actual inclusive corner without expanding any hit box.
                Offset::ZERO
            } else {
                unprojected
            }
        } else {
            local
        };
        // Flutter's RenderTransform and RenderFollowerLayer delegate the
        // hit to the child without imposing a layout rectangle. A nested
        // transform can move its actual target outside that rectangle.
        if matches!(
            kind,
            RenderKind::Transform { .. } | RenderKind::Follower { .. }
        ) {
            return Some((local, false));
        }
        if matches!(kind, RenderKind::FittedBox { .. }) {
            let child = self.renders.get(node.children.first()?.0)?;
            // FittedBox first gates on its own layout rectangle, then lets
            // the child decide the hit in mapped coordinates. The child
            // can itself transform content beyond its ordinary rectangle.
            return (child.size.width > 0. && child.size.height > 0.).then_some((local, false));
        }
        let child_size = node
            .children
            .first()
            .and_then(|child| self.renders.get(child.0))
            .map_or(node.size, |child| child.size);
        Rect::from_origin_size(Offset::ZERO, child_size)
            .contains(local)
            .then_some((local, true))
    }

    /// Reaches the target Overlay through its real hit-test ancestors,
    /// not through its popup's declaration or its painted rectangle.
    pub(super) fn hit_point_in_measured_overlay(
        &self,
        host: RenderObjectId,
        mut point: Offset,
    ) -> Option<Offset> {
        let mut path = vec![host];
        let mut current = host;
        while !self.view_space_overlay_roots.contains(&current) {
            let Some(parent) = self.renders.get(current.0)?.parent else {
                break;
            };
            path.push(parent);
            current = parent;
        }
        if let Some(space) = self.rendered_overlay_spaces.get(&current) {
            point = self.hit_point_in_measured_overlay(space.host, point)?;
        }
        let mut origin = Offset::ZERO;
        while let Some(id) = path.pop() {
            let node = self.renders.get(id.0)?;
            let kind = node.object.kind();
            if self.misses_outside_bounds(id, node, point, origin)
                || flow_child_hidden(kind)
                || matches!(kind, RenderKind::Follower { .. }) && !self.follower_content_visible(id)
                || matches!(
                    kind,
                    RenderKind::Visibility {
                        visible: false,
                        interactive: false,
                        ..
                    }
                )
            {
                return None;
            }
            let widget = self
                .element_for_render(id)
                .and_then(|element| self.elements.get(element.0))
                .map(|element| element.widget.kind());
            if stale_navigation_fence(widget)
                || matches!(
                    widget,
                    Some(
                        WidgetKind::IgnorePointer { ignoring: true, .. }
                            | WidgetKind::AbsorbPointer {
                                absorbing: true,
                                ..
                            }
                    )
                )
            {
                return None;
            }
            let Some(&next) = path.last() else {
                return Some(point - self.hit_origin(id, node, origin));
            };
            if !self.hit_children(id, node).contains(next) {
                return None;
            }
            if delegates_transformed_hits(kind) {
                (point, _) = self.transformed_hit_position(id, node, point, origin)?;
                origin = Offset::ZERO;
            } else if matches!(kind, RenderKind::Positioned { .. }) {
                origin = origin + node.offset;
            } else {
                let current = self.hit_origin(id, node, origin);
                origin = match kind {
                    RenderKind::TextField(field) => {
                        current
                            + super::text::editable_inline_origin(node, field)
                                .unwrap_or(Offset::ZERO)
                    }
                    _ => hit_child_origin(kind, current),
                };
                point = self.matrix_scroll_child_point(node, point, current, origin);
                point = wheel_child_hit_point(node.wheel_state(), next, point, origin)?;
            }
        }
        None
    }

    /// Keep the ordinary viewport's own hit surface stationary, but give
    /// its child visitor the inverse of the affine transform used by paint.
    /// The shader-based warp deliberately never takes this path.
    fn matrix_scroll_child_point(
        &self,
        node: &RenderNode,
        point: Offset,
        viewport: Offset,
        plain_child_origin: Offset,
    ) -> Offset {
        self.automatic_matrix_content(node)
            .and_then(|matrix| matrix.inverse_transform_point(point - viewport))
            .map_or(point, |local| local + plain_child_origin)
    }

    /// The same coordinate path used by hit testing, not by paint.
    /// Accumulating upwards avoids allocating a path for each listener.
    pub(super) fn pointer_world_to_local(&self, id: RenderObjectId) -> Option<CoreTransform> {
        match self.pointer_local_mapping(id, false)? {
            PointerLocalTransform::Affine(transform) => Some(transform),
            PointerLocalTransform::Projective(_) => None,
        }
    }

    pub(super) fn pointer_listener_mapping(
        &self,
        id: RenderObjectId,
    ) -> Option<PointerLocalTransform> {
        self.pointer_local_mapping(id, true)
    }

    fn pointer_local_mapping(
        &self,
        id: RenderObjectId,
        allow_projective: bool,
    ) -> Option<PointerLocalTransform> {
        use incular_core::Matrix4;

        let mut node = self.renders.get(id.0)?;
        let mut affine = CoreTransform::translation(self.hit_origin(id, node, Offset::ZERO));
        let mut projective: Option<Matrix4> = None;
        let mut current = id;
        while !self.view_space_overlay_roots.contains(&current) {
            let child = current;
            let Some(parent) = node.parent else { break };
            current = parent;
            node = self.renders.get(parent.0)?;
            let origin = self.hit_origin(parent, node, Offset::ZERO);
            let to_parent = if let Some(matrix) = self.automatic_matrix_content(node) {
                CoreTransform::translation(origin).then(matrix)
            } else if hit_test_transforms_children(node.object.kind()) {
                CoreTransform::translation(origin).then(self.child_content_transform(parent))
            } else {
                CoreTransform::translation(hit_child_origin(node.object.kind(), origin))
            };
            if let Some(projection) = node
                .object
                .kind()
                .projective_content(node.size)
                .filter(|_| hit_test_transforms_children(node.object.kind()))
            {
                if !allow_projective {
                    return None;
                }
                let projection =
                    incular_gestures::RawPointerEvent::remove_perspective_transform(projection);
                projective = Some(
                    Matrix4::translation(f64::from(origin.x), f64::from(origin.y), 0.)
                        .multiply(projection)
                        .multiply(projective.unwrap_or_else(|| Matrix4::from_affine(affine))),
                );
            } else if allow_projective
                && let Some(row) = node
                    .wheel_state()
                    .and_then(|wheel| wheel.projected_rows.iter().find(|row| row.render == child))
            {
                let row_projection =
                    incular_gestures::RawPointerEvent::remove_perspective_transform(
                        Matrix4::from_columns(row.flat_to_paint.values.map(f64::from)),
                    );
                projective = Some(
                    Matrix4::from_affine(to_parent)
                        .multiply(row_projection)
                        .multiply(projective.unwrap_or_else(|| Matrix4::from_affine(affine))),
                );
            } else if let Some(projected) = &mut projective {
                *projected = Matrix4::from_affine(to_parent).multiply(*projected);
            } else {
                affine = to_parent.then(affine);
            }
        }
        if let Some(space) = self.rendered_overlay_spaces.get(&current) {
            let world = self.pointer_world_to_local(space.host)?.inverse()?;
            if let Some(projected) = &mut projective {
                *projected = Matrix4::from_affine(world).multiply(*projected);
            } else {
                affine = world.then(affine);
            }
        }
        if let Some(projective) = projective {
            if let Some(projected_affine) = projective.affine_xy_plane() {
                affine = projected_affine;
            } else {
                return Some(PointerLocalTransform::Projective(Rc::new(
                    projective.inverse_xy_plane()?,
                )));
            }
        }
        incular_gestures::HitTestTransform::Paint(affine)
            .resolve()
            .map(PointerLocalTransform::Affine)
    }

    /// Position of `node` in its parent's hit-test space, including the
    /// translations that place translated and persistent-header content.
    fn hit_origin(&self, id: RenderObjectId, node: &RenderNode, origin: Offset) -> Offset {
        let placed = self.precise_sliver_placement(id, node).map_or_else(
            || origin + node.offset,
            |placement| placement.transform_point(origin),
        );
        match node.object.kind() {
            RenderKind::Translate { controller } => placed + controller.offset(),
            RenderKind::PersistentHeader {
                controller,
                axis,
                reverse,
                pinned,
            } => {
                placed
                    + self.persistent_header_translation(id, controller, *axis, *reverse, *pinned)
            }
            _ => placed,
        }
    }

    fn viewport_paint_slots<'a>(
        &'a self,
        id: RenderObjectId,
        node: &RenderNode,
    ) -> Option<&'a [usize]> {
        let RenderKind::SliverViewport { config } = node.object.kind() else {
            return None;
        };
        let element = self
            .element_for_render(id)
            .and_then(|element| self.elements.get(element.0))?;
        // Render children and sliver ids are parallel. sync_render_children
        // also uses these same slots to order their compositor layers.
        debug_assert!(
            node.children.len() == element.children.len()
                && node
                    .children
                    .iter()
                    .zip(&element.children)
                    .all(|(render, child)| self.render_id(*child) == Some(*render)),
            "viewport render children are parallel to its element's children"
        );
        element.sliver_paint_slots(config.paint_order)
    }

    /// A drag, ballistic or driven scroll can ignore hits on its content
    /// without taking the viewport recognizer out of the hit path.
    /// A press that is only holding remains interactive.
    fn viewport_ignores_child_pointers(&self, id: RenderObjectId, kind: &RenderKind) -> bool {
        let controller = match kind {
            RenderKind::Scroll { controller, .. } => controller,
            RenderKind::SliverViewport { config } => &config.controller,
            RenderKind::ListWheelScrollView { config } => config.scroll_interaction().0,
            RenderKind::TwoDimensionalScrollView { config } => {
                return config
                    .scroll_interactions()
                    .iter()
                    .any(|(controller, _, _, _)| {
                        self.scroll_position_ignores_child_pointers(id, controller)
                    });
            }
            _ => return false,
        };
        self.scroll_position_ignores_child_pointers(id, controller)
    }

    fn scroll_position_ignores_child_pointers(
        &self,
        id: RenderObjectId,
        controller: &ScrollController,
    ) -> bool {
        (controller.has_announced_pending_drive()
            || (!self.input.scroll_brackets.is_empty() && controller.drag_suppresses_child_hits())
            || self.input.scroll_flings.iter().any(|driver| {
                driver.ignores_child_pointers
                    && driver.controller == *controller
                    && driver.activity.is_current()
                    && driver.expected_revision == controller.revision()
            }))
            && self
                .element_for_render(id)
                .is_some_and(|element| self.viewport_lease_live(element, controller))
    }

    fn popup_is_grafted_in(&self, popup: RenderObjectId, parent: RenderObjectId) -> bool {
        self.rendered_overlay_spaces
            .get(&popup)
            .and_then(|space| space.graft)
            .is_some_and(|graft| graft.stack == parent)
    }

    /// The children of `node` (`children`, from [`Self::hit_children`]) that
    /// can take a hit at `point`, given in the children's coordinate space,
    /// last painted first; `None` when every child must be visited. An indexed
    /// layout visits only the children its [`ChildHitIndex`] places under the
    /// point, plus those that can be hit outside their box.
    ///
    /// Callers walk the plain child list on `None` rather than through one
    /// iterator type for both cases: the common short walk stays a slice
    /// iteration.
    ///
    /// [`ChildHitIndex`]: super::hit_index::ChildHitIndex
    #[inline]
    fn indexed_hit_order<'a>(
        &self,
        id: RenderObjectId,
        node: &'a RenderNode,
        children: &HitChildren<'_>,
        point: Offset,
        origin: Offset,
    ) -> Option<impl Iterator<Item = RenderObjectId> + 'a> {
        let HitChildren::Listed(children) = children else {
            return None;
        };
        if children.len() < super::hit_index::MIN_INDEXED_CHILDREN {
            return None;
        }
        // Local subtraction must agree with the real walk, which adds
        // child offsets to the origin before subtracting. At large world
        // coordinates f32 rounding can exceed the index's one-pixel pad.
        if origin.x.abs() > 1_048_576. || origin.y.abs() > 1_048_576. {
            return None;
        }
        let point = point - origin;
        self.child_hit_index(id, node, children)?
            .candidates(point.x, point.y)
            .map(|candidates| candidates.map(|index| node.children[index]))
    }

    /// Only use the index for the exact, unprojected render child list.
    /// Even a permutation of the same length can have different hit order.
    fn child_hit_index<'a>(
        &self,
        id: RenderObjectId,
        node: &'a RenderNode,
        children: &[RenderObjectId],
    ) -> Option<&'a super::hit_index::ChildHitIndex> {
        let horizontal = match node.object.kind() {
            RenderKind::Flex { flex, .. } => Some(flex.direction == Axis::Horizontal),
            RenderKind::ListBody { direction } => Some(direction.axis().is_horizontal()),
            RenderKind::Wrap { .. }
            | RenderKind::Table { .. }
            | RenderKind::Stack { .. }
            | RenderKind::OverflowBar { .. }
            | RenderKind::CustomLayout { .. } => None,
            _ => return None,
        };
        if !std::ptr::eq(children, node.children.as_slice())
            || node.wheel_state().is_some()
            || self
                .rendered_overlay_spaces
                .values()
                .any(|space| space.graft.is_some_and(|graft| graft.stack == id))
        {
            return None;
        }
        Some(node.hit_index.get_or_init(|| {
            let mut index = self.spare_hit_index.take().unwrap_or_default();
            index.rebuild(
                horizontal,
                node.children
                    .iter()
                    .map(|&child| self.child_hit_bounds(child, 0)),
            );
            index
        }))
    }

    /// A superset of the points accepted by the bounds check in
    /// `misses_outside_bounds`. Moving transforms and projections can
    /// change without layout, so never cull them here. Positioned and
    /// synthetic builder nodes can delegate beyond their own box; include
    /// that child and propagate invalidations through both wrappers.
    fn child_hit_bounds(
        &self,
        child: RenderObjectId,
        depth: usize,
    ) -> Option<super::hit_index::Bounds> {
        let node = self.renders.get(child.0)?;
        let kind = node.object.kind();
        if matches!(
            kind,
            RenderKind::Translate { .. } | RenderKind::PersistentHeader { .. }
        ) || delegates_transformed_hits(kind)
            || self.precise_sliver_placement(child, node).is_some()
        {
            return None;
        }
        let bounds = super::hit_index::Bounds::new(
            node.offset.x,
            node.offset.y,
            node.size.width,
            node.size.height,
        )?;
        if !matches!(
            kind,
            RenderKind::LayoutBuilder | RenderKind::Positioned { .. }
        ) {
            return Some(bounds);
        }
        let [inner] = node.children[..] else {
            return None;
        };
        if self.measured_overlay_slots.contains_key(&child) {
            return None;
        }
        // Bound both recursive work and accumulated placement rounding.
        // Beyond this, visiting the wrapper is safer than narrowing it.
        if depth >= 8 || node.offset.x.abs() > 65_536. || node.offset.y.abs() > 65_536. {
            return None;
        }
        bounds.with_child(self.child_hit_bounds(inner, depth + 1)?)
    }

    /// Children in reverse paint order. Sliver viewports paint
    /// whole slivers in their SliverPaintOrder; an indexed stack shows one child.
    fn hit_children<'a>(&'a self, id: RenderObjectId, node: &'a RenderNode) -> HitChildren<'a> {
        if children_hidden_by_empty_extent(node)
            || self.viewport_ignores_child_pointers(id, node.object.kind())
        {
            return HitChildren::Listed(&[]);
        }
        if let Some(slots) = self.measured_overlay_slots.get(&id) {
            return HitChildren::Overlay {
                entries: visible_paint_children(node),
                slots,
                pending: None,
            };
        }
        if matches!(node.object.kind(), RenderKind::Stack { .. })
            && let Some(popup) = self.independent_overlay_popup_child(id)
        {
            return HitChildren::Excluding(visible_paint_children(node), popup);
        }
        match self.viewport_paint_slots(id, node) {
            // Read through the slots rather than collected: a pointer event
            // over a long list under a pinned header would otherwise copy
            // every row.
            Some(slots) => HitChildren::Viewport(&node.children, slots),
            None => HitChildren::Listed(visible_paint_children(node)),
        }
    }

    pub(super) fn scrollbar_controller_and_geometry(
        &self,
        render: RenderObjectId,
    ) -> Option<(ScrollController, ScrollbarGeometry)> {
        let (controller, mut geometry) = self.scrollbar_local_geometry(render)?;
        let origin = self.render_viewport_origin(render);
        geometry.track.origin = geometry.track.origin + origin;
        geometry.thumb.origin = geometry.thumb.origin + origin;
        Some((controller, geometry))
    }
    pub(super) fn scrollbar_local_geometry(
        &self,
        render: RenderObjectId,
    ) -> Option<(ScrollController, ScrollbarGeometry)> {
        let node = self.renders.get(render.0)?;
        let (controller, behavior, axis, reverse) = match node.object.kind() {
            RenderKind::Scroll {
                controller,
                behavior,
                axis,
                reverse,
                ..
            } => (controller.clone(), *behavior, *axis, *reverse),
            RenderKind::SliverViewport { config } => (
                config.controller.clone(),
                config.behavior,
                config.axis,
                config.reverse,
            ),
            _ => return None,
        };
        // The thumb runs along the scroll axis: a horizontal view gets a
        // horizontal thumb on its bottom edge, a reversed one starts at the
        // far end of the track.
        let style = controller.scrollbar_style();
        let padding = behavior.automatic_scrollbar_padding;
        let mut geometry = if padding == incular_config::EdgeInsets::ZERO {
            let mut geometry =
                scrollbar_geometry_for_axis(node.size, &controller, style, axis, reverse);
            if behavior.vertical_scrollbar_on_left {
                geometry.track.origin.x = 0.;
                geometry.thumb.origin.x = 0.;
            }
            geometry
        } else {
            use crate::advanced_scrolling::raw_scrollbar::{RawScrollbarStyle, scrollbar_geometry};
            use incular_config::AxisDirection;
            let mut metrics = controller.metrics();
            metrics.axis_direction = match (axis, reverse) {
                (incular_config::Axis::Vertical, false) => AxisDirection::Down,
                (incular_config::Axis::Vertical, true) => AxisDirection::Up,
                (incular_config::Axis::Horizontal, false) => AxisDirection::Right,
                (incular_config::Axis::Horizontal, true) => AxisDirection::Left,
            };
            let padded = scrollbar_geometry(
                metrics,
                controller.content_extent(),
                RawScrollbarStyle {
                    thickness: style.width.min(axis.cross_extent(node.size)).max(0.),
                    min_thumb_extent: style.min_thumb_extent,
                    min_overscroll_thumb_extent: style.min_thumb_extent,
                    padding: Some(padding.into()),
                    ..RawScrollbarStyle::default()
                },
                if behavior.vertical_scrollbar_on_left {
                    TextDirection::Rtl
                } else {
                    TextDirection::Ltr
                },
                node.size,
            );
            ScrollbarGeometry {
                visible: padded.visible,
                track: padded.track,
                thumb: padded.thumb,
                min_scroll_extent: padded.min_scroll_extent,
                max_scroll_extent: padded.max_scroll_extent,
                thumb_travel: padded.thumb_travel,
                axis,
                reverse,
            }
        };
        // Flutter's `ScrollBehavior.buildScrollbar`: only desktop platforms,
        // and only while the behavior keeps scrollbars, get one; Material's
        // gives horizontal scroll views none.
        geometry.visible &= behavior.scrollbar
            && (axis == incular_config::Axis::Vertical || behavior.horizontal_scrollbar);
        Some((controller, geometry))
    }
    pub(super) fn scrollbar_local_point(
        &self,
        render: RenderObjectId,
        point: Offset,
    ) -> Option<Offset> {
        self.render_world_transform(render)
            .inverse_transform_point(point)
    }
    /// Render objects of mounted scroll views, in render-arena order. The
    /// backing buffer is recycled through a thread-local pool, so a frame
    /// that walks the scroll views does not allocate.
    pub(super) fn scroll_view_renders(&self) -> ScrollViewRenders {
        let mut renders = SCROLL_VIEW_SCRATCH
            .try_with(|scratch| std::mem::take(&mut *scratch.borrow_mut()))
            .unwrap_or_default();
        renders.extend(
            self.tracked
                .scroll_views
                .iter()
                .filter_map(|id| self.elements.get(id.0).map(|element| element.render)),
        );
        renders.sort_unstable();
        ScrollViewRenders { renders, next: 0 }
    }

    /// The scroll view whose scrollbar the pointer is over.
    ///
    /// Flutter's `ScrollbarPainter.hitTestInteractive`: touch and trackpad
    /// presses hit the track padded to `_kMinInteractiveSize` around the
    /// thumb, other kinds the track alone. A transparent scrollbar cannot
    /// be pressed, but a hovering mouse over the padded track brings it
    /// into view (`for_hover`).
    pub(super) fn scrollbar_at(
        &self,
        point: Offset,
        kind: crate::raw_input::PointerDeviceKind,
        for_hover: bool,
        hit: &PointerHitTest,
    ) -> Option<RenderObjectId> {
        use crate::raw_input::PointerDeviceKind;
        if self.tracked.scroll_views.is_empty() {
            return None;
        }
        // Start on the real frontmost path, not at the first allocated
        // scroll viewport. An ancestor's foreground still paints over its
        // descendants and takes precedence when their tracks overlap.
        let mut found = None;
        let mut current = hit.target();
        while let Some(render) = current {
            let Some(node) = self.renders.get(render.0) else {
                break;
            };
            if !node.parked
                && let Some((_, geometry)) = self.scrollbar_local_geometry(render)
                && geometry.visible
                && let Some(local) = self.scrollbar_local_point(render, point)
            {
                let padded = scrollbar_min_interactive_rect(geometry.track, geometry.thumb);
                let over = if self.scroll_state_live(render).fade.opacity() == 0.0 {
                    for_hover
                        && kind == PointerDeviceKind::Mouse
                        && scrollbar_rect_contains(padded, local)
                } else {
                    match kind {
                        PointerDeviceKind::Touch | PointerDeviceKind::Trackpad => {
                            scrollbar_rect_contains(padded, local)
                        }
                        _ => scrollbar_rect_contains(geometry.track, local),
                    }
                };
                if over {
                    found = Some(render);
                }
            }
            current = node.parent;
        }
        found
    }
}

/// Maps the contact back into the flat viewport coordinates expected
/// by the live child's normal hit walk. The child still applies its own
/// offset, bounds, clipping and pointer behavior after this projection.
fn wheel_child_hit_point(
    wheel: Option<&crate::render_object::RenderWheelState>,
    child: RenderObjectId,
    point: Offset,
    viewport_origin: Offset,
) -> Option<Offset> {
    let Some(wheel) = wheel else {
        return Some(point);
    };
    let row = wheel
        .projected_rows
        .iter()
        .find(|row| row.render == child)?;
    let flat = row
        .flat_to_paint
        .inverse_transform_point(point - viewport_origin)?;
    Some(viewport_origin + flat)
}

/// `rect` expanded to include the `_kMinInteractiveSize` (48) square centred
/// on the thumb, as in Flutter's scrollbar hit tests.
pub(super) fn scrollbar_min_interactive_rect(rect: Rect, thumb: Rect) -> Rect {
    const MIN_INTERACTIVE_SIZE: f32 = 48.0;
    let center = Offset::new(
        thumb.origin.x + thumb.size.width / 2.0,
        thumb.origin.y + thumb.size.height / 2.0,
    );
    let half = MIN_INTERACTIVE_SIZE / 2.0;
    let left = rect.origin.x.min(center.x - half);
    let top = rect.origin.y.min(center.y - half);
    let right = (rect.origin.x + rect.size.width).max(center.x + half);
    let bottom = (rect.origin.y + rect.size.height).max(center.y + half);
    Rect::from_origin_size(
        Offset::new(left, top),
        Size::new(right - left, bottom - top),
    )
}

/// Whether a render none of whose children claimed the point is itself the
/// retained hit target.
fn retained_self_hit(kind: Option<&WidgetKind>) -> bool {
    if let Some(policy) = scroll_view_hit_policy(kind) {
        return policy == crate::HitTestBehavior::Opaque;
    }
    match kind {
        Some(WidgetKind::Gesture { behavior, .. }) => {
            *behavior != crate::gestures::HitTestBehavior::DeferToChild
        }
        Some(WidgetKind::Draggable { behavior, .. } | WidgetKind::DragTarget { behavior, .. }) => {
            *behavior == crate::gestures::HitTestBehavior::Opaque
        }
        Some(WidgetKind::RawInput { kind, .. }) => {
            use crate::gestures::HitTestBehavior::{DeferToChild, Opaque};
            // MouseRegion adds an annotation even when it does not claim
            // the hit. A non-opaque region, or a translucent region with
            // no hit child, must not intercept the retained tap target.
            match kind.mouse_region_opaque() {
                Some(opaque) => opaque && kind.hit_test_behavior() == Opaque,
                // A translucent RawGestureDetector still gets its raw
                // entry, but with no hit child it does not block a painted
                // sibling's ordinary gesture (e.g. the route barrier).
                None if matches!(kind.as_ref(), RawInputKind::RawGestureDetector { .. }) => {
                    kind.hit_test_behavior() == Opaque
                }
                None => kind.hit_test_behavior() != DeferToChild,
            }
        }
        // Positioned supplies parent layout data; it has no independent
        // hit surface when its child (for example IgnorePointer) declines.
        Some(WidgetKind::Banner { .. } | WidgetKind::Positioned { .. }) => false,
        _ => true,
    }
}

fn delegates_transformed_hits(kind: &RenderKind) -> bool {
    matches!(kind, RenderKind::Transform { .. }) || hit_test_transforms_children(kind)
}

fn hit_test_transforms_children(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::Transform {
            transform_hit_tests: true,
            ..
        } | RenderKind::Scale { .. }
            | RenderKind::InlineScale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. }
            | RenderKind::Follower { .. }
            | RenderKind::FittedBox { .. }
    )
}

/// Origin of a node's children in hit-test space: scroll views translate
/// their content by the scroll offset.
fn hit_child_origin(kind: &RenderKind, current: Offset) -> Offset {
    match kind {
        RenderKind::Scroll {
            controller,
            axis,
            reverse,
            ..
        } => current + scroll_translation(controller, *axis, *reverse),
        RenderKind::SliverViewport { config } => current + sliver_scroll_translation(config),
        _ => current,
    }
}

/// Draws one line's glyph runs. A paragraph layout positions runs within
/// their paragraph, so runs below the first paragraph are drawn as moved
/// copies.
fn push_line_runs(output: &mut DisplayList, line: incular_text::TextLineRef<'_>, color: Color) {
    let origin = line.paint_origin();
    for run in line.runs() {
        let run = if origin == Offset::ZERO {
            run.clone()
        } else {
            let mut moved = (**run).clone();
            moved.origin.x += origin.x;
            moved.origin.y += origin.y;
            Arc::new(moved)
        };
        output.push(PaintCommand::GlyphRun { run, color });
    }
}

/// A `Flow` child its delegate did not paint: neither drawn nor hit.
fn flow_child_hidden(kind: &RenderKind) -> bool {
    matches!(
        kind,
        RenderKind::Transform { slot: Some(slot), .. } if !slot.painted()
    )
}

/// Destination blending can replace the destination even for transparent
/// source pixels, but never in the space around a fitted image or tile.
pub(crate) fn image_picture_bounds(commands: &[PaintCommand]) -> Rect {
    let zero = Rect::from_origin_size(Offset::ZERO, Size::ZERO);
    let (images, clip) = match commands {
        [
            PaintCommand::PushClip { rect },
            images @ ..,
            PaintCommand::PopClip,
        ] => (images, Some(*rect)),
        [
            PaintCommand::PushClipRRect { rrect, .. },
            images @ ..,
            PaintCommand::PopClip,
        ] if rrect.radii == incular_rendering::CornerRadii::ZERO => (images, Some(rrect.rect)),
        _ => (commands, None),
    };
    let (images, transform) = match images {
        [
            PaintCommand::PushTransform { transform },
            images @ ..,
            PaintCommand::PopTransform,
        ] => (images, Some(*transform)),
        _ => (images, None),
    };
    images
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Image { destination, .. } => {
                let destination = transform.map_or(*destination, |transform| {
                    transform.transform_rect_bbox(*destination)
                });
                match clip {
                    Some(clip) => destination.intersection(clip),
                    None => Some(destination),
                }
                .filter(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)
            }
            _ => None,
        })
        .reduce(|a, b| {
            let left = a.origin.x.min(b.origin.x);
            let top = a.origin.y.min(b.origin.y);
            let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
            let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
            Rect::from_origin_size(
                Offset::new(left, top),
                Size::new(right - left, bottom - top),
            )
        })
        .unwrap_or(zero)
}

/// The box of `size` grown to cover the geometry `commands` paint outside
/// it. Text and other commands without cheap bounds count as inside the box.
fn painted_bounds(commands: &[PaintCommand], size: Size) -> Rect {
    let mut bounds = Rect::from_origin_size(Offset::ZERO, size);
    // A fixed stack: this runs on every repaint and must not allocate.
    const MAX_DEPTH: usize = 32;
    let mut transforms = [incular_core::Transform::IDENTITY; MAX_DEPTH];
    let mut depth = 0usize;
    // A copied scene may share pictures; walk their commands in place.
    for command in incular_rendering::expand_pictures(commands) {
        let transform = transforms[depth];
        let local = match command {
            PaintCommand::Rect { rect, .. }
            | PaintCommand::CanvasRect { rect, .. }
            | PaintCommand::HardEdgeRect { rect, .. }
            | PaintCommand::ClipBacking { bounds: rect, .. } => Some(*rect),
            PaintCommand::RRect { rrect, .. } | PaintCommand::Border { rrect, .. } => {
                Some(rrect.rect)
            }
            PaintCommand::LayerImage { destination, .. }
            | PaintCommand::ExternalTexture { destination, .. } => Some(*destination),
            PaintCommand::FillPath { path, .. }
            | PaintCommand::HardEdgePath {
                path, stroke: None, ..
            }
            | PaintCommand::FilteredPath {
                path, stroke: None, ..
            } => path.tight_bounds(),
            PaintCommand::StrokePath { path, stroke, .. }
            | PaintCommand::HardEdgePath {
                path,
                stroke: Some(stroke),
                ..
            }
            | PaintCommand::FilteredPath {
                path,
                stroke: Some(stroke),
                ..
            } => path.tight_bounds().map(|rect| {
                let margin = stroke.width.max(0.) * 0.5 * stroke.miter_limit.max(1.);
                Rect::from_origin_size(
                    Offset::new(rect.origin.x - margin, rect.origin.y - margin),
                    Size::new(
                        rect.size.width + margin * 2.,
                        rect.size.height + margin * 2.,
                    ),
                )
            }),
            PaintCommand::PushTransform { transform: local } => {
                if depth + 1 == MAX_DEPTH {
                    // Too deep to track: keep the box alone.
                    return Rect::from_origin_size(Offset::ZERO, size);
                }
                depth += 1;
                transforms[depth] = transform.then(*local);
                None
            }
            PaintCommand::PopTransform => {
                depth = depth.saturating_sub(1);
                None
            }
            _ => None,
        };
        if let Some(local) = local.filter(|rect| {
            rect.origin.x.is_finite()
                && rect.origin.y.is_finite()
                && rect.size.width.is_finite()
                && rect.size.height.is_finite()
        }) {
            let world = transform.transform_rect_bbox(local);
            let left = bounds.origin.x.min(world.origin.x);
            let top = bounds.origin.y.min(world.origin.y);
            let right =
                (bounds.origin.x + bounds.size.width).max(world.origin.x + world.size.width);
            let bottom =
                (bounds.origin.y + bounds.size.height).max(world.origin.y + world.size.height);
            bounds = Rect::from_origin_size(
                Offset::new(left, top),
                Size::new(right - left, bottom - top),
            );
        }
    }
    bounds
}

/// One node of the semantics debugger: a white box with an outline inside
/// its bounds, or a filled one when it is too small to have an inside.
fn paint_semantics_debug_box(
    output: &mut DisplayList,
    bounds: Rect,
    rank: usize,
    index: usize,
    level: usize,
) {
    let color = crate::semantics_debugger::outline_color(index, level);
    let width = rank as f32 * 2.;
    if width >= bounds.size.width || width >= bounds.size.height {
        output.push(PaintCommand::Rect {
            rect: bounds,
            color,
        });
        return;
    }
    output.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::WHITE,
    });
    output.push(PaintCommand::Border {
        rrect: RRect::uniform(bounds, 0.),
        border: Border::new(width, color),
    });
}
