use super::super::*;
use crate::tree::reconciliation::ScrollActivityHandoff;

impl WidgetTree {
    pub(super) fn layout_scrolling_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::Scroll {
                ref controller,
                ref restoration_bucket,
                owns_scroll_position,
                axis,
                reverse,
                physics,
                ..
            } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, scroll_constraints(axis, constraints))?;
                    let content = self
                        .render_live(child, "retained render must remain live")
                        .size;
                    let size = scroll_size(axis, constraints, content);
                    // Attached publication: the claim attributes this
                    // viewport's complete metrics — geometry plus axis
                    // context — to the live lease, which commits both
                    // together. A render without an element has no lease
                    // and publishes context-free.
                    let viewport_element = self.element_for_render(id);
                    let mut handoff = None;
                    if let Some(viewport) = viewport_element {
                        // SingleChildScrollView owns the measured position;
                        // its controller is only the current handle. A raw
                        // viewport instead lets the supplied handle pick its
                        // starting offset.
                        let previous = owns_scroll_position
                            .then(|| self.scroll_attachments.get(&viewport)?.first())
                            .flatten()
                            .map(|lease| lease.controller())
                            .filter(|old| *old != controller && old.has_content_dimensions());
                        let preserve_drive = previous.is_some_and(|old| {
                            let direction = old.metrics().axis_direction;
                            restoration_bucket.is_none()
                                && direction.axis() == axis
                                && direction.is_reversed() == reverse
                                && old.attached_physics()
                                    == physics.with_device_pixel_ratio(
                                        self.environment.scale_factor as f32,
                                    )
                        });
                        let preserve_released_fling = preserve_drive
                            && previous.is_some_and(|old| {
                                let metrics = old.metrics();
                                let same_bounds = old.content_extent() == axis.main_extent(content)
                                    && metrics.viewport_dimension
                                        == scroll_viewport_extent(axis, size);
                                same_bounds
                                    && (matches!(
                                        physics.boundary,
                                        incular_scroll::BoundaryPhysics::Bouncing { .. }
                                    ) || !metrics.out_of_range())
                            });
                        handoff = previous.map(|old| {
                            incular_scroll::ViewportPositionHandoff::Pixels(old.offset())
                        });
                        self.claim_scroll_viewport_with_startup(
                            viewport,
                            controller,
                            None,
                            owns_scroll_position,
                            if preserve_drive {
                                ScrollActivityHandoff::SingleChildPosition {
                                    released_fling: preserve_released_fling,
                                }
                            } else {
                                ScrollActivityHandoff::None
                            },
                        )?;
                        self.sync_viewport_restoration(
                            viewport,
                            controller,
                            restoration_bucket.as_deref(),
                            None,
                        );
                        // When the existing dimensions were transferred,
                        // the incoming handle had live pixels in onAttach.
                        // A jump made there must survive this layout.
                        if handoff.is_some()
                            && (controller.has_content_dimensions()
                                || (restoration_bucket.is_some()
                                    && controller.has_pending_restored_offset()))
                        {
                            handoff = None;
                        }
                    }
                    self.publish_scroll_extents(
                        viewport_element,
                        controller,
                        ViewportMetricsUpdate::with_axis(
                            axis.main_extent(content),
                            scroll_viewport_extent(axis, size),
                            axis,
                            reverse,
                            physics,
                        )
                        .with_position_handoff(handoff)
                        .with_box_resize_correction(owns_scroll_position),
                    );
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::RawScrollbar {
                ref controller,
                ref style,
                ref notification_snapshot,
                text_direction,
                ..
            } => {
                let (size, offsets) = if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let size = constraints.constrain(
                        self.render_live(child, "retained render must remain live")
                            .size,
                    );
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                };
                let platform = self
                    .element_for_render(id)
                    .and_then(|element| self.elements.get(element.0))
                    .and_then(|entry| {
                        crate::BuildContext::new(&entry.build_context)
                            .find::<crate::ScrollBehavior>()
                    })
                    .unwrap_or_default()
                    .get_platform();
                let state = self.raw_scrollbar_state_live_mut(id);
                let replace = match state.scrollbar.as_ref() {
                    Some(scrollbar) => scrollbar.controller() != *controller,
                    None => true,
                };
                if replace {
                    if let Some(mut previous) = state.scrollbar.take() {
                        previous.pointer_cancel();
                    }
                    state.scrollbar = Some(RawScrollbar::new(controller.clone()));
                }
                if let Some(scrollbar) = state.scrollbar.as_mut() {
                    if scrollbar.style() != **style {
                        scrollbar.set_style(**style);
                    }
                    scrollbar.set_notification_snapshot(notification_snapshot.clone());
                    scrollbar.set_text_direction(text_direction);
                    scrollbar.set_target_platform(platform);
                }
                (size, offsets)
            }
            RenderKind::ListWheelScrollView { .. } | RenderKind::ListWheelViewport { .. } => {
                let wheel = self.wheel_state_live(id);
                let placement = |width, rect: incular_core::Rect| {
                    (
                        Constraints::new(0., width, rect.size.height, rect.size.height),
                        rect.origin,
                    )
                };
                let (layout_size, placements) = if let Some(layout) = &wheel.signed_layout {
                    (
                        layout.size,
                        layout
                            .children
                            .iter()
                            .map(|c| placement(layout.size.width, c.untransformed_rect))
                            .collect::<Vec<_>>(),
                    )
                } else if let Some(layout) = &wheel.layout {
                    (
                        layout.size,
                        layout
                            .children
                            .iter()
                            .map(|c| placement(layout.size.width, c.untransformed_rect))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    (advanced_viewport_size(constraints), Vec::new())
                };
                let mut offsets = Vec::with_capacity(children.len());
                for (child, (child_constraints, offset)) in children.iter().zip(placements) {
                    self.layout_render(*child, child_constraints)?;
                    // Flutter `ListWheelViewport` centres each child on the cross
                    // axis by its own width; the child was laid out loosely.
                    let width = self.render_size(*child).map_or(0., |size| size.width);
                    let x = ((layout_size.width - width) * 0.5).max(0.);
                    offsets.push(incular_core::Offset::new(x, offset.y));
                }
                (constraints.constrain(layout_size), offsets.into())
            }
            RenderKind::DraggableScrollableSheet { ref config } => {
                if let Some(state) = self
                    .render_live(id, "draggable-sheet render must remain live")
                    .draggable_sheet_state()
                    .and_then(|state| state.state.clone())
                {
                    let viewport_size = advanced_viewport_size(constraints);
                    state.set_parent_height(viewport_size.height);
                    let extent = state.extent();
                    let child_height = extent.current_pixels().clamp(0.0, viewport_size.height);
                    let sheet_height = if config.expand {
                        viewport_size.height
                    } else {
                        child_height
                    };
                    let size = constraints.constrain(Size::new(viewport_size.width, sheet_height));
                    let child_constraints =
                        Constraints::new(0.0, size.width, child_height, child_height);
                    let offsets = if let Some(&child) = children.first() {
                        self.layout_render(child, child_constraints)?;
                        // Flutter FractionallySizedBox(alignment: bottomCenter):
                        // the child is centred horizontally and bottom aligned.
                        let child_width = self
                            .render_live(child, "retained render must remain live")
                            .size
                            .width;
                        ChildOffsets::One(Offset::new(
                            ((size.width - child_width) * 0.5).max(0.0),
                            (size.height - child_height).max(0.0),
                        ))
                    } else {
                        ChildOffsets::default()
                    };
                    (size, offsets)
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::DraggableScrollableActuator { .. } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let size = constraints.constrain(
                        self.render_live(child, "retained render must remain live")
                            .size,
                    );
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::TwoDimensionalScrollView { .. }
            | RenderKind::TwoDimensionalViewport { .. } => {
                let (layout_size, placements) = self
                    .two_dimensional_state_live(id)
                    .layout
                    .as_ref()
                    .map(|layout| {
                        (
                            layout.size,
                            layout
                                .children
                                .iter()
                                .map(|child| {
                                    (child.constraints.as_box_constraints(), child.paint_offset)
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .unwrap_or_else(|| (advanced_viewport_size(constraints), Vec::new()));
                let mut offsets = Vec::with_capacity(children.len());
                for (child, (child_constraints, offset)) in children.iter().zip(placements) {
                    self.layout_render(*child, child_constraints)?;
                    offsets.push(offset);
                }
                // Retained cells after the active layout are parked, not
                // laid out or painted. They keep their place in the grid, so
                // copied text stays in reading order.
                offsets.extend(&self.two_dimensional_state_live(id).parked_offsets);
                offsets.resize(children.len(), Offset::ZERO);
                (constraints.constrain(layout_size), offsets.into())
            }
            _ => unreachable!("scrolling layout received a non-scrolling render kind"),
        })
    }
}
