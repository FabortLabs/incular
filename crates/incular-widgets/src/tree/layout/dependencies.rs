//! Sparse dirty paths. A LAYOUT mark without an entry means unconditional
//! layout. An entry proves that *only* these child outputs can require it.
//! No child list scan, no permanent dependency graph, one entry per dirty
//! parent, and duplicate marks on the same edge are collapsed.
use super::*;
use crate::custom_layout::CustomLayoutDelegate;
use crate::render_box::ChildReads;

pub(in crate::tree) enum Checks {
    One(RenderObjectId),
    Many(FastHashSet<RenderObjectId>),
    Checking,
}

impl Checks {
    fn add(&mut self, child: RenderObjectId) {
        match self {
            Self::One(old) if *old != child => {
                *self = Self::Many([*old, child].into_iter().collect());
            }
            Self::Many(ids) => {
                ids.insert(child);
            }
            _ => {}
        }
    }
}

/// Exact child inputs under unchanged constraints. Parent data (including
/// slot identity), lazy builders, intrinsic probes and callbacks that do
/// more than consume geometry never infer independence from equal sizes.
pub(super) fn reads(parent: &RenderNode, child: &RenderNode) -> Option<ChildReads> {
    let bounds = parent.constraints?;
    let aligned = |alignment: Alignment, fixed_width: bool, fixed_height: bool| {
        let mut mask = ChildReads::BASELINES;
        if !fixed_width || alignment.x != -1. {
            mask = mask.with(ChildReads::WIDTH);
        }
        if !fixed_height || alignment.y != -1. {
            mask = mask.with(ChildReads::HEIGHT);
        }
        mask
    };
    let tight_w = bounds.min_width() == bounds.max_width();
    let tight_h = bounds.min_height() == bounds.max_height();
    Some(match parent.object.kind() {
        RenderKind::Align {
            alignment,
            width_factor,
            height_factor,
        } => aligned(
            *alignment,
            tight_w || (width_factor.is_none() && bounds.is_width_bounded()),
            tight_h || (height_factor.is_none() && bounds.is_height_bounded()),
        ),
        RenderKind::SizedOverflow { alignment, .. } => aligned(*alignment, true, true),
        RenderKind::Overflow { alignment, fit, .. } => aligned(
            *alignment,
            tight_w || (*fit == OverflowBoxFit::Max && bounds.is_width_bounded()),
            tight_h || (*fit == OverflowBoxFit::Max && bounds.is_height_bounded()),
        ),
        RenderKind::CustomLayout {
            delegate: CustomLayoutDelegate::RenderBox(_),
        } => child.parent_reads,
        RenderKind::CustomLayout {
            delegate:
                CustomLayoutDelegate::Single(_)
                | CustomLayoutDelegate::Multi(_)
                | CustomLayoutDelegate::Slotted(_),
        }
        | RenderKind::Scroll { .. }
        | RenderKind::LayoutId { .. }
        | RenderKind::SelectionArea
        | RenderKind::SelectionContainer
        | RenderKind::SelectionListener
        | RenderKind::IndexedSemantics
        | RenderKind::SemanticsDebugger { .. } => ChildReads::SIZE,
        RenderKind::CustomLayout {
            delegate: CustomLayoutDelegate::ChildSized(layout),
        } if !layout.reflows() => ChildReads::ALL,
        RenderKind::Visibility { visible: true, .. }
        | RenderKind::Visibility {
            maintain_size: true,
            ..
        }
        | RenderKind::Flex { .. }
        | RenderKind::Wrap { .. }
        | RenderKind::ListBody { .. }
        | RenderKind::OverflowBar { .. }
        | RenderKind::Flexible { .. }
        | RenderKind::Positioned { .. }
        | RenderKind::Padding { .. }
        | RenderKind::Constrained { .. }
        | RenderKind::Limited { .. }
        | RenderKind::Fractional { .. }
        | RenderKind::Baseline { .. }
        | RenderKind::AspectRatio { .. }
        | RenderKind::ClipRect { .. }
        | RenderKind::ClipRRect { .. }
        | RenderKind::ClipOval { .. }
        | RenderKind::ClipPath { .. }
        | RenderKind::Colored { .. }
        | RenderKind::CustomPaint { .. }
        | RenderKind::Decorated { .. }
        | RenderKind::Gesture
        | RenderKind::RepaintBoundary
        | RenderKind::ConditionalRepaintBoundary { .. }
        | RenderKind::Opacity { .. }
        | RenderKind::Translate { .. }
        | RenderKind::Transform { .. }
        | RenderKind::Scale { .. }
        | RenderKind::Rotation { .. }
        | RenderKind::InlineScale { .. }
        | RenderKind::FittedBox { .. } => ChildReads::ALL,
        _ => return None,
    })
}

impl WidgetTree {
    pub(super) fn measurement_on_path(&self, id: RenderObjectId) -> bool {
        let mut current = Some(id);
        while let Some(node) = current.and_then(|id| self.renders.get(id.0)) {
            if node.measured.get() {
                return true;
            }
            current = node.parent;
        }
        false
    }

    pub(super) fn record_check(
        &mut self,
        parent: RenderObjectId,
        child: Option<RenderObjectId>,
    ) -> bool {
        let node = self.render_live(parent, "live dirty path");
        let was_dirty = node.dirty.contains(DirtyFlags::LAYOUT);
        let Some(child) = child.filter(|id| {
            let child = self.render_live(*id, "live dirty child");
            !child.parked && child.constraints.is_some() && reads(node, child).is_some()
        }) else {
            self.layout_checks.remove(&parent);
            return false;
        };
        // A delegate may choose the second child's constraints from
        // the first result (and Flex allocates remaining space). Never
        // replay siblings with possibly stale limits or callback order.
        let ordered = matches!(
            node.object.kind(),
            RenderKind::Flex { .. } | RenderKind::CustomLayout { .. }
        );
        if !was_dirty {
            self.layout_checks.insert(parent, Checks::One(child));
        } else if let Some(checks) = self.layout_checks.get_mut(&parent) {
            if matches!(checks, Checks::Checking)
                || (ordered && !matches!(checks,Checks::One(old) if *old==child))
            {
                // A new invalidation during validation wins.
                self.layout_checks.remove(&parent);
                return false;
            }
            checks.add(child);
        } else {
            return false;
        }
        true
    }

    pub(super) fn validate_layout_inputs(
        &mut self,
        id: RenderObjectId,
        constraints: Constraints,
    ) -> Result<(), TreeError> {
        let Some(entry) = self.layout_checks.get_mut(&id) else {
            return Ok(());
        };
        let checks = std::mem::replace(entry, Checks::Checking);
        let node = self.render_live(id, "live validated layout");
        let valid = if node.constraints != Some(constraints) || node.measured.get() {
            Ok(false)
        } else {
            match checks {
                Checks::One(child) => self.check_child(id, child),
                Checks::Many(children) => (|| {
                    for child in children {
                        if !self.check_child(id, child)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                })(),
                Checks::Checking => Ok(false),
            }
        };
        // On error retain the authoritative dirty bit: a retry may already
        // see the new size of a child that succeeded before the failure.
        let unchanged = matches!(self.layout_checks.remove(&id), Some(Checks::Checking));
        if valid? && unchanged {
            self.render_live_mut(id, "validated parent")
                .dirty
                .remove(DirtyFlags::LAYOUT);
            self.pending_layout_boundaries.remove(&id);
            self.end_marked_path(id);
        }
        Ok(())
    }

    fn check_child(
        &mut self,
        parent: RenderObjectId,
        child: RenderObjectId,
    ) -> Result<bool, TreeError> {
        let Some(node) = self.renders.get(child.0) else {
            return Ok(false);
        };
        let Some(constraints) = node.constraints else {
            return Ok(false);
        };
        if node.parent != Some(parent)
            || node.parked
            || node.measured.get()
            || !node.dirty.contains(DirtyFlags::LAYOUT)
        {
            return Ok(false);
        }
        let Some(mask) = reads(self.render_live(parent, "checking parent"), node) else {
            return Ok(false);
        };
        let before = parent_visible_layout(node);
        self.layout_render(child, constraints)?;
        Ok(self.renders.get(child.0).is_some_and(|node| {
            node.parent == Some(parent)
                && !node.dirty.contains(DirtyFlags::LAYOUT)
                && !mask.changed(before, parent_visible_layout(node))
        }))
    }
}
