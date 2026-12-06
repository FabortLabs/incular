//! Execution of matrix image-filter stages over a subtree: Flutter's
//! `ImageFilterLayer` with `ImageFilter.matrix`, which `Transform` uses when
//! it has a `filterQuality`. The child renders untransformed into the
//! layer's retained source, and one affine resample with the requested
//! sampling draws it through the matrix into the layer's effect texture.

#[cfg(not(incular_d3d11))]
use super::effects::EffectPasses;
use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::render_passes::MatrixGlyphInkProof;
use crate::render_plan::{ConvexScan, clip_convex_to_rectangle, prepare_convex_scan};

const MATRIX_HALF_BYTE_BOX: u32 = 15;
const MATRIX_ROTATED_COVERAGE: u32 = 16;

impl WgpuRenderer {
    /// Lowers a matrix filter group to the `Filtered` composite of its
    /// resampled source, clipped by `parent_clip`. A singular matrix or
    /// stage has no raster output, even if the frontend recorded it.
    /// Reject it before allocating an offscreen source.
    pub(super) fn lower_matrix_filter_group(
        &mut self,
        mut group: LayerGroup<'_>,
        filter: MatrixFilterStage,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let LayerGroup {
            scale,
            layer,
            parent_clip,
            ..
        } = group;
        if parent_clip == ClipState::Empty {
            return Ok(None);
        }
        let (Some(stage_inverse), Some(matrix_inverse)) =
            (filter.stage.inverse(), filter.matrix.inverse())
        else {
            return Ok(None);
        };
        // The result covers the transformed bounds within the target.
        let target_rect = Rect::from_origin_size(
            self.target_origin,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        let mut filtered_bounds = filter.filtered_bounds;
        let mut glyph_proof = None;
        let [a, b, c, d, ..] = filter.matrix.coefficients();
        if matrix_mode(filter.sampling) == 6
            && [a, b, c, d] == [0.5, 0., 0., 0.5]
            && let Some(ink) = simple_shape_source_ink(
                group.commands,
                Transform::translation(self.target_origin + group.translation),
                self.target_origin,
                scale,
            )
        {
            let Some(request) = filter
                .stage
                .then(matrix_inverse)
                .then(stage_inverse)
                .try_transform_rect_bbox(target_rect)
            else {
                return Ok(None);
            };
            let pad = scale.recip();
            let request = Rect::from_origin_size(
                request.origin - Offset::new(pad, pad),
                Size::new(
                    request.size.width + 2. * pad,
                    request.size.height + 2. * pad,
                ),
            );
            let source_bounds = ink
                .bounds
                .intersection(group.bounds)
                .and_then(|bounds| bounds.intersection(request));
            if let Some(source_bounds) = source_bounds {
                let proof = MatrixGlyphInkProof {
                    active_origin: self.target_origin,
                    translation: group.translation,
                    candidate: source_bounds,
                };
                let fits = if ink.has_glyphs() {
                    let fits = self.prove_matrix_glyph_ink(group, &ink, proof);
                    glyph_proof = Some((proof, fits));
                    fits
                } else {
                    true
                };
                if fits {
                    let Some(output_bounds) = filter
                        .stage
                        .then(filter.matrix)
                        .then(stage_inverse)
                        .try_transform_rect_bbox(source_bounds)
                    else {
                        return Ok(None);
                    };
                    group.bounds = source_bounds;
                    let Some(bounds) = filtered_bounds.intersection(output_bounds) else {
                        return Ok(None);
                    };
                    filtered_bounds = bounds;
                }
            } else if !ink.has_glyphs() {
                return Ok(None);
            }
        }
        let Some(visible) = intersect_rect(filtered_bounds, target_rect) else {
            return Ok(None);
        };
        let left = ((visible.origin.x - self.target_origin.x) * scale)
            .floor()
            .max(0.);
        let top = ((visible.origin.y - self.target_origin.y) * scale)
            .floor()
            .max(0.);
        let right = ((visible.origin.x + visible.size.width - self.target_origin.x) * scale)
            .ceil()
            .min(self.target_width as f32);
        let bottom = ((visible.origin.y + visible.size.height - self.target_origin.y) * scale)
            .ceil()
            .min(self.target_height as f32);
        if right <= left || bottom <= top {
            return Ok(None);
        }
        let (width, height) = ((right - left) as u32, (bottom - top) as u32);
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let output_origin = self.target_origin + Offset::new(left / scale, top / scale);
        if filter.sampling == incular_painting::ImageSampling::Nearest {
            // Nearest reads exactly the texel containing the mapped center.
            // Project the visible pixel footprint back before allocation;
            // distant ink cannot affect any of those samples.
            let output = Rect::from_origin_size(
                output_origin,
                Size::new(width as f32 / scale, height as f32 / scale),
            );
            let Some(bounds) = filter
                .stage
                .then(matrix_inverse)
                .then(stage_inverse)
                .try_transform_rect_bbox(output)
                .and_then(|required| group.bounds.intersection(required))
            else {
                return Ok(None);
            };
            group.bounds = bounds;
        }
        let Some(source) = self.lower_source_group(group)? else {
            return Ok(None);
        };
        if let Some(proof) = glyph_proof
            && let Some(entry) = self.offscreen_cache.get_mut(&layer)
            && entry.matrix_glyph_ink.as_deref() != Some(&proof)
        {
            entry.matrix_glyph_ink = Some(Box::new(proof));
        }
        // An output texel `e` shows the source at
        // S · (W · M⁻¹ · W⁻¹ · (e / S + output_origin) - source_origin).
        let sampling = Transform::scale(scale)
            .then(Transform::translation(Offset::new(
                -source.origin.x,
                -source.origin.y,
            )))
            .then(filter.stage)
            .then(matrix_inverse)
            .then(stage_inverse)
            .then(Transform::translation(output_origin))
            .then(Transform::scale(1. / scale));
        self.render_matrix_filter(
            MatrixResample {
                layer,
                generation: self.offscreen_cache[&layer].revision,
                scale,
                sampling,
                quality: filter.sampling,
                source,
            },
            width,
            height,
        )?;
        self.counters.effect_chain_compilations += 1;
        Ok(Some(DrawBatch::Filtered {
            clip: parent_clip,
            layer,
            instance: composite_instance(
                Placed::new(output_origin, width, height),
                Placed::new(self.target_origin, self.target_width, self.target_height),
                scale,
                1.,
            ),
        }))
    }

    /// A glyph quad wholly inside the known shape hull cannot extend
    /// the source. Measure its real atlas placement only when that
    /// would make a mixed source eligible, then retain the proof with
    /// the same offscreen source, scale, and placement.
    fn prove_matrix_glyph_ink(
        &mut self,
        group: LayerGroup<'_>,
        ink: &SimpleShapeInk<'_>,
        proof: MatrixGlyphInkProof,
    ) -> bool {
        let scale = group.scale;
        if let Some(entry) = self.offscreen_cache.get(&group.layer)
            && entry.generation == group.generation
            && entry.scale_factor_bits == scale.to_bits()
            && entry.device_generation == self.device_generation
            && let Some(&(cached, fits)) = entry.matrix_glyph_ink.as_deref()
            && cached == proof
        {
            return fits;
        }
        let at = proof.candidate.origin - self.target_origin;
        let source_origin = self.target_origin
            + Offset::new(
                (at.x * scale).floor() / scale,
                (at.y * scale).floor() / scale,
            );
        let stable =
            |offset: Offset| (offset.x.abs().max(offset.y.abs()) * scale) <= (1u32 << 20) as f32;
        if !stable(source_origin) || !stable(self.target_origin) {
            return false;
        }
        let pad = scale.recip();
        // Moving the offscreen origin is an integer device-pixel
        // rebase. Keep a physical pixel of slack when certifying text,
        // rather than letting roundoff at the hull enter this fast path.
        let Some(size) = Size::maybe_new(
            ink.bounds.size.width - 2. * pad,
            ink.bounds.size.height - 2. * pad,
        ) else {
            return false;
        };
        let inner = Rect::from_origin_size(ink.bounds.origin + Offset::new(pad, pad), size);
        for &(run, world) in ink.glyphs.iter().flatten() {
            if !stable(world.translation_offset()) || !stable(run.origin) {
                return false;
            }
            let surface = GlyphSurface {
                transform: Transform::translation(Offset::ZERO - source_origin).then(world),
                width: 1.,
                height: 1.,
                scale,
            };
            let paint = GlyphRunPaint::new(Color::WHITE, surface);
            let mut resolver = self.shared.resolve_glyph_run(run, f64::from(scale));
            for glyph in run.glyphs.iter() {
                if !stable(glyph.offset) {
                    return false;
                }
                let origin = glyph_device_origin(run, glyph.offset, surface);
                let Some((entry, fresh)) = resolver.resolve(
                    glyph.id,
                    glyph_phase(origin),
                    &mut self.frame_pinned_glyph_pages,
                ) else {
                    return false;
                };
                if entry.width == 0 || entry.height == 0 {
                    continue;
                }
                if fresh {
                    self.counters.texture_upload_bytes +=
                        u64::from(entry.width + ATLAS_PADDING * 2)
                            * u64::from(entry.height + ATLAS_PADDING * 2);
                }
                let instance = glyph_instance(run, glyph.offset, entry, &paint, surface, origin);
                let [x, y, w, h] = instance.rect;
                let [a, b, c, d] = instance.affine.map(f64::from);
                let [tx, ty, ..] = instance.translation.map(f64::from);
                let Some(rect) =
                    Transform::from_coefficients([a, b, c, d, tx, ty]).try_transform_rect_bbox(
                        Rect::from_origin_size(Offset::new(x, y), Size::new(w, h)),
                    )
                else {
                    return false;
                };
                let logical = Rect::from_origin_size(
                    source_origin + Offset::new(rect.origin.x / scale, rect.origin.y / scale),
                    Size::new(rect.size.width / scale, rect.size.height / scale),
                );
                if !(logical.origin.x >= inner.origin.x
                    && logical.origin.y >= inner.origin.y
                    && logical.origin.x + logical.size.width <= inner.origin.x + inner.size.width
                    && logical.origin.y + logical.size.height <= inner.origin.y + inner.size.height)
                {
                    return false;
                }
            }
        }
        true
    }

    /// Resamples the retained source of `layer` through `sampling` into
    /// its effect texture, reusing the previous result while the source,
    /// the map and the size are unchanged.
    fn render_matrix_filter(
        &mut self,
        resample: MatrixResample,
        width: u32,
        height: u32,
    ) -> Result<(), RendererError> {
        let MatrixResample {
            layer,
            generation,
            scale,
            sampling,
            quality,
            source,
        } = resample;
        let mode = matrix_mode(quality);
        let coefficients = sampling.to_kurbo().as_coeffs().map(|value| value as f32);
        let mut matrix_bits = [0; 20];
        for (bits, value) in matrix_bits.iter_mut().zip(coefficients) {
            *bits = value.to_bits();
        }
        let stage_bits = [mode, source.width, source.height, 0, 0, 0, 0];
        if let Some(entry) = self.effect_cache.get_mut(&layer)
            && entry.source_generation == generation
            && entry.width == width
            && entry.height == height
            && entry.scale_factor_bits == scale.to_bits()
            && entry.matrix_bits == matrix_bits
            && entry.stage_bits == stage_bits
            && entry.target.format == self.window_gpu.config.format
            && entry.device_generation == self.device_generation
        {
            entry.last_used_frame = self.counters.frames;
            self.counters.effect_stage_cache_hits += 1;
            return Ok(());
        }
        if let Some(previous) = self.effect_cache.remove(&layer) {
            self.remove_effect_cache_bytes(previous.bytes);
            self.offscreen_target_pool.recycle(previous.target);
        }
        let target = self.take_effect_temp(width, height);
        let source_target = self
            .offscreen_cache
            .get(&layer)
            .expect("source cache for matrix filter")
            .target
            .clone();
        let coverage = rotated_matrix_coverage(&source_target, &target, sampling, quality);
        self.sample_matrix_stage(&source_target, &target, sampling, quality, coverage)?;
        let bind_group =
            self.create_composite_bind_group(&target, "incular matrix filter bind group");
        let bytes = target.bytes();
        self.effect_cache.insert(
            layer,
            EffectCacheEntry {
                target,
                bind_group,
                width,
                height,
                scale_factor_bits: scale.to_bits(),
                source_generation: generation,
                sigma_x_bits: 0,
                sigma_y_bits: 0,
                matrix_bits,
                stage_bits,
                device_generation: self.device_generation,
                last_used_frame: self.counters.frames,
                bytes,
                downsample_factor: 1,
                revision: next_texture_revision(),
                backdrop_signature: None,
            },
        );
        self.add_effect_cache_bytes(bytes);
        self.counters.effect_stage_cache_misses += 1;
        self.counters.effect_stage_rerenders += 1;
        self.counters.matrix_filter_passes += 1;
        Ok(())
    }

    /// Resamples either an isolated subtree or a captured backdrop with
    /// the same device-pixel affine map, sampling policy, and edge rules.
    pub(super) fn sample_matrix_target(
        &mut self,
        source: &OffscreenTarget,
        target: &OffscreenTarget,
        sampling: Transform,
        quality: incular_painting::ImageSampling,
    ) -> Result<(), RendererError> {
        self.sample_matrix_stage(source, target, sampling, quality, None)
    }

    fn sample_matrix_stage(
        &mut self,
        source: &OffscreenTarget,
        target: &OffscreenTarget,
        sampling: Transform,
        quality: incular_painting::ImageSampling,
        coverage: Option<ConvexScan<8>>,
    ) -> Result<(), RendererError> {
        let mode = matrix_mode(quality);
        let coefficients = sampling.to_kurbo().as_coeffs().map(|value| value as f32);
        let mode = if coverage.is_some() {
            MATRIX_ROTATED_COVERAGE
        } else if mode == 6 && aligned_byte_half_scale(coefficients, source, target) {
            MATRIX_HALF_BYTE_BOX
        } else {
            mode
        };
        let mut weights = [0.; BLUR_WEIGHT_SLOTS];
        weights[..6].copy_from_slice(&coefficients);
        if let Some(coverage) = coverage {
            for (words, vertex) in weights[8..24]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(coverage.vertices)
            {
                words.copy_from_slice(&[vertex.x as f32, vertex.y as f32]);
            }
            weights[24..32].copy_from_slice(&coverage.slopes);
            weights[32] = coverage.shape as f32;
            weights[33] = (coverage.edge_drift + 1. / 32.) as f32;
        }
        let mut passes = self.begin_effect_passes("incular matrix sampling");
        #[cfg(not(incular_d3d11))]
        let mip_view = if mode == 6 {
            let lod = matrix_mip_level(coefficients, source.width, source.height);
            weights[6] = lod;
            if lod > 0. {
                Some(self.matrix_mip_source(source, lod.ceil() as u32, &mut passes)?)
            } else {
                None
            }
        } else {
            None
        };
        #[cfg(incular_d3d11)]
        let mip_view: Option<wgpu::TextureView> = None;
        let params = GpuBlurParams {
            source_origin: [0.; 2],
            source_size: [source.width as f32, source.height as f32],
            output_size: [target.width as f32, target.height as f32],
            direction: [1.; 2],
            radius: 0,
            mode,
            sampling_mode: 0,
            _padding: u32::from(matches!(
                target.format,
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            )),
            weights,
        };
        self.record_effect_pass(
            &mut passes,
            mip_view.as_ref().unwrap_or(&source.color_view),
            &target.color_view,
            &params,
            false,
        )?;
        self.submit_effect_passes(passes);
        Ok(())
    }

    #[cfg(not(incular_d3d11))]
    fn matrix_mip_source(
        &mut self,
        source: &OffscreenTarget,
        levels_above_base: u32,
        passes: &mut EffectPasses,
    ) -> Result<wgpu::TextureView, RendererError> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("incular matrix filter mip source"),
            size: wgpu::Extent3d {
                width: source.width,
                height: source.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels_above_base + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: source.format,
            usage: wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        passes.encoder.copy_texture_to_texture(
            source._color.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d {
                width: source.width,
                height: source.height,
                depth_or_array_layers: 1,
            },
        );
        let level_view = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut previous = level_view(0);
        let byte_levels = matches!(
            source.format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        );
        for level in 1..=levels_above_base {
            let next = level_view(level);
            let width = |shift: u32| (source.width >> shift).max(1);
            let height = |shift: u32| (source.height >> shift).max(1);
            let (parent_width, parent_height) = (width(level - 1), height(level - 1));
            let odd_axis = |extent: u32| extent > 1 && !extent.is_multiple_of(2);
            let params = GpuBlurParams {
                source_origin: [0.; 2],
                source_size: [parent_width as f32, parent_height as f32],
                output_size: [width(level) as f32, height(level) as f32],
                direction: [1.; 2],
                radius: 0,
                // Raster filters use a triangular rather than a uniform
                // area tap for an odd dimension at this level.
                mode: if odd_axis(parent_width) || odd_axis(parent_height) {
                    9
                } else {
                    7
                },
                sampling_mode: 0,
                _padding: u32::from(byte_levels),
                weights: [0.; BLUR_WEIGHT_SLOTS],
            };
            self.record_effect_pass(passes, &previous, &next, &params, false)?;
            previous = next;
        }
        Ok(texture.create_view(&wgpu::TextureViewDescriptor::default()))
    }
}

/// Some retained pictures specify layout bounds beyond their shape ink.
/// Do not include that transparent padding in the half-scale mip grid. An
/// unsupported command keeps the general retained source bounds.
struct SimpleShapeInk<'a> {
    bounds: Rect,
    glyphs: [Option<(&'a GlyphRun, Transform)>; MAX_GLYPH_RUN_PROOF],
}

const MAX_GLYPH_RUN_PROOF: usize = 8;

impl SimpleShapeInk<'_> {
    fn has_glyphs(&self) -> bool {
        self.glyphs[0].is_some()
    }
}

fn simple_shape_source_ink(
    commands: &[PaintCommand],
    initial: Transform,
    target_origin: Offset,
    scale: f32,
) -> Option<SimpleShapeInk<'_>> {
    const MAX_DEPTH: usize = 8;
    // Large text surfaces keep the ordinary one-pass glyph lowering.
    // Only a small mixed picture can benefit from this preflight.
    const MAX_GLYPH_PROOF: usize = 256;
    let mut world = [initial; MAX_DEPTH];
    let mut clips = [InkClip::Unbounded; MAX_DEPTH];
    let mut depth = 0;
    let mut clip_depth = 0;
    let mut ink = None;
    let mut glyphs = [None; MAX_GLYPH_RUN_PROOF];
    let mut glyph_runs = 0;
    let mut glyph_count = 0;
    for command in commands {
        match *command {
            PaintCommand::PushTransform { transform } => {
                let next = world[depth].then(transform);
                depth += 1;
                *world.get_mut(depth)? = next;
            }
            PaintCommand::PopTransform => depth = depth.checked_sub(1)?,
            PaintCommand::PushClip { rect } => {
                // Only whole device pixels are interchangeable with
                // real source bounds. A fractional hard scissor rounds
                // its edges, unlike the filtered geometry.
                let bounds = aligned_translation_bounds(rect, world[depth], target_origin, scale)?;
                let narrowed = clips[clip_depth].intersection(bounds);
                clip_depth += 1;
                *clips.get_mut(clip_depth)? = narrowed;
            }
            PaintCommand::PopClip => clip_depth = clip_depth.checked_sub(1)?,
            PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
            PaintCommand::Rect { rect, color }
            | PaintCommand::CanvasRect { rect, color }
            | PaintCommand::HardEdgeRect { rect, color } => {
                if color.alpha != 0 && rect.size.width > 0. && rect.size.height > 0. {
                    let rect = world[depth].try_transform_rect_bbox(rect)?;
                    if let Some(rect) =
                        clips[clip_depth].ink(rect, world[depth].is_translation())?
                    {
                        add_composition_bounds(&mut ink, rect);
                    }
                }
            }
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(color),
            } => {
                if color.alpha != 0 {
                    let rect =
                        aligned_translation_bounds(rrect.rect, world[depth], target_origin, scale)?;
                    if let Some(rect) = clips[clip_depth].ink(rect, false)? {
                        add_composition_bounds(&mut ink, rect);
                    }
                }
            }
            PaintCommand::FillPath {
                ref path,
                brush: Brush::Solid(color),
                ..
            } => {
                if color.alpha != 0 {
                    let rect = aligned_translation_bounds(
                        path.axis_aligned_oval_bounds()?,
                        world[depth],
                        target_origin,
                        scale,
                    )?;
                    if let Some(rect) = clips[clip_depth].ink(rect, false)? {
                        add_composition_bounds(&mut ink, rect);
                    }
                }
            }
            PaintCommand::GlyphRun { ref run, color } => {
                if color.alpha != 0 && !matches!(clips[clip_depth], InkClip::Empty) {
                    // A bounded clip can cull runs before atlas lookup.
                    // Do not preflight text that ordinary lowering could
                    // skip and change which glyphs are allowed to upload.
                    if !matches!(clips[clip_depth], InkClip::Unbounded) {
                        return None;
                    }
                    glyph_count += run.glyphs.len();
                    if glyph_count > MAX_GLYPH_PROOF {
                        return None;
                    }
                    *glyphs.get_mut(glyph_runs)? = Some((&**run, world[depth]));
                    glyph_runs += 1;
                }
            }
            _ => return None,
        }
    }
    (depth == 0 && clip_depth == 0).then_some(SimpleShapeInk {
        bounds: ink?,
        glyphs,
    })
}

#[derive(Clone, Copy)]
enum InkClip {
    Unbounded,
    Empty,
    Bounded(Rect),
}

impl InkClip {
    fn intersection(self, rect: Rect) -> Self {
        match self {
            Self::Unbounded => Self::Bounded(rect),
            Self::Empty => Self::Empty,
            Self::Bounded(bounds) => bounds.intersection(rect).map_or(Self::Empty, Self::Bounded),
        }
    }

    /// `None` denotes an ambiguous partially clipped nonrectangular
    /// shape. Its bounding rectangle is not its occupied ink.
    fn ink(self, bounds: Rect, rectangular: bool) -> Option<Option<Rect>> {
        match self.intersection(bounds) {
            Self::Bounded(visible) if rectangular || visible == bounds => Some(Some(visible)),
            Self::Empty => Some(None),
            _ => None,
        }
    }
}

/// A translated shape or clip on whole pixel boundaries has no coverage
/// in the adjacent pixel row.
fn aligned_translation_bounds(
    rect: Rect,
    world: Transform,
    target_origin: Offset,
    scale: f32,
) -> Option<Rect> {
    if !world.is_translation() || rect.size.width <= 0. || rect.size.height <= 0. {
        return None;
    }
    let bounds = world.try_transform_rect_bbox(rect)?;
    let at = bounds.origin - target_origin;
    let edges = [
        at.x,
        at.y,
        at.x + bounds.size.width,
        at.y + bounds.size.height,
    ];
    edges
        .into_iter()
        .map(|edge| edge * scale)
        .all(|edge| edge.is_finite() && edge.fract() == 0.)
        .then_some(bounds)
}

/// A rigid rotation at Medium quality preserves the source pixels'
/// sampling density. Its cropped texture is covered by an antialiased
/// quad, rather than by transparent bilinear reconstruction outside it.
fn rotated_matrix_coverage(
    source: &OffscreenTarget,
    target: &OffscreenTarget,
    sampling: Transform,
    quality: incular_painting::ImageSampling,
) -> Option<ConvexScan<8>> {
    if matrix_mode(quality) != 6 {
        return None;
    }
    let [a, b, c, d, ..] = sampling.to_kurbo().as_coeffs();
    let tolerance = f64::from(f32::EPSILON) * 4.;
    if b == 0.
        || c == 0.
        || (a - d).abs() > tolerance
        || (b + c).abs() > tolerance
        || (a * a + b * b - 1.).abs() > tolerance
    {
        return None;
    }
    let source_to_target = sampling.inverse()?.to_kurbo();
    let (width, height) = (f64::from(source.width), f64::from(source.height));
    let corners = [(0., 0.), (width, 0.), (width, height), (0., height)]
        .map(|(x, y)| source_to_target * kurbo::Point::new(x, y));
    clip_rotated_quad(corners, f64::from(target.width), f64::from(target.height))
}

/// Scan conversion rounds the endpoints of the visible segments, not
/// the portions beyond the output. A long clipped edge can otherwise
/// accumulate a different slope and noticeably shift the coverage.
fn clip_rotated_quad(corners: [kurbo::Point; 4], width: f64, height: f64) -> Option<ConvexScan<8>> {
    let mut polygon = [kurbo::Point::ZERO; 8];
    polygon[..4].copy_from_slice(&corners);
    let (polygon, count) = clip_convex_to_rectangle(polygon, 4, [0., 0., width, height])?;
    prepare_convex_scan(polygon, count)
}

/// At an aligned 2:1 reduction the base-level bilinear and level-one
/// mip footprints cover the same four texels. On byte targets a single
/// exact box can replace both levels. Odd sizes, misaligned origins and
/// targets that sample in a different color space keep the general path.
fn aligned_byte_half_scale(
    [a, b, c, d, x, y]: [f32; 6],
    source: &OffscreenTarget,
    target: &OffscreenTarget,
) -> bool {
    [a, b, c, d] == [2., 0., 0., 2.]
        && source.width.is_multiple_of(2)
        && source.height.is_multiple_of(2)
        // Leave ample integer precision for adding the output texel.
        && [x, y]
            .into_iter()
            .all(|v| v.abs() < (1 << 22) as f32 && v % 2. == 0.)
        && matches!(
            source.format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        )
        && source.format == target.format
}

fn matrix_mode(quality: incular_painting::ImageSampling) -> u32 {
    use incular_painting::ImageSampling;
    match quality {
        ImageSampling::Linear | ImageSampling::LinearClamped | ImageSampling::LinearPrecise => 2,
        ImageSampling::Nearest => 4,
        ImageSampling::MatrixCubic => 8,
        ImageSampling::LinearMipmap if cfg!(incular_d3d11) => 2,
        ImageSampling::LinearMipmap => 6,
    }
}

#[cfg(not(incular_d3d11))]
fn matrix_mip_level([a, b, c, d, ..]: [f32; 6], width: u32, height: u32) -> f32 {
    // Largest singular value of the output-to-source linear map estimates
    // the major axis of one output pixel's footprint in source pixels.
    let ab = a.hypot(b);
    let cd = c.hypot(d);
    let dot = a * c + b * d;
    let major = (0.5 * (ab * ab + cd * cd + (ab * ab - cd * cd).hypot(2. * dot))).sqrt();
    if !major.is_finite() {
        return 0.;
    }
    // The reference raster mip selection sharpens by half a level.
    (major.max(1.).log2() - 0.5).clamp(0., width.max(height).ilog2() as f32)
}

/// One matrix-filter resample: the layer whose retained source it reads,
/// the source's generation and placement, and the output-texel to
/// source-texel map with its sampling policy.
#[derive(Clone, Copy)]
struct MatrixResample {
    layer: incular_painting::LayerId,
    generation: u64,
    scale: f32,
    sampling: Transform,
    quality: incular_painting::ImageSampling,
    source: CachedSource,
}

#[cfg(test)]
mod tests {
    use super::{
        InkClip, Offset, Rect, Size, Transform, aligned_translation_bounds, clip_rotated_quad,
    };
    use kurbo::Point;

    #[test]
    fn rounded_source_bounds_must_align_to_the_active_device_grid() {
        let rect = Rect::from_origin_size(Offset::new(0.5, 1.), Size::new(4., 6.));
        assert_eq!(
            aligned_translation_bounds(rect, Transform::IDENTITY, Offset::ZERO, 2.),
            Some(rect)
        );
        assert_eq!(
            aligned_translation_bounds(rect, Transform::IDENTITY, Offset::ZERO, 1.),
            None
        );
        assert_eq!(
            aligned_translation_bounds(rect, Transform::IDENTITY, Offset::new(0.5, 0.), 1.),
            Some(rect)
        );
        assert_eq!(
            aligned_translation_bounds(rect, Transform::rotation(0.25), Offset::ZERO, 2.),
            None
        );
    }

    #[test]
    fn clipped_rectangles_are_exact_but_a_partly_clipped_oval_is_not() {
        let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(8., 6.));
        let clip = Rect::from_origin_size(Offset::new(4., 3.), Size::new(6., 6.));
        let clipped = InkClip::Unbounded.intersection(clip);
        assert_eq!(clipped.ink(bounds, true), Some(bounds.intersection(clip)));
        assert_eq!(clipped.ink(bounds, false), None);
        let unrelated = Rect::from_origin_size(Offset::new(24., 0.), Size::new(6., 6.));
        assert_eq!(
            clipped.intersection(unrelated).ink(bounds, false),
            Some(None)
        );
    }

    #[test]
    fn clipping_a_centered_diamond_keeps_all_eight_vertices() {
        let diamond = [(-1., 3.), (3., -1.), (7., 3.), (3., 7.)].map(|(x, y)| Point::new(x, y));
        let scan = clip_rotated_quad(diamond, 6., 6.).unwrap();
        assert_eq!(scan.shape & 7, 0, "eight vertices use the zero count code");
        let expected = [
            (0., 4.),
            (0., 2.),
            (2., 0.),
            (4., 0.),
            (6., 2.),
            (6., 4.),
            (4., 6.),
            (2., 6.),
        ]
        .map(|(x, y)| Point::new(x, y));
        assert!(
            expected.iter().all(|p| scan.vertices.contains(p)),
            "{:?}",
            scan.vertices
        );
    }
}
