//! A single immutable, paint-only source for a native composition visual.
//! LayerTree's explicit timed slots already expose the *end* transform to
//! hit testing. Never infer this permission from changing widget geometry.

use super::*;
use incular_painting::{SlotAnimation, SlotCurve, SlotEntry, SlotKind, expand_pictures};

#[cfg(all(windows, feature = "dx12"))]
mod direct_composition;
#[cfg(all(windows, feature = "dx12"))]
pub(crate) use direct_composition::Composition;

/// A failed detached surface has not changed the visible root. The normal
/// surface can still accept the frame. Never conceal device, shader,
/// invariant or scene errors behind a second submission.
fn detached_frame(
    result: Result<FrameOutcome, RendererError>,
) -> Result<Option<FrameOutcome>, RendererError> {
    match result {
        Ok(frame @ FrameOutcome::Presented(_)) => Ok(Some(frame)),
        Ok(_)
        | Err(
            RendererError::Surface(_)
            | RendererError::SurfaceAlpha(_)
            | RendererError::SurfaceConfigurationUnsupported
            | RendererError::SurfaceValidation,
        ) => Ok(None),
        Err(error) => Err(error),
    }
}

struct Plan {
    source: DisplayList,
    start: SlotEntry,
    animation: SlotAnimation,
    scale: f32,
}

/// Coefficients for the time still to run when the source is ready, not
/// when the UI submitted it. Native clocks must never restart a late frame.
struct Segment {
    delay: f64,
    duration: f64,
    from: [f32; 3],
    to: [f32; 3],
}

impl Plan {
    fn new(list: &DisplayList, scale: f32, size: PhysicalSize, now: Instant) -> Option<Self> {
        // One extra flip chain, only while delegated. Bound even transient
        // overlap on retarget (old + new), and don't allocate for tiny moves
        // which are already about to finish.
        if size.is_zero()
            || u64::from(size.width) * u64::from(size.height) > 4_194_304
            || list.has_layer_images()
            || list.revision().is_none()
            || !scale.is_finite()
            || scale <= 0.
        {
            return None;
        }
        let [
            PaintCommand::PushSlot { slot, kind },
            body @ ..,
            PaintCommand::PopSlot,
        ] = list.commands()
        else {
            return None;
        };
        let table = list.slot_table()?;
        if *slot != 1 || table.entries().len() != 2 || table.affine(*slot).is_some() {
            return None;
        }
        let animation = *table.animation(*slot)?;
        let timing = animation.timing;
        if timing.curve != SlotCurve::Linear
            || timing.duration.is_zero()
            || timing
                .end()
                .saturating_duration_since(now.max(timing.start))
                < Duration::from_millis(80)
        {
            return None;
        }
        let start = table.entry(*slot);
        let end = animation.end;
        if start == end
            || ![start, end].iter().all(|entry| {
                (0.0..=1.0).contains(&entry.opacity)
                    && (entry.offset.x * scale).abs() <= size.width as f32
                    && (entry.offset.y * scale).abs() <= size.height as f32
            })
        {
            return None;
        }
        let body = match (kind, body) {
            (
                SlotKind::Opacity,
                [
                    PaintCommand::PushOpacity { bounds, .. },
                    source @ ..,
                    PaintCommand::PopOpacity,
                ],
            ) if start.offset == Offset::ZERO
                && end.offset == Offset::ZERO
                && fits(
                    source,
                    scale,
                    size,
                    Some(*bounds),
                    [start.offset, end.offset],
                ) =>
            {
                source
            }
            (SlotKind::Translation, source)
                if start.opacity == 1.
                    && end.opacity == 1.
                    && fits(source, scale, size, None, [start.offset, end.offset]) =>
            {
                source
            }
            _ => return None,
        };
        let mut source = DisplayList::new();
        for command in body {
            source.push(command.clone());
        }
        Some(Self {
            source,
            start,
            animation,
            scale,
        })
    }

    fn segment(&self, now: Instant) -> Option<Segment> {
        let timing = self.animation.timing;
        let to_device = |entry: SlotEntry| {
            [
                entry.offset.x * self.scale,
                entry.offset.y * self.scale,
                entry.opacity,
            ]
        };
        let duration = timing
            .end()
            .saturating_duration_since(now.max(timing.start));
        if duration < Duration::from_millis(1) {
            return None;
        }
        Some(Segment {
            delay: timing.start.saturating_duration_since(now).as_secs_f64(),
            duration: duration.as_secs_f64(),
            from: to_device(self.animation.entry_at(self.start, now)),
            to: to_device(self.animation.end),
        })
    }
}

/// Prove the raster contains every source pixel. A previously clipped
/// picture moving into the window cannot be delegated: the visual would
/// only have the clipped image. Check actual commands, not picture hints.
/// Keep a transparent guard texel for bilinear sampling when translating.
fn fits(
    body: &[PaintCommand],
    scale: f32,
    size: PhysicalSize,
    group: Option<Rect>,
    endpoints: [Offset; 2],
) -> bool {
    let mut transforms = Vec::new();
    let mut world = Transform::IDENTITY;
    let mut drew = false;
    let margin = if group.is_some() { 0. } else { 1. };
    for command in expand_pictures(body) {
        let rect = match command {
            PaintCommand::PushTransform { transform } if transform.is_translation() => {
                transforms.push(world);
                world = world.then(*transform);
                continue;
            }
            PaintCommand::PopTransform => {
                let Some(previous) = transforms.pop() else {
                    return false;
                };
                world = previous;
                continue;
            }
            PaintCommand::Rect { rect, .. } | PaintCommand::CanvasRect { rect, .. } => *rect,
            PaintCommand::RRect { rrect, .. } => rrect.rect,
            PaintCommand::Image { destination, .. } => *destination,
            // Clips, nested effects, mutable captures, glyph snapping, and
            // geometry without a proven footprint stay on the portable path.
            _ => return false,
        };
        let Some(bounds) = world.try_transform_rect_bbox(rect) else {
            return false;
        };
        let min = bounds.origin;
        let max = min + Offset::new(bounds.size.width, bounds.size.height);
        // The linear sweep is inside the client area if both ends
        // are. Check the recorded source separately from the sweep.
        if ![Offset::ZERO, endpoints[0], endpoints[1]]
            .iter()
            .all(|offset| {
                (min.x + offset.x) * scale >= margin
                    && (min.y + offset.y) * scale >= margin
                    && (max.x + offset.x) * scale <= size.width as f32 - margin
                    && (max.y + offset.y) * scale <= size.height as f32 - margin
            })
            || group.is_some_and(|area| !area.contains(min) || !area.contains(max))
        {
            return false;
        }
        drew = true;
    }
    drew && transforms.is_empty()
}

#[cfg(test)]
#[path = "../../tests/unit/native_animation.rs"]
mod tests;
