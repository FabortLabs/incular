//! Opt-in scroll blits for one provably opaque clipped translation.
//!
//! A swapchain image is not the previous frame. Draw the fixed prefix and
//! exposed strips into a freshly cleared target, copy the overlap from a
//! separate owned viewport texture, then refresh that texture. Only a
//! successful presentation publishes its history. No same-subresource
//! overlapping copy, speculative pixel validity or destination sampling.

use super::*;
use crate::render_plan::{ClipRect, quad_bounds};
use incular_painting::{SlotKind, SlotTable};

const MAX_HISTORY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_COORDINATE: f32 = 16_384.;

#[derive(Clone, Copy)]
struct Proof {
    viewport: PixelRect,
    clip: ClipState,
    first_moving: usize,
}

struct History {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    proof: Proof,
    key: LoweredScene,
    offset: [f32; 2],
}

impl History {
    fn bytes(&self) -> usize {
        (self.proof.viewport.area() * 4) as usize
    }
}

#[derive(Default)]
pub(super) struct ScrollReuse {
    pub(super) enabled: bool,
    pub(super) added_copy_dst: bool,
    valid: Option<History>,
    working: Option<History>,
    pending: Option<History>,
    rejected: Option<LoweredScene>,
}

impl ScrollReuse {
    pub(super) fn begin(&mut self) {
        // A panic or failed presentation from a prior attempt did not
        // publish working/pending pixels.
        self.pending = None;
        self.working = self.valid.take();
    }

    pub(super) fn finish(&mut self, outcome: &FrameOutcome) {
        self.valid = match outcome {
            FrameOutcome::Presented(_) => self.pending.take(),
            FrameOutcome::Unchanged => self.working.take(),
            FrameOutcome::Skipped(_) => None,
        };
        self.working = None;
        self.pending = None;
    }

    pub(super) fn bytes(&self) -> usize {
        [&self.valid, &self.working, &self.pending]
            .into_iter()
            .flatten()
            .map(History::bytes)
            .sum()
    }

    pub(super) fn invalidate(&mut self) -> usize {
        let bytes = self.bytes();
        self.valid = None;
        self.working = None;
        self.pending = None;
        self.rejected = None;
        bytes
    }
}

fn integral(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAX_COORDINATE && value.fract() == 0.
}

fn rect_edges(rect: Rect, scale: f32) -> Option<[f32; 4]> {
    let edges = [
        rect.origin.x * scale,
        rect.origin.y * scale,
        (rect.origin.x + rect.size.width) * scale,
        (rect.origin.y + rect.size.height) * scale,
    ];
    (edges.iter().all(|&edge| integral(edge)) && edges[2] > edges[0] && edges[3] > edges[1])
        .then_some(edges)
}

fn from_scissor([x, y, width, height]: [u32; 4]) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

fn intersection(a: PixelRect, b: PixelRect) -> Option<PixelRect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    (right > x && bottom > y).then(|| PixelRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn covers(a: PixelRect, b: PixelRect) -> bool {
    a.x <= b.x && a.y <= b.y && a.right() >= b.right() && a.bottom() >= b.bottom()
}

/// Exact hard scissor; reject fractional, transformed/soft, or off-target
/// viewports rather than approximating their pixel coverage.
fn viewport(clip: ClipState, scale: f32, width: u32, height: u32) -> Option<PixelRect> {
    let ClipState::Rect(rect) = clip else {
        return None;
    };
    if rect.soft != 0 {
        return None;
    }
    let [x, y, right, bottom] = rect_edges(rect.rect, scale)?;
    if x < 0. || y < 0. || right > width as f32 || bottom > height as f32 {
        return None;
    }
    let pixels = PixelRect {
        x: x as u32,
        y: y as u32,
        width: (right - x) as u32,
        height: (bottom - y) as u32,
    };
    (pixels.area() * 4 <= MAX_HISTORY_BYTES
        && scissor_rect(clip, width, height, scale).map(from_scissor) == Some(pixels))
    .then_some(pixels)
}

fn clip_for(pixels: PixelRect, scale: f32, width: u32, height: u32) -> Option<ClipState> {
    let clip = ClipState::Rect(ClipRect::hard(Rect::from_origin_size(
        Offset::new(pixels.x as f32 / scale, pixels.y as f32 / scale),
        Size::new(pixels.width as f32 / scale, pixels.height as f32 / scale),
    )));
    // The existing clip path rounds outward; never assume division by a
    // fractional DPR produced the exact proposed strip.
    (scissor_rect(clip, width, height, scale).map(from_scissor) == Some(pixels)).then_some(clip)
}

fn eligible_commands(list: &DisplayList) -> bool {
    let mut clips = 0;
    let mut slots = 0;
    for command in incular_painting::expand_pictures(list.commands()) {
        match command {
            PaintCommand::PushClip { .. } => clips += 1,
            PaintCommand::PushSlot {
                slot: 1,
                kind: SlotKind::Translation,
            } => slots += 1,
            PaintCommand::PushTransform { transform } if transform.is_translation() => {}
            PaintCommand::Rect { color, .. }
            | PaintCommand::HardEdgeRect { color, .. }
            | PaintCommand::GlyphRun { color, .. }
                if color.alpha == 255 => {}
            PaintCommand::Picture { .. }
            | PaintCommand::PopTransform
            | PaintCommand::PopClip
            | PaintCommand::PopSlot => {}
            _ => return false,
        }
    }
    clips == 1 && slots == 1
}

// The snapped-text shader recomputes floor(baseline + offset + 0.5).
// Integer deltas preserve its rounding except close to a half-pixel tie
// where f32 addition can cross the tie. Half-integers themselves are exact;
// otherwise keep a margin larger than the ULP at our bounded coordinates.
fn stable_baseline(baseline: f32) -> bool {
    if !baseline.is_finite() || baseline.abs() > MAX_COORDINATE {
        return false;
    }
    let from_half = (baseline - baseline.floor() - 0.5).abs();
    from_half == 0. || from_half >= 0.01
}

fn moving_clip(batch: &DrawBatch, scale: f32) -> Option<ClipState> {
    match batch {
        DrawBatch::RoundedRects {
            clip,
            gradient: None,
            instances,
            ..
        } if !instances.is_empty()
            && instances.iter().all(|instance| {
                instance.draw_slot() == 1
                    && instance.flags == 1
                    && instance.color[3] == 255
                    && instance.radii == [0.; 4]
                    && instance.options[0] == 0.
                    && instance.options[1] == 0.
                    && instance.affine == [scale, 0., 0., scale]
                    && quad_bounds(instance.rect, instance.affine, &instance.translation)
                        .iter()
                        .all(|&edge| integral(edge))
            }) =>
        {
            Some(*clip)
        }
        DrawBatch::Glyphs {
            clip,
            snapped: true,
            clear: false,
            instances,
            ..
        } if !instances.is_empty()
            && instances.iter().all(|instance| {
                instance.draw_slot() == 1
                    && instance.color[3] == 255
                    && instance.affine == [1., 0., 0., 1.]
                    && instance.translation == [0., 0.]
                    && instance.rect.iter().all(|&edge| integral(edge))
                    && stable_baseline(instance.baseline)
            }) =>
        {
            Some(*clip)
        }
        _ => None,
    }
}

fn proof(
    list: &DisplayList,
    batches: &[DrawBatch],
    scale: f32,
    width: u32,
    height: u32,
    background_opaque: bool,
) -> Option<Proof> {
    if !eligible_commands(list) {
        return None;
    }
    let first_moving = batches
        .iter()
        .position(|batch| moving_clip(batch, scale).is_some())?;
    let clip = moving_clip(&batches[first_moving], scale)?;
    let viewport = viewport(clip, scale, width, height)?;
    if batches[first_moving..]
        .iter()
        .any(|batch| moving_clip(batch, scale) != Some(clip))
    {
        return None;
    }
    let mut opaque = background_opaque;
    for batch in &batches[..first_moving] {
        // A static opaque uniform cover is safe below the translating
        // subtree. Anything else touching its pixels is not; in particular
        // a sticky row, focus ring, scrollbar or other fixed occluder.
        let DrawBatch::Rectangles {
            clip: fixed,
            instances,
            ..
        } = batch
        else {
            return None;
        };
        let fixed = match fixed {
            ClipState::Unbounded => PixelRect::full(width, height),
            ClipState::Rect(_) => viewport_rect(*fixed, scale, width, height)?,
            _ => return None,
        };
        for instance in instances {
            if instance.color.alpha != 255 {
                return None;
            }
            let [x, y, right, bottom] = rect_edges(instance.rect, scale)?;
            let x = x.max(0.) as u32;
            let y = y.max(0.) as u32;
            let right = (right.max(0.) as u32).min(width);
            let bottom = (bottom.max(0.) as u32).min(height);
            if right <= x || bottom <= y {
                continue;
            }
            let rect = PixelRect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            };
            if let Some(visible) = intersection(rect, fixed)
                && visible.touches(viewport)
            {
                if !covers(visible, viewport) {
                    return None;
                }
                opaque = true;
            }
        }
    }
    opaque.then_some(Proof {
        viewport,
        clip,
        first_moving,
    })
}

fn viewport_rect(clip: ClipState, scale: f32, width: u32, height: u32) -> Option<PixelRect> {
    // Static fixed clips need not fit the history budget.
    let ClipState::Rect(rect) = clip else {
        return None;
    };
    if rect.soft != 0 {
        return None;
    }
    rect_edges(rect.rect, scale)?;
    scissor_rect(clip, width, height, scale).map(from_scissor)
}

fn offset(table: Option<&SlotTable>, slots: &SlotFrame) -> Option<[f32; 2]> {
    let table = table?;
    if table.entries().len() != 2
        || table.entries().iter().any(|entry| entry.opacity != 1.)
        || table.animation(1).is_some()
        || table.affine(1).is_some()
    {
        return None;
    }
    let offset = slots.static_glyph_offset(1)?;
    offset.iter().all(|&v| integral(v)).then_some(offset)
}

#[derive(Clone, Copy)]
struct Blit {
    source: wgpu::Origin3d, // in history texture coordinates
    destination: PixelRect,
    first: ClipState,
    second: Option<ClipState>,
}

fn blit(
    viewport: PixelRect,
    dx: i32,
    dy: i32,
    scale: f32,
    width: u32,
    height: u32,
) -> Option<Blit> {
    if (dx == 0 && dy == 0)
        || dx.unsigned_abs() >= viewport.width
        || dy.unsigned_abs() >= viewport.height
    {
        return None;
    }
    let destination = PixelRect {
        x: viewport.x + dx.max(0) as u32,
        y: viewport.y + dy.max(0) as u32,
        width: viewport.width - dx.unsigned_abs(),
        height: viewport.height - dy.unsigned_abs(),
    };
    let horizontal = (dy != 0).then(|| PixelRect {
        x: viewport.x,
        y: if dy > 0 {
            viewport.y
        } else {
            destination.bottom()
        },
        width: viewport.width,
        height: dy.unsigned_abs(),
    });
    let vertical = (dx != 0).then(|| PixelRect {
        x: if dx > 0 {
            viewport.x
        } else {
            destination.right()
        },
        y: destination.y,
        width: dx.unsigned_abs(),
        height: destination.height,
    });
    let first = clip_for(horizontal.or(vertical)?, scale, width, height)?;
    let second = if let (Some(_), Some(vertical)) = (horizontal, vertical) {
        Some(clip_for(vertical, scale, width, height)?)
    } else {
        None
    };
    Some(Blit {
        source: wgpu::Origin3d {
            x: (-dx).max(0) as u32,
            y: (-dy).max(0) as u32,
            z: 0,
        },
        destination,
        first,
        second,
    })
}

fn change_clips(batches: &mut [DrawBatch], clip: ClipState) {
    for batch in batches {
        match batch {
            DrawBatch::RoundedRects { clip: current, .. }
            | DrawBatch::Glyphs { clip: current, .. } => *current = clip,
            _ => unreachable!("proof only admits these moving batches"),
        }
    }
}

fn origin(rect: PixelRect) -> wgpu::Origin3d {
    wgpu::Origin3d {
        x: rect.x,
        y: rect.y,
        z: 0,
    }
}

fn copy(
    encoder: &mut wgpu::CommandEncoder,
    source: &wgpu::Texture,
    source_origin: wgpu::Origin3d,
    destination: &wgpu::Texture,
    destination_origin: wgpu::Origin3d,
    size: PixelRect,
) {
    encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: source,
            mip_level: 0,
            origin: source_origin,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
            texture: destination,
            mip_level: 0,
            origin: destination_origin,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        },
    );
}

impl WgpuRenderer {
    #[expect(
        clippy::too_many_arguments,
        reason = "same direct-pass target and uploaded streams; history must follow this exact frame"
    )]
    pub(super) fn encode_scroll_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        view: &wgpu::TextureView,
        batches: &mut [DrawBatch],
        list: &DisplayList,
        key: LoweredScene,
        reuse: bool,
        scale: f32,
        width: u32,
        height: u32,
        bases: [u64; 6],
    ) -> Result<(u32, u32), RendererError> {
        let clear = self.scene_background_clear();
        let mut old = self.scroll_reuse.working.take();
        let current = offset(list.slot_table(), &self.slots);
        let stable = reuse
            && old
                .as_ref()
                .is_some_and(|h| h.key == key && h.texture.format() == target.format());
        let proof = if current.is_none()
            || key.revision.is_none()
            || !target
                .usage()
                .contains(wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST)
            || target.width() != width
            || target.height() != height
            || target.sample_count() != 1
            || !matches!(
                target.format(),
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )
            || self.alpha_plan.requires_straight_alpha_conversion()
        {
            None
        } else if stable {
            old.as_ref().map(|h| h.proof)
        } else if reuse && self.scroll_reuse.rejected == Some(key) {
            None
        } else {
            let proof = proof(list, batches, scale, width, height, clear.a == 1.);
            self.scroll_reuse.rejected = proof.is_none().then_some(key);
            proof
        };
        let (Some(proof), Some(current)) = (proof, current) else {
            return self.encode_batches(
                encoder,
                view,
                None,
                BatchSpan::from(&*batches),
                width,
                height,
                scale,
                clear,
                None,
                false,
                bases,
            );
        };
        let plan = if stable {
            old.as_ref().and_then(|history| {
                let [dx, dy] = [
                    current[0] - history.offset[0],
                    current[1] - history.offset[1],
                ];
                (integral(dx) && integral(dy))
                    .then(|| blit(proof.viewport, dx as i32, dy as i32, scale, width, height))
                    .flatten()
            })
        } else {
            None
        };
        let rendered = if let Some(plan) = plan {
            // First pass clears the entire new target and draws its fixed
            // prefix plus the first strip. An optional second load pass
            // draws only the moving suffix with its original stream bases.
            change_clips(&mut batches[proof.first_moving..], plan.first);
            let first = self.encode_batches(
                encoder,
                view,
                None,
                BatchSpan::from(&*batches),
                width,
                height,
                scale,
                clear,
                None,
                false,
                bases,
            );
            change_clips(&mut batches[proof.first_moving..], proof.clip);
            let mut result = first?;
            if let Some(second) = plan.second {
                let mut suffix_bases = bases;
                for batch in &batches[..proof.first_moving] {
                    super::rendering::advance_streams(batch, &mut suffix_bases);
                }
                let suffix = &mut batches[proof.first_moving..];
                change_clips(suffix, second);
                let second = self.encode_batches(
                    encoder,
                    view,
                    None,
                    BatchSpan::from(&*suffix),
                    width,
                    height,
                    scale,
                    clear,
                    None,
                    true,
                    suffix_bases,
                );
                change_clips(suffix, proof.clip);
                let second = second?;
                result.0 += second.0;
                result.1 += second.1;
                self.counters.scroll_extra_passes += 1;
            }
            let history = old.as_ref().expect("blit from valid separate history");
            self.graph.transfer(&history.view, view);
            copy(
                encoder,
                &history.texture,
                plan.source,
                target,
                origin(plan.destination),
                plan.destination,
            );
            self.counters.scroll_reused_frames += 1;
            self.counters.scroll_reused_pixels += plan.destination.area();
            self.counters.scroll_copy_bytes += plan.destination.area() * 4;
            self.counters.scroll_redrawn_pixels += proof.viewport.area() - plan.destination.area();
            result
        } else {
            let result = self.encode_batches(
                encoder,
                view,
                None,
                BatchSpan::from(&*batches),
                width,
                height,
                scale,
                clear,
                None,
                false,
                bases,
            )?;
            self.counters.scroll_redrawn_pixels += proof.viewport.area();
            if stable && old.as_ref().is_some_and(|h| h.offset == current) {
                // A forced capture of the unchanged scene needs the normal
                // frame, but the fully valid viewport history is identical.
                self.scroll_reuse.pending = old;
                return Ok(result);
            }
            result
        };
        let texture = old
            .take()
            .filter(|h| {
                h.texture.width() == proof.viewport.width
                    && h.texture.height() == proof.viewport.height
                    && h.texture.format() == target.format()
            })
            .map_or_else(
                || {
                    self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("scroll viewport history"),
                        size: wgpu::Extent3d {
                            width: proof.viewport.width,
                            height: proof.viewport.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: target.format(),
                        usage: wgpu::TextureUsages::COPY_SRC
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                },
                |history| history.texture,
            );
        let history_view = texture.create_view(&Default::default());
        self.graph.transfer(view, &history_view);
        copy(
            encoder,
            target,
            origin(proof.viewport),
            &texture,
            wgpu::Origin3d::ZERO,
            proof.viewport,
        );
        self.counters.scroll_copy_bytes += proof.viewport.area() * 4;
        self.scroll_reuse.pending = Some(History {
            texture,
            view: history_view,
            proof,
            key,
            offset: current,
        });
        Ok(rendered)
    }
}
