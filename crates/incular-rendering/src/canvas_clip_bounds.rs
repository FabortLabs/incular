//! Conservative affine Canvas clip inspection. Only queried explicitly.

use incular_core::{Offset, Rect, Size, Transform};

use crate::{ClipCoverage, PaintCommand};

pub(crate) const LARGEST_CLIP: Rect = Rect {
    origin: Offset {
        x: -1.0e9,
        y: -1.0e9,
    },
    size: Size {
        width: 2.0e9,
        height: 2.0e9,
    },
};

pub(crate) fn nonempty(rect: Rect) -> bool {
    rect.size.width > 0. && rect.size.height > 0.
}

fn intersection(clip: Rect, rect: Rect) -> Rect {
    clip.intersection(rect)
        .filter(|&r| nonempty(r))
        .unwrap_or_default()
}

fn bounds_edges(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ]
}

fn from_edges(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    if right <= left || bottom <= top {
        Rect::default()
    } else {
        Size::maybe_new(right - left, bottom - top).map_or(LARGEST_CLIP, |size| {
            Rect::from_origin_size(Offset::new(left, top), size)
        })
    }
}

fn project(transform: Transform, rect: Rect, antialias: bool) -> Rect {
    if !nonempty(rect) || !transform.has_drawable_area() {
        return Rect::default();
    }
    let Some(bounds) = transform.try_transform_rect_bbox(rect) else {
        // An unrepresentable transformed bound cannot safely tighten it.
        return LARGEST_CLIP;
    };
    if antialias {
        let [l, t, r, b] = bounds_edges(bounds);
        from_edges(l.floor(), t.floor(), r.ceil(), b.ceil())
    } else {
        bounds
    }
}

fn subtract(clip: Rect, transform: Transform, rect: Rect, antialias: bool) -> Rect {
    let [a, b, c, d, _, _] = transform.coefficients();
    // Bounds of a slanted hole might overestimate the area actually removed.
    if !(a == 0. && d == 0. || b == 0. && c == 0.) {
        return clip;
    }
    if !nonempty(rect) || !transform.has_drawable_area() {
        return clip;
    }
    let Some(bounds) = transform.try_transform_rect_bbox(rect) else {
        return clip;
    };
    let [mut l, mut t, mut r, mut b] = bounds_edges(bounds);
    if antialias {
        // A partly covered pixel can survive a difference clip.
        (l, t, r, b) = (l.ceil(), t.ceil(), r.floor(), b.floor());
    }
    if l >= r || t >= b {
        return clip;
    }
    let [left, top, right, bottom] = bounds_edges(clip);
    if l <= left && r >= right {
        if t <= top {
            return from_edges(left, top.max(b), right, bottom);
        }
        if b >= bottom {
            return from_edges(left, top, right, bottom.min(t));
        }
    }
    if t <= top && b >= bottom {
        if l <= left {
            return from_edges(left.max(r), top, right, bottom);
        }
        if r >= right {
            return from_edges(left, top, right.min(l), bottom);
        }
    }
    clip
}

pub(crate) fn inspect(commands: &[PaintCommand], initial: Rect) -> (Rect, Transform) {
    let mut transform = Transform::IDENTITY;
    let mut bounds = if nonempty(initial) {
        initial
    } else {
        Rect::default()
    };
    let mut transforms = Vec::new();
    let mut clips = Vec::new();
    let mut effects = Vec::new();
    let antialiased = |coverage| coverage != ClipCoverage::HardEdge;
    for command in commands {
        let clip = match command {
            PaintCommand::PushTransform { transform: local } => {
                transforms.push(transform);
                transform = transform.then(*local);
                continue;
            }
            PaintCommand::PopTransform => {
                transform = transforms.pop().unwrap_or_default();
                continue;
            }
            PaintCommand::PushClip { rect } => project(transform, *rect, false),
            PaintCommand::PushClipRRect {
                rrect, coverage, ..
            } => project(transform, rrect.rect, antialiased(*coverage)),
            PaintCommand::PushClipOval {
                rect,
                coverage,
                clip_transform,
                ..
            } => {
                let placement = clip_transform
                    .as_deref()
                    .map_or(transform, |local| transform.then(*local));
                project(placement, *rect, antialiased(*coverage))
            }
            PaintCommand::PushClipPath { path, coverage, .. } => {
                path.bounds().map_or_else(Rect::default, |r| {
                    project(transform, r, antialiased(*coverage))
                })
            }
            PaintCommand::PushClipRectDifference {
                rect,
                is_anti_alias,
            } => {
                clips.push(bounds);
                bounds = subtract(bounds, transform, *rect, *is_anti_alias);
                continue;
            }
            PaintCommand::PopClip => {
                if let Some(previous) = clips.pop() {
                    bounds = previous;
                }
                continue;
            }
            PaintCommand::PushCanvasLayer { bounds: layer, .. }
            | PaintCommand::PushCanvasFilterLayer { bounds: layer, .. } => {
                effects.push(Some(bounds));
                if let Some(rect) = layer {
                    bounds = intersection(bounds, project(transform, *rect, false));
                }
                continue;
            }
            PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. } => {
                effects.push(None);
                continue;
            }
            PaintCommand::PopEffect => {
                if let Some(Some(previous)) = effects.pop() {
                    bounds = previous;
                }
                continue;
            }
            _ => continue,
        };
        clips.push(bounds);
        bounds = intersection(bounds, clip);
    }
    (bounds, transform)
}
