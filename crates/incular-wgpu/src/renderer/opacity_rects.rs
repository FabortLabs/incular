//! Elide the *source* of an opacity restore, never a required destination
//! snapshot or integer arithmetic. There are two independent proofs:
//! known disjoint source bytes, and repeated restores against transparent
//! black. Neither assumes that opacity distributes over arbitrary SrcOver.
use super::*;

// Bound failed speculation, including pictures expanded inside the group.
const MAX_COMMANDS: usize = 512;
const MAX_SPANS: usize = 256;
const MAX_DEPTH: usize = 16;

fn byte_opacity(alpha: f32) -> bool {
    alpha > 0. && alpha < 1. && incular_painting::flutter_layer_opacity(alpha) == alpha
}

impl WgpuRenderer {
    pub(super) fn fold_opacity(
        &mut self,
        mut group: LayerGroup<'_>,
        alpha: f32,
    ) -> Result<Option<DrawBatch>, RendererError> {
        if self.lowering_slot != 0
            || self.content_opacity != 1.
            || !matches!(
                self.config.format,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )
            || !(alpha > 0. && alpha < 1.)
            || group.parent_clip == ClipState::Empty
            || self.target_origin != Offset::ZERO
            || !(group.scale > 0. && group.scale.is_finite())
        {
            return Ok(None);
        }
        let scale = group.scale;
        let bounds = group.bounds;
        let x = (bounds.origin.x * scale).floor();
        let y = (bounds.origin.y * scale).floor();
        let w = ((bounds.origin.x + bounds.size.width) * scale).ceil() - x;
        let h = ((bounds.origin.y + bounds.size.height) * scale).ceil() - y;
        let limit = self.device.limits().max_texture_dimension_2d as f32;
        if !(bounds.size.width > 0.
            && bounds.size.height > 0.
            && x.abs() <= limit
            && y.abs() <= limit
            && w > 0.
            && h > 0.
            && w <= limit
            && h <= limit)
        {
            return Ok(None);
        }
        let origin = Offset::new(x / scale, y / scale);
        // Only substitute device pixels if placing the source back on
        // this grid is exact, including at fractional display scales.
        if origin.x * scale != x || origin.y * scale != y {
            return Ok(None);
        }
        let (tw, th) = (self.target_width, self.target_height);
        let layered = byte_opacity(alpha) && opacity_needs_a_layer(group.commands);
        if let Some(spans) = spans_for(group, origin, w, h) {
            let mut instance = composite_instance(
                Placed::new(origin, w as u32, h as u32),
                Placed::new(self.target_origin, tw, th),
                scale,
                alpha,
            );
            instance.options = [
                BlendMode::SrcOver.code() as f32,
                tw as f32,
                th as f32,
                if layered { PRECISE_OPACITY_RESTORE } else { 0. },
            ];
            instance.color = [0.; 4];
            let quads = spans
                .into_iter()
                .map(
                    |Span {
                         edges: [l, t, r, b],
                         rgba,
                     }| {
                        let [u, v, width, height] =
                            ndc_rect(x + l, y + t, r - l, b - t, tw as f32, th as f32);
                        let [red, green, blue, a] = rgba;
                        [
                            u,
                            v,
                            width,
                            height,
                            u32::from_le_bytes([red, green, blue, 0]) as f32,
                            f32::from(a),
                        ]
                    },
                )
                .collect();
            return Ok(Some(DrawBatch::Blend {
                layer: group.layer,
                clip: group.parent_clip,
                mode: BlendMode::SrcOver,
                source: BlendSource::SolidRects(quads),
                instance,
            }));
        }

        // Arbitrary content, including intersecting draws, curves, text,
        // images and filters, can keep its native rasterizer. A group whose
        // only draw restores a congruent opacity group adds *no* new coverage.
        // Keep the innermost source, generation and local translation. Do not
        // take over the existing lone-image/backdrop shortcut.
        if !byte_opacity(alpha)
            || !matches!(scale, 1. | 2. | 4.)
            || !matches!(
                group.commands.first(),
                Some(PaintCommand::PushOpacity { .. })
            )
            || opacity_folds_into_content(group.commands)
        {
            return Ok(None);
        }
        let mut weights = [0.; 3];
        let mut count = 0;
        while let [
            PaintCommand::PushOpacity {
                bounds: inner,
                layer,
                generation,
                alpha: child,
            },
            body @ ..,
            PaintCommand::PopOpacity,
        ] = group.commands
        {
            if count == weights.len()
                || *inner != bounds
                || !byte_opacity(*child)
                || find_opacity_end(group.commands, 0)?.0 != group.commands.len() - 1
            {
                break;
            }
            weights[count] = (child * 255.).round() + 1.;
            count += 1;
            group.commands = body;
            group.layer = *layer;
            group.generation = *generation;
        }
        if count == 0 {
            return Ok(None);
        }
        let Some(batch) = self.lower_opacity_group(group, alpha)? else {
            return Ok(None);
        };
        let mut result = self.precise_opacity_restore(batch);
        let DrawBatch::Blend { instance, .. } = &mut result else {
            unreachable!()
        };
        // Blend restores have no local rounded clip. Reuse its first three
        // lanes without widening every packed composite instance.
        for (lane, weight) in instance.clip_rect[..3]
            .iter_mut()
            .zip(weights[..count].iter().rev())
        {
            *lane = *weight;
        }
        self.counters.opacity_nested_folds += count as u64;
        Ok(Some(result))
    }
}

struct Span {
    edges: [f32; 4],
    rgba: [u8; 4],
}

fn spans_for(group: LayerGroup<'_>, origin: Offset, width: f32, height: f32) -> Option<Vec<Span>> {
    if group.commands.len() > MAX_COMMANDS {
        return None;
    }
    let mut transform = Transform::translation(group.translation - origin);
    let mut transforms = Vec::new();
    let mut clips = Vec::new();
    let mut clip = ClipState::Unbounded;
    let mut spans: Vec<Span> = Vec::new();
    let scale = group.scale;
    let mut layers = Vec::new();
    for (index, command) in incular_rendering::expand_pictures(group.commands).enumerate() {
        if index >= MAX_COMMANDS {
            return None;
        }
        let (rect, color, analytic) = match command {
            PaintCommand::PushTransform { transform: local } if transforms.len() < MAX_DEPTH => {
                transforms.push(transform);
                transform = transform.then(*local);
                continue;
            }
            PaintCommand::PopTransform => {
                transform = transforms.pop()?;
                continue;
            }
            PaintCommand::PushClip { rect } if clips.len() < MAX_DEPTH => {
                let [_, b, c, ..] = transform.coefficients();
                if b != 0. || c != 0. {
                    return None;
                }
                clips.push(clip);
                clip = intersect_clip_with_rect(
                    clip,
                    ClipRect::hard(transform.transform_rect_bbox(*rect)),
                );
                continue;
            }
            PaintCommand::PopClip => {
                clip = clips.pop()?;
                continue;
            }
            PaintCommand::PushOpacity { bounds, alpha, .. }
                if *bounds == group.bounds
                    && transform.is_translation()
                    && byte_opacity(*alpha)
                    && matches!(scale, 1. | 2. | 4.)
                    && layers.len() < MAX_DEPTH =>
            {
                layers.push((
                    spans.len(),
                    (alpha * 255.).round() as u16 + 1,
                    transforms.len(),
                    clips.len(),
                    clip,
                ));
                // A parent scissor acts on the restored pixels, not the
                // child's logical clip stack. Snap *before* intersecting:
                // disjoint subpixel clips can cover the same physical pixel.
                clip = match clip_device_region(clip, scale, width as u32, height as u32) {
                    None => ClipState::Empty,
                    Some(p) => ClipState::Rect(ClipRect::hard(Rect::from_origin_size(
                        Offset::new(p.x as f32 / scale, p.y as f32 / scale),
                        Size::new(p.width as f32 / scale, p.height as f32 / scale),
                    ))),
                };
                continue;
            }
            PaintCommand::PopOpacity => {
                let (first, weight, td, cd, saved_clip) = layers.pop()?;
                clip = saved_clip;
                if td != transforms.len() || cd != clips.len() {
                    return None;
                }
                for span in &mut spans[first..] {
                    span.rgba = span.rgba.map(|v| ((u16::from(v) * weight) >> 8) as u8);
                }
                continue;
            }
            PaintCommand::Rect { rect, color } | PaintCommand::CanvasRect { rect, color }
                if transform.is_translation() =>
            {
                let world = translated_rect(*rect, transform.translation_offset());
                (world, *color, !device_pixel_aligned(world, scale))
            }
            PaintCommand::HardEdgeRect { rect, color }
                if crate::render_plan::preserves_device_axes(transform) =>
            {
                let world = if transform.is_translation() {
                    translated_rect(*rect, transform.translation_offset())
                } else {
                    transform.try_transform_rect_bbox(*rect)?
                };
                (
                    crate::render_plan::snap_hard_rect(world, scale)?,
                    *color,
                    false,
                )
            }
            PaintCommand::CanvasColor {
                color,
                blend_mode: BlendMode::SrcOver,
            } => (
                Rect::from_origin_size(Offset::ZERO, Size::new(width / scale, height / scale)),
                *color,
                false,
            ),
            _ => return None,
        };
        if color.alpha == 0 {
            continue;
        }
        let Some(region) = clip_device_region(clip, scale, width as u32, height as u32) else {
            continue;
        };
        let left = rect.origin.x * scale;
        let top = rect.origin.y * scale;
        let w = rect.size.width * scale;
        let h = rect.size.height * scale;
        if !(w > 0. && h > 0.) || ![left, top, w, h].iter().all(|v| v.abs() <= 65536.) {
            return None;
        }
        // With non-integral analytic coverage, an additional translucent
        // source factor would require guessing the backend's blend precision.
        if analytic && (color.alpha != 255 || w < 1. || h < 1. || !matches!(scale, 1. | 2. | 4.)) {
            return None;
        }
        let xs = partitions(left, w, analytic);
        let ys = partitions(top, h, analytic);
        for xx in xs.windows(2) {
            for yy in ys.windows(2) {
                let l = xx[0].max(region.x as f32);
                let r = xx[1].min(region.right() as f32);
                let t = yy[0].max(region.y as f32);
                let b = yy[1].min(region.bottom() as f32);
                if l >= r || t >= b {
                    continue;
                }
                let a = if analytic {
                    let coverage = axis_coverage(l, left, w) * axis_coverage(t, top, h);
                    (coverage * 256. + 0.5).floor() as u8
                } else {
                    color.alpha
                };
                if a == 0 {
                    continue;
                }
                if spans.len() >= MAX_SPANS
                    || spans.iter().any(
                        |Span {
                             edges: [x0, y0, x1, y1],
                             ..
                         }| { l < *x1 && r > *x0 && t < *y1 && b > *y0 },
                    )
                {
                    return None;
                }
                // Straight UNORM8 over transparent black. There are no
                // halfway ties because the divisor is odd.
                let channel = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
                spans.push(Span {
                    edges: [l, t, r, b],
                    rgba: [
                        channel(color.red),
                        channel(color.green),
                        channel(color.blue),
                        a,
                    ],
                });
            }
        }
    }
    (transforms.is_empty() && clips.is_empty() && layers.is_empty() && !spans.is_empty())
        .then_some(spans)
}

// A translated analytic rectangle has at most two fringe pixels per
// axis. The interior is a single span, independent of its area.
fn partitions(start: f32, extent: f32, analytic: bool) -> [f32; 4] {
    let end = start + extent;
    if analytic {
        [start.floor(), start.ceil(), end.floor(), end.ceil()]
    } else {
        [start.round(), start.round(), end.round(), end.round()]
    }
}

// The >= 1 physical-pixel branch of square_rect_shader's axis_coverage.
fn axis_coverage(pixel: f32, start: f32, extent: f32) -> f32 {
    let p = pixel + 0.5 - start;
    (0.5 + p).min(extent - p + 0.5).clamp(0., 1.)
}
