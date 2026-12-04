use super::super::*;

impl WidgetTree {
    pub(super) fn layout_effect_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::Translate { .. } => {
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
            RenderKind::Transform { .. }
            | RenderKind::Scale { .. }
            | RenderKind::Affine { .. }
            | RenderKind::Rotation { .. } => {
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
            RenderKind::InlineScale { scale } => {
                if let Some(&child) = children.first() {
                    self.layout_render(child, inline_scaler_child_bounds(constraints, scale))?;
                    let child = self.render_live(child, "inline child must remain live");
                    let size = scaled_inline_size(child.size, constraints, scale);
                    let baseline = child.baseline.map(|baseline| baseline * scale);
                    self.render_live_mut(id, "inline scale must remain live")
                        .baseline = baseline;
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    self.render_live_mut(id, "inline scale must remain live")
                        .baseline = None;
                    (constraints.smallest(), ChildOffsets::default())
                }
            }
            RenderKind::FittedBox { fit, .. } => {
                if let Some(&child) = children.first() {
                    self.layout_render(
                        child,
                        Constraints::new(0., f32::INFINITY, 0., f32::INFINITY),
                    )?;
                    let child = self.render_live(child, "retained render must remain live");
                    let (child_size, baseline) = (child.size, child.baseline);
                    // Flutter asks the unconstrained child for its real
                    // baseline; the paint fit does not change this metric.
                    self.render_live_mut(id, "fitted render must remain live")
                        .baseline = baseline;
                    // ScaleDown fits against maxima only before applying
                    // the actual minimums, so it does not grow the child
                    // to satisfy a minimum in the other axis.
                    let size = if fit == ImageFit::ScaleDown {
                        constraints.constrain(
                            constraints
                                .loosen()
                                .constrain_preserving_aspect_ratio(child_size),
                        )
                    } else {
                        constraints.constrain_preserving_aspect_ratio(child_size)
                    };
                    (size, ChildOffsets::One(Offset::ZERO))
                } else {
                    self.render_live_mut(id, "fitted render must remain live")
                        .baseline = None;
                    (constraints.constrain(Size::ZERO), ChildOffsets::default())
                }
            }
            RenderKind::Opacity { .. } => {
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
            RenderKind::ViewportStretch { axis, strength } => {
                let (size, baseline, offsets) = if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let child = self.render_live(child, "stretch child must remain live");
                    (child.size, child.baseline, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.smallest(), None, ChildOffsets::default())
                };
                let size = constraints.constrain(size);
                let node = self.render_live_mut(id, "stretch render must remain live");
                node.baseline = baseline;
                if let Some(layer) = node.object.layers.viewport_stretch() {
                    self.compositor
                        .update_viewport_stretch(layer, axis, strength, size);
                }
                (size, offsets)
            }
            RenderKind::BackdropFilter { .. } | RenderKind::Morphology { .. } => {
                let (size, baseline, offsets) = if let Some(&child) = children.first() {
                    self.layout_render(child, constraints)?;
                    let child = self.render_live(child, "backdrop child must remain live");
                    (child.size, child.baseline, ChildOffsets::One(Offset::ZERO))
                } else {
                    (constraints.smallest(), None, ChildOffsets::default())
                };
                self.render_live_mut(id, "backdrop render must remain live")
                    .baseline = baseline;
                (constraints.constrain(size), offsets)
            }
            RenderKind::Blur { .. }
            | RenderKind::DropShadow { .. }
            | RenderKind::ColorFiltered { .. }
            | RenderKind::Blend { .. }
            | RenderKind::ShaderMask { .. }
            | RenderKind::AnnotatedRegion { .. }
            | RenderKind::Leader { .. }
            | RenderKind::Follower { .. } => {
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
            _ => unreachable!("effect layout received a non-effect render kind"),
        })
    }
}
