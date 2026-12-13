//! Bypass an isolated source only when its exact UNORM8 pixels are known.
//! The destination snapshot and the integer opacity restore stay unchanged.
use super::*;

const MAX_RECTS: usize = 32;
// A retained picture typically comes wrapped in push/pop translation.
const MAX_COMMANDS: usize = 3 * MAX_RECTS;

impl WgpuRenderer {
    pub(super) fn fold_opacity_rects(
        &self,
        group: LayerGroup<'_>,
        alpha: f32,
    ) -> Option<DrawBatch> {
        let LayerGroup {
            bounds,
            parent_clip,
            translation,
            scale,
            commands,
            layer,
            ..
        } = group;
        if self.lowering_slot != 0
            || self.offscreen_nesting_depth != 0
            || self.content_opacity != 1.
            || !matches!(
                self.config.format,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )
            || !alpha.is_finite()
            || incular_painting::flutter_layer_opacity(alpha) != alpha
            || !matches!(
                parent_clip,
                ClipState::Unbounded | ClipState::Rect(ClipRect { soft: 0, .. })
            )
            || self.target_origin != Offset::ZERO
            || !matches!(scale, 1. | 2. | 4.)
            || commands.len() > MAX_COMMANDS
        {
            return None;
        }
        // Use the isolated target's coordinates, not an estimate of the
        // visible bounds. Reject cropping, resampling and subpixel edges.
        let x = bounds.origin.x * scale;
        let y = bounds.origin.y * scale;
        let w = bounds.size.width * scale;
        let h = bounds.size.height * scale;
        let tw = self.target_width as f32;
        let th = self.target_height as f32;
        if !aligned([x, y, w, h]) || x + w > tw || y + h > th {
            return None;
        }
        let mut transform = Transform::translation(translation - bounds.origin);
        let mut stack = [Transform::IDENTITY; 8];
        let mut depth = 0usize;
        // Bounded pairwise proof: at most 496 comparisons; no large
        // temporary allocation for opaque pictures that miss the fast path.
        let mut storage = [[0.; 5]; MAX_RECTS];
        let mut count = 0;
        for (index, command) in incular_rendering::expand_pictures(commands).enumerate() {
            if index >= MAX_COMMANDS {
                return None;
            }
            match command {
                PaintCommand::PushTransform { transform: local } if local.is_translation() => {
                    *stack.get_mut(depth)? = transform;
                    depth += 1;
                    transform = transform.then(*local);
                }
                PaintCommand::PopTransform => {
                    depth = depth.checked_sub(1)?;
                    transform = stack[depth];
                }
                PaintCommand::Rect { rect, color } | PaintCommand::CanvasRect { rect, color }
                    if color.alpha == 255 && count < MAX_RECTS =>
                {
                    let offset = transform.translation_offset();
                    // Exact device-coordinate arithmetic in the isolated vertex
                    // shader too: rule out cancellation of large or fractional
                    // coordinates that merely looks aligned after rounding.
                    if ![rect.origin.x, rect.origin.y, offset.x, offset.y]
                        .into_iter()
                        .all(|v| {
                            let p = v * scale;
                            p.abs() <= 65536. && p.fract() == 0.
                        })
                    {
                        return None;
                    }
                    let origin = rect.origin + offset;
                    let l = origin.x * scale;
                    let t = origin.y * scale;
                    let width = rect.size.width * scale;
                    let height = rect.size.height * scale;
                    let r = l + width;
                    let b = t + height;
                    if !aligned([l, t, width, height])
                        || r > w
                        || b > h
                        || storage[..count]
                            .iter()
                            .any(|&[left, top, right, bottom, _]| {
                                l < right && t < bottom && r > left && b > top
                            })
                    {
                        return None;
                    }
                    let rgb = u32::from_le_bytes([color.red, color.green, color.blue, 0]);
                    storage[count] = [l, t, r, b, rgb as f32];
                    count += 1;
                }
                _ => return None,
            }
        }
        if depth != 0 || count < 2 {
            return None;
        }
        // Omitted pixels have source RGBA zero, hence destination weight
        // 256 in the byte restore and exactly the original destination.
        for [l, t, r, b, _] in &mut storage[..count] {
            [*l, *t, *r, *b] = ndc_rect(x + *l, y + *t, *r - *l, *b - *t, tw, th);
        }
        let mut instance = composite_instance(
            Placed::new(bounds.origin, w as u32, h as u32),
            Placed::new(self.target_origin, self.target_width, self.target_height),
            scale,
            alpha,
        );
        instance.options = [
            BlendMode::SrcOver.code() as f32,
            tw,
            th,
            PRECISE_OPACITY_RESTORE,
        ];
        instance.color = [0.; 4];
        Some(DrawBatch::Blend {
            layer,
            clip: parent_clip,
            mode: BlendMode::SrcOver,
            source: BlendSource::SolidRects(storage[..count].into()),
            instance,
        })
    }
}

fn aligned([x, y, w, h]: [f32; 4]) -> bool {
    x >= 0. && y >= 0. && w > 0. && h > 0. && [x, y, w, h].into_iter().all(|v| v.fract() == 0.)
}
