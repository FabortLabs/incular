use super::super::*;
use crate::tree::reconciliation::ScrollActivityHandoff;
use incular_scroll::{SliverUserScrollDirection, ViewportPositionHandoff};

/// Computes the constrained shrink-wrap size and viewport main-axis extent
/// from content in one place. Initial sizing and convergence corrections
/// below share this calculation so the reported size, the sliver
/// constraints, the controller metrics, and the scroll geometry cannot drift
/// apart. The nonconvergence fallback intentionally keeps the last published
/// size instead (see below).
fn shrink_wrap_viewport_geometry(
    axis: Axis,
    content_extent: f32,
    constraints: Constraints,
    cross_extent: f32,
) -> (Size, f32) {
    let content_extent = content_extent.max(0.);
    let main = if axis.is_vertical() {
        content_extent.clamp(constraints.min_height(), constraints.max_height())
    } else {
        content_extent.clamp(constraints.min_width(), constraints.max_width())
    };
    let size = constraints.constrain(axis.size(main, cross_extent));
    (size, scroll_viewport_extent(axis, size))
}

/// One published sliver-viewport attempt: the size and viewport extent a
/// sliver layout was produced from, the layout it returned, and the content
/// extent published to the controller for it.
///
/// Performing a layout, publishing its metrics, and applying its children
/// happen at different points below, so those values can momentarily describe
/// different attempts. Recording each publication lets the bounded fallback
/// retain a single attempt instead of mixing state across attempts.
#[derive(Clone, Debug)]
struct PublishedViewportAttempt {
    size: Size,
    viewport_extent: f32,
    content_extent: f32,
    open_leading_extent: bool,
    open_trailing_extent: bool,
    layout: crate::scrolling::SliverViewportLayout,
}

impl WidgetTree {
    /// Last layout dimensions exposed by a viewport's indexed top-level sliver.
    #[must_use]
    pub fn viewport_sliver_layout_dimensions(
        &self,
        viewport: ElementId,
        sliver_index: usize,
    ) -> Option<incular_scroll::SliverLayoutDimensions> {
        let render = self.renders.get(self.render_id(viewport)?.0)?;
        let RenderKind::SliverViewport { config } = render.object.kind() else {
            return None;
        };
        if render.dirty.contains(DirtyFlags::LAYOUT) {
            return None;
        }
        config.delegate.sliver_layout_dimensions(sliver_index)
    }

    /// Reports the settings actually installed on a retained persistent header.
    #[must_use]
    pub fn viewport_persistent_header_settings(
        &self,
        viewport: ElementId,
        sliver_index: usize,
    ) -> Option<crate::PersistentHeaderLayoutSettings> {
        let render = self.renders.get(self.render_id(viewport)?.0)?;
        let RenderKind::SliverViewport { config } = render.object.kind() else {
            return None;
        };
        if render.dirty.contains(DirtyFlags::LAYOUT) {
            return None;
        }
        config.delegate.persistent_header_settings(sliver_index)
    }

    /// Publishes one sliver-viewport attempt — geometry plus axis context
    /// committed together — through the viewport's lease, or the checked
    /// context-free write when the render has no element, then records
    /// the attempt for the bounded fallback. Every sliver publication
    /// below routes through the same lease-checked helper as the other
    /// viewport families.
    fn publish_sliver_attempt(
        &mut self,
        viewport_element: Option<ElementId>,
        config: &crate::scrolling::SliverViewportConfig,
        last_published: &mut Option<PublishedViewportAttempt>,
        (size, viewport): (Size, f32),
        position_handoff: Option<ViewportPositionHandoff>,
        layout: crate::scrolling::SliverViewportLayout,
    ) -> crate::scrolling::SliverViewportLayout {
        let content = layout.geometry.scroll_extent.max(0.);
        let open_leading_extent = config.delegate.has_open_leading_extent();
        let open_trailing_extent = config.delegate.has_open_trailing_extent();
        self.publish_scroll_extents(
            viewport_element,
            &config.controller,
            ViewportMetricsUpdate::with_axis(
                content + layout.leading_extent,
                viewport,
                config.axis,
                config.reverse,
                config.physics,
            )
            .with_leading(layout.leading_extent)
            .with_trailing(content)
            .with_open_leading_extent(open_leading_extent)
            .with_open_trailing_extent(open_trailing_extent)
            .with_position_handoff(position_handoff),
        );
        if config.shrink_wrap {
            *last_published = Some(PublishedViewportAttempt {
                size,
                viewport_extent: viewport,
                content_extent: content,
                open_leading_extent,
                open_trailing_extent,
                layout: layout.clone(),
            });
        }
        layout
    }

    /// Scrolls to the item that a mounted
    /// [`ItemScrollController`](incular_scroll::ItemScrollController) asks
    /// for, by the extents known after `layout`. Returns whether the offset
    /// moved, so `layout` no longer describes it.
    fn place_requested_item(
        config: &crate::scrolling::SliverViewportConfig,
        layout: &crate::scrolling::SliverViewportLayout,
        viewport: f32,
    ) -> bool {
        let mut wanted = None;
        config
            .delegate
            .visit_item_slivers(viewport, &mut |sliver, place| {
                sliver.mount(&config.controller, place);
                if wanted.is_none() {
                    wanted = sliver.requested_offset();
                }
            });
        let Some((wanted, replaced)) = wanted else {
            return false;
        };
        let offset = config.controller.offset();
        if replaced {
            // The end of the content moved with the items, and only the next
            // layout knows where to. Its publication applies the range.
            config
                .controller
                .apply_layout_correction_by(wanted - offset);
            return true;
        }
        let end = (layout.geometry.scroll_extent - viewport).max(0.);
        let wanted = wanted.clamp(-layout.leading_extent, end);
        // Long lists round their offsets; chasing the last bit never ends.
        let tolerance = (wanted.abs() * f32::EPSILON * 2.).max(0.01);
        (wanted - offset).abs() > tolerance && config.controller.correct_to(wanted)
    }

    /// Ends the item requests a layout has resolved and reports the visible
    /// items to the controllers of this viewport.
    pub(in crate::tree) fn settle_item_slivers(
        config: &crate::scrolling::SliverViewportConfig,
        laid_out: bool,
    ) {
        let pixels = config.controller.diagnostic_pixels();
        let mut changed = Vec::new();
        config
            .delegate
            .visit_item_slivers(config.controller.viewport_extent(), &mut |sliver, place| {
                changed.extend(sliver.settle(place, pixels, laid_out))
            });
        // Listeners may scroll or read the list, so they run without a
        // borrow of its slivers.
        for items in changed {
            items.announce_visible();
        }
    }

    // These wrappers belong to build, not to wet layout. A dry query
    // can inspect their built children without executing constraint-
    // dependent LayoutBuilders or assigning any render geometry.
    fn materialize_header_dry_builders(
        &mut self,
        root: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let mut pending = vec![root];
        while let Some(render) = pending.pop() {
            match self.layout_builder_uses_constraints(render) {
                Some(false) => self.materialize_layout_builder(render, constraints)?,
                Some(true) => continue,
                None => {}
            }
            if let Some(node) = self.renders.get(render.0) {
                pending.extend(node.children.iter().rev().copied());
            }
        }
        Ok(())
    }

    /// Find the first live row in the old cache, without treating a parked
    /// keep-alive as Flutter's attached leading child.
    fn fixed_sliver_leading_child(
        &self,
        viewport: ElementId,
    ) -> Option<crate::scrolling::SliverChildId> {
        let viewport = self.elements.get(viewport.0)?;
        viewport
            .sliver_child_ids()
            .iter()
            .copied()
            .zip(viewport.children.iter().copied())
            .find_map(|(id, element)| {
                let element = self.elements.get(element.0)?;
                let render = self.renders.get(element.render.0)?;
                (id.item_index().is_some() && !render.parked).then_some(id)
            })
    }

    /// Measures materialized sliver children. Returns `(pass_changed,
    /// mapping_changed)`: whether any measurement changed, and whether
    /// any element moved index this pass (which suppresses that pass's
    /// anchor correction so structural edits keep pixels).
    fn measure_sliver_children(
        &mut self,
        id: RenderObjectId,
        config: &crate::scrolling::SliverViewportConfig,
        sliver_layout: &crate::scrolling::SliverViewportLayout,
        record_measurements: bool,
        previous_leading_child: Option<crate::scrolling::SliverChildId>,
    ) -> Result<(bool, bool), TreeError> {
        let mapping_changed = self.reconcile_sliver_children(id, config, sliver_layout)?;
        let child_count = self
            .render_live(id, "sliver viewport render must remain live")
            .children
            .len()
            .min(sliver_layout.children.len());
        let mut pass_changed = false;
        // The published content extent, which the reversed scroll translation
        // mirrors against too.
        let content_extent =
            sliver_layout.geometry.scroll_extent.max(0.) + sliver_layout.leading_extent;
        let viewport = config.controller.viewport_extent();
        let origin = sliver_precision_origin(
            config.controller.offset(),
            viewport + config.cache_extent.resolve(viewport),
        );
        config.retained_scroll_origin.set(origin);
        // A fixed sliver with an overlapping cache inserts new leading
        // rows from the retained child backwards. Builder callbacks in
        // Incular run during layout, so reverse just this measurement
        // prefix, not the retained child order or the paint order.
        let prepend = previous_leading_child.and_then(|anchor| {
            let children = &sliver_layout.children[..child_count];
            let live = |child: &crate::scrolling::SliverChildLayout| {
                child.id.item_index().is_some() && !child.placement.is_hidden()
            };
            let start = children.iter().position(live)?;
            let end = children
                .iter()
                .position(|child| child.id == anchor && live(child))?;
            (end > start + 1 && children[start..end].iter().all(live)).then_some(start..end)
        });
        for index in (0..child_count).map(|index| match &prepend {
            Some(range) if range.contains(&index) => range.end - 1 - (index - range.start),
            _ => index,
        }) {
            let child = self
                .render_live(id, "sliver viewport render must remain live")
                .children[index];
            let layout = &sliver_layout.children[index];
            if layout.placement == crate::scrolling::SliverChildPlacement::Parked {
                continue;
            }
            if layout.placement == crate::scrolling::SliverChildPlacement::DryMeasureOnly {
                self.materialize_header_dry_builders(child, layout.constraints)?;
                let measured = match self.dry_layout_size(child, layout.constraints) {
                    Some(size) => size,
                    None if cfg!(debug_assertions) => {
                        return Err(TreeError::InvalidWidgetConfiguration {
                            widget: "SliverResizingHeader",
                            reason: "Cannot compute the header child's dry size; provide a max-extent prototype".into(),
                        });
                    }
                    None => Size::ZERO,
                };
                if record_measurements {
                    pass_changed |= config
                        .delegate
                        .set_child_extent(layout.id, config.axis.main_extent(measured));
                }
                continue;
            }
            self.layout_render(child, layout.constraints)?;
            let measured = config.axis.main_extent(
                self.render_live(child, "sliver child render must remain live")
                    .size,
            );
            if record_measurements {
                pass_changed |= config.delegate.set_child_extent(layout.id, measured);
            }
            if layout.placement.is_hidden() {
                continue;
            }
            // Flutter mirrors a reversed axis when painting
            // (`RenderViewport.computeAbsolutePaintOffset`): scroll position
            // `p` of a child with extent `e` sits at `content - p - e` in the
            // retained content, which the scroll translation then shifts.
            // A child growing in reverse from a center keeps its trailing
            // edge, the edge nearer the center, at its estimated place.
            let position = if sliver_layout.grows_in_reverse(layout) {
                layout.offset + f64::from(layout.extent) - f64::from(measured)
            } else {
                layout.offset
            };
            let local = position - f64::from(origin);
            let main = if config.reverse {
                f64::from(sliver_mirror_origin(content_extent)) - local - f64::from(measured)
            } else {
                local
            };
            let offset = config.axis.offset(main as f32, layout.cross_offset);
            let precise = if config.reverse
                && layout.placement == crate::scrolling::SliverChildPlacement::Pinned
            {
                // Form the small viewport-space difference before adding
                // the content transform back. Keep its fractional bits
                // through the affine layer rather than rounding it to f32.
                let controller = &config.controller;
                let scroll = f64::from(controller.offset());
                let actual = f64::from(controller.viewport_extent())
                    - (position - scroll)
                    - f64::from(measured);
                let translation = sliver_scroll_translation(config);
                let main = actual - f64::from(scroll_delta_for_axis(config.axis, translation));
                let cross = f64::from(layout.cross_offset);
                let (x, y) = if config.axis.is_horizontal() {
                    (main, cross)
                } else {
                    (cross, main)
                };
                Some(CoreTransform::from_coefficients([1., 0., 0., 1., x, y]))
            } else {
                None
            };
            let placement_changed = if let Some(precise) = precise {
                self.precise_sliver_placements.insert(child, (id, precise)) != Some((id, precise))
            } else {
                !self.precise_sliver_placements.is_empty()
                    && self.precise_sliver_placements.remove(&child).is_some()
            };
            let (layer, moved) =
                self.place_render(child, offset, "sliver child render must remain live");
            if moved || placement_changed {
                // Every semantic bound below the child moved with it.
                self.mark_render_semantics(child, SemanticsDirty::Bounds);
            }
            self.compositor.update_transform(
                layer,
                precise.unwrap_or_else(|| CoreTransform::translation(offset)),
            );
        }
        Ok((pass_changed, mapping_changed))
    }

    pub(super) fn layout_sliver_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        _children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::SliverViewport { ref config } => {
                if cfg!(debug_assertions) {
                    if config
                        .cross_axis_direction
                        .is_some_and(|cross| cross.axis() == config.axis)
                    {
                        return Err(TreeError::InvalidWidgetConfiguration {
                            widget: if config.shrink_wrap {
                                "RenderShrinkWrappingViewport"
                            } else {
                                "RenderViewport"
                            },
                            reason:
                                "The axis direction and cross-axis direction must be perpendicular."
                                    .into(),
                        });
                    }
                    incular_rendering::ViewportConstraintError::check(
                        config.axis,
                        constraints,
                        config.shrink_wrap,
                    )
                    .map_err(TreeError::UnboundedViewport)?;
                }
                // Axis context publishes with the geometry below — never
                // ahead of the claim — so a rejected viewport leaves both
                // untouched.
                // First layout has no previously painted row to preserve.
                // Changing estimated extents must not move a caller's literal
                // initial pixel position to keep a provisional row in place.
                let has_prior_layout = self
                    .render_live(id, "sliver viewport render must remain live")
                    .constraints
                    .is_some();
                let mut size = sliver_viewport_size(config.axis, constraints, config.shrink_wrap);
                let mut viewport_extent = scroll_viewport_extent(config.axis, size);
                let cross_extent = config.axis.cross_extent(size);
                let make_constraints = |scroll_offset: f32, viewport: f32| {
                    let cache_extent = config.cache_extent.resolve(viewport);
                    // Match RenderViewport's forward layout contract for
                    // overscroll: a negative scroll position is represented
                    // as leading overlap and a reduced paint extent, while
                    // the sliver scroll offset itself stays non-negative.
                    // Slivers always lay out in scroll space; a reversed
                    // axis is mirrored when the children are positioned.
                    let overlap = scroll_offset.min(0.);
                    let mut sliver = SliverConstraints::new(
                        config.axis,
                        config.reverse,
                        scroll_offset.max(0.),
                        0.,
                        overlap,
                        (viewport + overlap).max(0.),
                        cross_extent,
                        viewport,
                        viewport + cache_extent * 2.,
                        -cache_extent,
                    );
                    sliver.text_direction = config.text_direction;
                    sliver.cross_axis_direction = config.effective_cross_axis_direction();
                    sliver.user_scroll_direction =
                        match config.controller.user_scroll_direction_sign() {
                            -1 => SliverUserScrollDirection::Forward,
                            1 => SliverUserScrollDirection::Reverse,
                            _ => SliverUserScrollDirection::Idle,
                        };
                    sliver.safe_insets = config.safe_insets;
                    sliver
                };
                let explicit_corrections = std::cell::Cell::new(0u64);
                // Flutter RenderViewport permits ten layout attempts per
                // top-level sliver, including the final successful attempt.
                // Shrink-wrap retains Incular's separate convergence guard.
                let max_corrections = if config.shrink_wrap {
                    10
                } else {
                    (config.delegate.sliver_count().max(1) as u64)
                        .saturating_mul(10)
                        .saturating_sub(1)
                };
                let perform_layout = |offset, viewport| {
                    let starting_offset = config.controller.offset();
                    let mut candidate_offset = offset;
                    loop {
                        let layout = config
                            .delegate
                            .perform_layout(make_constraints(candidate_offset, viewport));
                        // A correction is a request to retry, not valid content
                        // geometry. Publishing it would clamp against the empty
                        // range that accompanies the correction.
                        let Some(delta) = layout.geometry.scroll_offset_correction else {
                            return Ok(layout);
                        };
                        if explicit_corrections.get() >= max_corrections
                            || !config.controller.apply_layout_correction_by(delta)
                        {
                            break;
                        }
                        explicit_corrections.set(explicit_corrections.get() + 1);
                        candidate_offset = config.controller.offset();
                    }
                    // Do not leave the controller at an unvalidated attempt
                    // if a custom sliver keeps returning corrections.
                    config
                        .controller
                        .apply_layout_correction_by(starting_offset - config.controller.offset());
                    Err(TreeError::InvalidWidgetConfiguration {
                        widget: "SliverViewport",
                        reason: "sliver scroll offset correction did not converge".into(),
                    })
                };
                // Records each metrics publication so the bounded fallback can
                // retain the last published attempt as one consistent frame.
                // Only shrink-wrapping viewports need it: fixed viewports
                // never resize from content, so they have no cross-attempt
                // size to reconcile.
                //
                // Attached metric write, claimed once per layout: every
                // publication below inherits this claim through the
                // viewport's lease, including the bounded-fallback
                // republish, which restates identical values.
                let viewport_element = self.element_for_render(id);
                let previous_offset = viewport_element
                    .and_then(|element| self.elements.get(element.0)?.scrolling_state.as_ref())
                    .and_then(|state| state.sliver_layout_offset);
                let externally_scrolled =
                    previous_offset.is_some_and(|previous| previous != config.controller.offset());
                let previous_leading_child = viewport_element
                    .filter(|_| {
                        previous_offset
                            .is_some_and(|previous| previous > config.controller.offset())
                            && config
                                .delegate
                                .single_sliver_mounts_prepended_children_in_reverse()
                    })
                    .and_then(|viewport| self.fixed_sliver_leading_child(viewport));
                // Flutter retains the PagePosition on controller replacement
                // and reapplies the new controller's fraction to that page.
                // Read the old lease before claiming; a failed claim must not
                // change the incoming or outgoing controller's position.
                let uses_page_geometry = config.physics.page_geometry_fraction().is_some();
                let mut handoff = viewport_element.and_then(|element| {
                    let old = self.scroll_attachments.get(&element)?.first()?.controller();
                    if old == &config.controller
                        || old.is_fixed_viewport_offset()
                        || config.controller.is_fixed_viewport_offset()
                    {
                        return None;
                    }
                    if uses_page_geometry {
                        return old.page_for_handoff().map(ViewportPositionHandoff::Page);
                    }
                    // Flutter's ScrollPosition belongs to the mounted
                    // Scrollable, not its replacement controller handle.
                    config
                        .preserve_scroll_position_on_rebuild
                        .then(|| ViewportPositionHandoff::Pixels(old.offset()))
                });
                if let Some(viewport) = viewport_element {
                    let preserve_driven_activity = config.start_fresh_scroll_position
                        && config.restoration_bucket.is_none()
                        && matches!(handoff, Some(ViewportPositionHandoff::Pixels(_)))
                        && self
                            .scroll_attachments
                            .get(&viewport)
                            .and_then(|leases| leases.first())
                            .is_some_and(|lease| {
                                let old = lease.controller();
                                let direction = old.metrics().axis_direction;
                                direction.axis() == config.axis
                                    && direction.is_reversed() == config.reverse
                                    && old.attached_physics()
                                        == config.physics.with_device_pixel_ratio(
                                            self.environment.scale_factor as f32,
                                        )
                            });
                    self.claim_scroll_viewport_with_startup(
                        viewport,
                        &config.controller,
                        uses_page_geometry.then_some(handoff.is_none()),
                        config.start_fresh_scroll_position,
                        if preserve_driven_activity {
                            ScrollActivityHandoff::Driven
                        } else {
                            ScrollActivityHandoff::None
                        },
                    )?;
                    self.sync_viewport_restoration(
                        viewport,
                        &config.controller,
                        config.restoration_bucket.as_ref(),
                        config.physics.page_geometry_fraction(),
                    );
                    // A restored snapshot replaces the live viewport
                    // position, even when the rebuilt view chose a new
                    // implicit controller. Without saved data, keep the
                    // ordinary descriptor handoff intact.
                    if handoff.is_some()
                        && config.restoration_bucket.is_some()
                        && config.controller.has_pending_restored_offset()
                    {
                        handoff = None;
                        if uses_page_geometry {
                            self.scroll_attachments[&viewport][0].set_page_viewport(Some(true));
                        }
                    }
                }
                let position_before = incular_scroll::OwnedDrive {
                    offset: config.controller.offset(),
                    revision: config.controller.revision(),
                };
                let mut item_requested = false;
                config
                    .delegate
                    .visit_item_slivers(viewport_extent, &mut |sliver, place| {
                        sliver.mount(&config.controller, place);
                        item_requested |= sliver.has_request();
                    });
                // Moves a laid-out attempt to the requested item. The extents
                // known around it change with the offset, so the place
                // settles over a few attempts.
                let place_item =
                    |tree: &mut Self,
                     last_published: &mut Option<PublishedViewportAttempt>,
                     (size, viewport): (Size, f32),
                     mut layout: crate::scrolling::SliverViewportLayout| {
                        const ATTEMPTS: usize = 4;
                        for _ in 0..ATTEMPTS {
                            if !Self::place_requested_item(config, &layout, viewport) {
                                break;
                            }
                            layout = tree.publish_sliver_attempt(
                                viewport_element,
                                config,
                                last_published,
                                (size, viewport),
                                None,
                                perform_layout(config.controller.offset(), viewport)?,
                            );
                        }
                        Ok::<_, TreeError>(layout)
                    };
                let mut last_published: Option<PublishedViewportAttempt> = None;
                let structural_probe = std::cell::Cell::new(false);
                let stabilize_range =
                    |tree: &mut Self,
                     last_published: &mut Option<PublishedViewportAttempt>,
                     (size, viewport): (Size, f32),
                     candidate: crate::scrolling::SliverViewportLayout| {
                        let offset = config.controller.offset();
                        let estimated_end = (candidate.geometry.scroll_extent - viewport).max(0.);
                        if !config.shrink_wrap
                            && !uses_page_geometry
                            && config.physics.is_range_maintaining()
                            && offset <= config.controller.max_offset()
                            && offset > estimated_end
                        {
                            // Reconciliation can invalidate a rebuilt lazy
                            // delegate's retained estimates. Sample the reachable
                            // end before a provisional clamp loses the old
                            // pixels, then lay out again at the measured range.
                            let probe = perform_layout(estimated_end, viewport)?;
                            let (_, mapping) = tree.measure_sliver_children(
                                id,
                                config,
                                &probe,
                                true,
                                previous_leading_child,
                            )?;
                            structural_probe.set(structural_probe.get() || mapping);
                            tree.publish_sliver_attempt(
                                viewport_element,
                                config,
                                last_published,
                                (size, viewport),
                                None,
                                perform_layout(estimated_end, viewport)?,
                            );
                            perform_layout(config.controller.offset(), viewport)
                        } else {
                            Ok(candidate)
                        }
                    };
                if config.restoration_bucket.is_some()
                    && config.controller.offset() == 0.
                    && config.controller.has_pending_restored_offset()
                    && !config.shrink_wrap
                {
                    // Learn the leading rows' real extents before applying
                    // a deep saved position. A uniform range can then seek
                    // without enumerating the skipped prefix.
                    let leading = perform_layout(0., viewport_extent)?;
                    self.measure_sliver_children(
                        id,
                        config,
                        &leading,
                        true,
                        previous_leading_child,
                    )?;
                }
                // A retained pixel position is already known, so do not
                // materialize a throwaway window at the new handle's initial
                // offset before the extent publication transfers ownership.
                let initial_pixels = match handoff {
                    Some(ViewportPositionHandoff::Pixels(pixels)) => pixels,
                    _ => config.controller.offset(),
                };
                let mut initial_layout = perform_layout(initial_pixels, viewport_extent)?;
                if handoff.is_none()
                    && !config.shrink_wrap
                    && !uses_page_geometry
                    && !config.delegate.has_open_trailing_extent()
                    && !config.controller.has_pending_restored_offset()
                    && let Some(requested) = config.controller.pending_initial_pixel_offset()
                    && requested > (initial_layout.geometry.scroll_extent - viewport_extent).max(0.)
                    && config.delegate.can_sample_startup_extents()
                {
                    config.delegate.seed_uniform_scroll_positions();
                    // A counted variable sliver may still be using only its
                    // fallback estimate, even in an already-mounted viewport
                    // with a replacement controller. Measure the leading cache
                    // before metrics consume and clamp its pending initial pixels.
                    self.measure_sliver_children(
                        id,
                        config,
                        &initial_layout,
                        true,
                        previous_leading_child,
                    )?;
                    initial_layout = perform_layout(initial_pixels, viewport_extent)?;
                }
                let initial_layout = if handoff.is_none() {
                    stabilize_range(
                        self,
                        &mut last_published,
                        (size, viewport_extent),
                        initial_layout,
                    )?
                } else {
                    initial_layout
                };
                // Content extent the current size/viewport were computed
                // from. Fixed-size viewports never consult it; shrink-wrap
                // viewports keep it in sync below as measurement converges.
                let mut sized_content = initial_layout.geometry.scroll_extent.max(0.);

                // A shrink-wrapping viewport derives its own main-axis size
                // from the sliver geometry. The first pass supplies only a
                // size estimate. Publishing its provisional dimensions would
                // reset an active bounce (e.g. 140 -> 0 -> 140 for a ListView
                // under an unbounded Column), even though the range is steady.
                let measured_layout = if config.shrink_wrap {
                    (size, viewport_extent) = shrink_wrap_viewport_geometry(
                        config.axis,
                        sized_content,
                        constraints,
                        cross_extent,
                    );
                    let offset = if handoff.is_some() {
                        initial_pixels
                    } else {
                        config.controller.offset()
                    };
                    perform_layout(offset, viewport_extent)?
                } else {
                    initial_layout
                };
                self.publish_sliver_attempt(
                    viewport_element,
                    config,
                    &mut last_published,
                    (size, viewport_extent),
                    handoff,
                    measured_layout,
                );

                // Extent updates can clamp a restored/programmatic offset or
                // establish the physical origin of a reversed viewport. One
                // corrective layout keeps geometry and the retained range in
                // the same coordinate space from the first frame.
                let mut sliver_layout = self.publish_sliver_attempt(
                    viewport_element,
                    config,
                    &mut last_published,
                    (size, viewport_extent),
                    None,
                    perform_layout(config.controller.offset(), viewport_extent)?,
                );

                // Hygiene: establish row identity before any anchor is
                // taken, so the anchor never compares transferred
                // guesses. Seeds the structural flag: keyed moves keep
                // pixels for the whole call, refinements still correct.
                let mut structural = self.reconcile_sliver_children(id, config, &sliver_layout)?;
                let candidate = stabilize_range(
                    self,
                    &mut last_published,
                    (size, viewport_extent),
                    perform_layout(config.controller.offset(), viewport_extent)?,
                )?;
                structural |= structural_probe.get();
                sliver_layout = self.publish_sliver_attempt(
                    viewport_element,
                    config,
                    &mut last_published,
                    (size, viewport_extent),
                    None,
                    candidate,
                );

                if item_requested {
                    sliver_layout = place_item(
                        self,
                        &mut last_published,
                        (size, viewport_extent),
                        sliver_layout,
                    )?;
                }

                const ORDINARY_SWEEPS: usize = 3;
                const MAX_GROWING_CACHE_SWEEPS: usize = 32;
                let mut converged = false;
                for sweep in 1..=MAX_GROWING_CACHE_SWEEPS {
                    let offset_before = config.controller.offset();
                    let corrections_before = explicit_corrections.get();
                    let anchor_before = has_prior_layout
                        .then(|| sliver_anchor(&sliver_layout, offset_before))
                        .flatten();
                    let (pass_changed, mapping_changed) = self.measure_sliver_children(
                        id,
                        config,
                        &sliver_layout,
                        true,
                        previous_leading_child,
                    )?;
                    structural |= mapping_changed;
                    // Shrink-wrapping viewports derive size from content, so a
                    // layout whose content no longer matches the size must
                    // re-run with consistent constraints even when no child
                    // measurement changed (viewport-dependent content can move
                    // under a fixed child set). Child-measurement changes and
                    // viewport/geometry changes are distinct reasons for
                    // another pass; stability is established only when both
                    // are quiet, all within this loop's existing bound.
                    let mut geometry_synced = false;
                    if config.shrink_wrap {
                        let authoritative = sliver_layout.geometry.scroll_extent.max(0.);
                        if (authoritative - sized_content).abs() > f32::EPSILON {
                            sized_content = authoritative;
                            (size, viewport_extent) = shrink_wrap_viewport_geometry(
                                config.axis,
                                authoritative,
                                constraints,
                                cross_extent,
                            );
                            geometry_synced = true;
                        }
                    }
                    if !pass_changed && !geometry_synced {
                        if item_requested {
                            sliver_layout = place_item(
                                self,
                                &mut last_published,
                                (size, viewport_extent),
                                sliver_layout,
                            )?;
                            if config.controller.offset() != offset_before {
                                continue;
                            }
                        }
                        converged = true;
                        break;
                    }
                    let candidate = stabilize_range(
                        self,
                        &mut last_published,
                        (size, viewport_extent),
                        perform_layout(offset_before, viewport_extent)?,
                    )?;
                    structural |= structural_probe.get();
                    let mut next_layout = self.publish_sliver_attempt(
                        viewport_element,
                        config,
                        &mut last_published,
                        (size, viewport_extent),
                        None,
                        candidate,
                    );
                    // Publishing the measured extents may clamp the offset.
                    // Recompute the layout after updating extents before
                    // comparing anchors.
                    let offset_after_extent = config.controller.offset();
                    if offset_after_extent != offset_before {
                        next_layout = self.publish_sliver_attempt(
                            viewport_element,
                            config,
                            &mut last_published,
                            (size, viewport_extent),
                            None,
                            perform_layout(offset_after_extent, viewport_extent)?,
                        );
                    }
                    // A structural layout keeps pixels: moved or replaced
                    // slots address different rows now, so comparing them
                    // would correct for the edit itself, not a refinement. The
                    // flag is sticky because later passes see a stable
                    // mapping; genuine refinements then correct as before.
                    // Anchor at rest only. Measurements reached while moving
                    // must not feed back into the caller's requested pixels,
                    // including the exact final position of a driven scroll.
                    // Dry-only children are provisional text/box
                    // measurements. Moving into or out of their temporary
                    // placement is not a change to a lazy row's scroll anchor.
                    let is_dry = |child: &crate::scrolling::SliverChildLayout| {
                        child.placement == crate::scrolling::SliverChildPlacement::DryMeasureOnly
                    };
                    if item_requested {
                        // The requested item is the anchor.
                        next_layout = place_item(
                            self,
                            &mut last_published,
                            (size, viewport_extent),
                            next_layout,
                        )?;
                    } else if !structural
                        && !externally_scrolled
                        && corrections_before == explicit_corrections.get()
                        && let Some((anchor_id, anchor_offset)) = anchor_before
                        && !sliver_layout.children.iter().any(is_dry)
                        && !next_layout.children.iter().any(is_dry)
                        && !crate::scrolling::sliver_uses_explicit_scroll_corrections(
                            &*config.delegate,
                            anchor_id,
                        )
                        && let Some(updated) = next_layout
                            .children
                            .iter()
                            .find(|child| child.id == anchor_id)
                    {
                        // Compare visual positions, not raw content offsets.
                        let delta = (updated.offset - f64::from(offset_after_extent))
                            - (anchor_offset - f64::from(offset_before));
                        if delta.is_finite() && delta.abs() > f64::from(f32::EPSILON) {
                            let corrected = ((f64::from(offset_after_extent) + delta) as f32)
                                .max(config.controller.min_offset());
                            if config.controller.correct_to(corrected) {
                                next_layout = self.publish_sliver_attempt(
                                    viewport_element,
                                    config,
                                    &mut last_published,
                                    (size, viewport_extent),
                                    None,
                                    perform_layout(config.controller.offset(), viewport_extent)?,
                                );
                            }
                        }
                    }
                    // A natural-extent list can reveal more rows as early
                    // measurements replace its conservative estimates. Finish
                    // that growing cache window in this frame, but do not let
                    // an oscillating size or a pathological delegate make
                    // the viewport unbounded. Shrink-wrap retains its
                    // separate three-sweep size convergence contract.
                    let growing = next_layout.children.len() > sliver_layout.children.len();
                    sliver_layout = next_layout;
                    if sweep >= ORDINARY_SWEEPS
                        && !item_requested
                        && (config.shrink_wrap || !growing)
                    {
                        break;
                    }
                }
                // Bounded fallback: retain the last published attempt as one
                // consistent frame instead of mixing state across attempts.
                // The loop above exhausts with content still moving when a
                // viewport-dependent sliver keeps answering each new viewport
                // extent with new content. The snapshot is the most recent
                // attempt: its size and viewport extent are the inputs the
                // layout was produced from, its geometry is computed from
                // delegate state after the last recorded measurement, and its
                // metrics are already published.
                //
                // Retaining it means the natural size stays at the snapshot's
                // input basis — left unresolved rather than recomputed from
                // newer content that no applied layout describes. Metrics are
                // republished from the snapshot (identical values, so no
                // notifications fire) before children are positioned, so a
                // clamped offset or a reversed origin cannot shift the
                // coordinate space under already-applied offsets; the scroll
                // correction below then follows the same path as converged
                // layouts. Children are reconciled and laid out under the
                // snapshot's constraints and offsets without recording
                // measurements back into the delegate, so the snapshot's
                // geometry stays authoritative and child coverage matches its
                // paint window. A later dirty layout re-measures from the
                // retained estimates.
                //
                // Shrink-wrap stays bounded at three convergence sweeps
                // and one positioning sweep. A fixed-size viewport can add
                // bounded growing-cache sweeps above; its fallback also
                // applies the final published child list without feedback.
                let final_layout = if config.shrink_wrap
                    && !converged
                    && let Some(snapshot) = last_published.as_ref()
                {
                    self.publish_scroll_extents(
                        viewport_element,
                        &config.controller,
                        ViewportMetricsUpdate::with_axis(
                            snapshot.content_extent + snapshot.layout.leading_extent,
                            snapshot.viewport_extent,
                            config.axis,
                            config.reverse,
                            config.physics,
                        )
                        .with_leading(snapshot.layout.leading_extent)
                        .with_trailing(snapshot.content_extent)
                        .with_open_leading_extent(snapshot.open_leading_extent)
                        .with_open_trailing_extent(snapshot.open_trailing_extent),
                    );
                    let _ = self.measure_sliver_children(
                        id,
                        config,
                        &snapshot.layout,
                        false,
                        previous_leading_child,
                    )?;
                    size = snapshot.size;
                    &snapshot.layout
                } else {
                    if !config.shrink_wrap && !converged {
                        let _ = self.measure_sliver_children(
                            id,
                            config,
                            &sliver_layout,
                            false,
                            previous_leading_child,
                        )?;
                    }
                    &sliver_layout
                };
                self.render_live(id, "sliver viewport render must remain live")
                    .object
                    .layers
                    .set_layout_overflow(
                        final_layout.geometry.has_visual_overflow
                            || (config.shrink_wrap && config.controller.offset() < 0.),
                    );
                if uses_page_geometry
                    && let Some(lease) = viewport_element
                        .and_then(|element| self.scroll_attachments.get(&element))
                        .and_then(|leases| leases.first())
                {
                    lease.finish_initial_page_layout();
                }
                // Custom shape callbacks see only the final measured
                // geometry, not the successive guesses used by lazy layout.
                if let Some(owner) = viewport_element
                    && self.sliver_layer_scopes_present(owner)
                {
                    self.sync_render_children(owner);
                }
                if let Some(state) = viewport_element
                    .and_then(|element| self.elements.get_mut(element.0)?.scrolling_state.as_mut())
                {
                    state.sliver_layout_offset = Some(config.controller.offset());
                }
                if let Some(observer) = &config.child_layout_observer {
                    let mut indices = final_layout.children.iter().filter_map(|child| {
                        (!child.placement.is_measurement())
                            .then(|| child.id.item_index())
                            .flatten()
                    });
                    let first = indices.next().unwrap_or_default();
                    let (first, last) = indices.fold((first, first), |(first, last), index| {
                        (first.min(index), last.max(index))
                    });
                    observer.did_finish_layout(first, last);
                }
                #[cfg(debug_assertions)]
                if self.viewport_needs_debug_padding(config)
                    || ((self.debug_paint_padding || self.debug_paint_size)
                        && self
                            .render_live(id, "debug sliver viewport remains live")
                            .object
                            .layers
                            .has_debug_foreground_picture())
                {
                    // Extents can change without changing the viewport size
                    // or scroll transform. Replace its retained debug picture
                    // after the final sliver layout, not during a trial pass.
                    self.mark_render_paint(id);
                }
                if explicit_corrections.get() != 0 {
                    self.rebase_scroll_drives(&config.controller, position_before);
                    config.controller.settle_after_layout_correction();
                }
                if !converged {
                    // The final fallback measures and positions real children
                    // without writing their sizes back into the sliver's
                    // estimated layout. Report those real edges to addressed
                    // sparse slivers, not guessed visibility from the last
                    // arrangement. Nothing is collected for ordinary grids.
                    let children = &self
                        .render_live(id, "sliver viewport render must remain live")
                        .children;
                    config.delegate.visit_item_slivers(
                        config.controller.viewport_extent(),
                        &mut |sliver, place| {
                            if !sliver.has_sparse_visibility() {
                                return;
                            }
                            let positions = final_layout
                                .children
                                .iter()
                                .zip(children)
                                .filter_map(|(layout, &child)| {
                                    if layout.placement.is_hidden()
                                        || layout.id.scope_path() != place.scope_path()
                                    {
                                        return None;
                                    }
                                    let slot = layout.id.item_index()?;
                                    let measured = f64::from(
                                        config.axis.main_extent(
                                            self.render_live(
                                                child,
                                                "sliver child render remains live",
                                            )
                                            .size,
                                        ),
                                    );
                                    let leading = if final_layout.grows_in_reverse(layout) {
                                        layout.offset + f64::from(layout.extent) - measured
                                    } else {
                                        layout.offset
                                    };
                                    Some((slot, leading, leading + measured))
                                })
                                .collect();
                            sliver.set_fallback_positions(positions);
                        },
                    );
                }
                Self::settle_item_slivers(config, true);
                self.diagnostics.lazy_layouts += 1;
                (size, ChildOffsets::default())
            }
            _ => unreachable!("sliver layout received a non-sliver render kind"),
        })
    }
}
