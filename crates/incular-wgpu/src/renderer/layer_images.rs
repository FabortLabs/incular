//! Rasterization and composition of immutable retained layer images.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use std::{
    ops::Deref,
    sync::{Arc, Weak},
};

use incular_painting::LayerImageScene;

use crate::pipelines::GpuCompositeInstance;

pub(super) struct RetainedLayerImage {
    scene: Weak<LayerImageScene>,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) revision: u64,
    pub(super) raster: RetainedRaster,
}

/// A normal capture retains its existing owned GPU handle. Uniform
/// recordings can share a tiny immutable raster without adding an Arc
/// allocation to the ordinary capture path.
#[allow(
    clippy::large_enum_variant,
    reason = "target-dependent handle sizes; ordinary captures already held an inline LayerGpuImage, keep that path allocation-free while shared uniform entries avoid full GPU textures"
)]
pub(super) enum RetainedRaster {
    Owned(LayerGpuImage),
    Shared(Arc<LayerGpuImage>),
}

impl Deref for RetainedRaster {
    type Target = LayerGpuImage;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(image) => image,
            Self::Shared(image) => image,
        }
    }
}

// Weak entries never keep textures alive beyond any recording that uses
// them. Uncommon colors beyond this bound get an unshared one-texel raster.
const MAX_SHARED_UNIFORM_RASTERS: usize = 64;
pub(super) type UniformLayerRasterCache =
    incular_core::fast_hash::FastHashMap<(Color, wgpu::TextureFormat), Weak<LayerGpuImage>>;

/// Prove exactly one opaque, pixel-aligned fill covers the full recording.
/// The recording's own identity placement wrapper is harmless; reject
/// nonidentity transforms, slots, clips, filters, additional draws and
/// all other target formats instead of inferring their pixels.
fn uniform_layer_color(
    scene: &LayerImageScene,
    format: wgpu::TextureFormat,
    limit: u32,
) -> Option<Color> {
    if !matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
    ) {
        return None;
    }
    let (width, height) = scene.physical_size();
    let scale = scene.pixel_ratio() as f32;
    if width == 0
        || height == 0
        || width > limit
        || height > limit
        || !scale.is_finite()
        || scale <= 0.
    {
        return None;
    }
    let logical = scene.logical_size();
    if f64::from(logical.width) * scene.pixel_ratio() != f64::from(width)
        || f64::from(logical.height) * scene.pixel_ratio() != f64::from(height)
        || logical.width * scale != width as f32
        || logical.height * scale != height as f32
    {
        return None;
    }
    let list = scene.display_list();
    if list.slot_table().is_some() {
        return None;
    }
    let draw = match list.commands() {
        [command] => command,
        [
            PaintCommand::PushTransform { transform },
            command,
            PaintCommand::PopTransform,
        ] if *transform == Transform::IDENTITY => command,
        _ => return None,
    };
    let draw = match draw {
        PaintCommand::Picture { picture } if picture.display_list().slot_table().is_none() => {
            let [draw] = picture.commands() else {
                return None;
            };
            draw
        }
        command => command,
    };
    let (rect, color) = match draw {
        PaintCommand::Rect { rect, color }
        | PaintCommand::CanvasRect { rect, color }
        | PaintCommand::HardEdgeRect { rect, color } => (*rect, *color),
        _ => return None,
    };
    (rect.origin == Offset::ZERO && rect.size == logical && color.alpha == 255).then_some(color)
}

impl RetainedLayerImage {
    pub(super) fn is_live(&self) -> bool {
        self.scene.strong_count() != 0
    }
}

fn identity(image: &Arc<LayerImageScene>) -> usize {
    // The cache holds a Weak, so this allocation cannot be reused until
    // the entry itself has been released.
    Arc::as_ptr(image) as usize
}

/// Integral raster boundaries for fragments whose pixel centers lie in the
/// original destination. Calculate their UVs from the continuous placement,
/// not the driver's quantized fractional quad vertices.
fn retained_image_axis(
    start: f64,
    extent: f64,
    target: u32,
    source_uv: f32,
) -> Option<(f64, f64, f32, f32)> {
    let end = start + extent;
    if !end.is_finite() || !start.is_finite() || extent == 0. || target == 0 {
        return None;
    }
    let edge = |v: f64| (v - 0.5).ceil().clamp(0., f64::from(target));
    let (low, high) = (edge(start.min(end)), edge(start.max(end)));
    if low >= high {
        return None;
    }
    let uv = |boundary| ((boundary - start) / extent * f64::from(source_uv)) as f32;
    Some((low, high, uv(low), uv(high)))
}

/// Root device grid of a regular frame or explicit capture. Slot-bearing
/// scenes pass None: their future placements are not fixed by these commands.
#[derive(Clone, Copy)]
pub(super) struct LayerImageVisibility {
    pub(super) transform: Transform,
    pub(super) scale: f32,
    pub(super) width: u32,
    pub(super) height: u32,
}

fn axis_aligned(transform: Transform) -> bool {
    let coefficients = transform.coefficients();
    coefficients.iter().all(|v| v.is_finite()) && coefficients[1] == 0. && coefficients[2] == 0.
}

/// Use the very same integral destination calculation as lowering; only
/// reject when no pixel center could be visible, including hard scissors.
fn invisible(
    destination: Rect,
    transform: Transform,
    clip: ClipState,
    target: LayerImageVisibility,
) -> bool {
    if clip == ClipState::Empty || destination.size.width <= 0. || destination.size.height <= 0. {
        return true;
    }
    let Some(scissor) = clip_device_region(clip, target.scale, target.width, target.height) else {
        return true;
    };
    let [sx, _, _, sy, tx, ty] = transform.coefficients();
    let scale = f64::from(target.scale);
    let Some((left, right, _, _)) = retained_image_axis(
        (tx + sx * f64::from(destination.origin.x)) * scale,
        sx * f64::from(destination.size.width) * scale,
        target.width,
        1.,
    ) else {
        return true;
    };
    let Some((top, bottom, _, _)) = retained_image_axis(
        (ty + sy * f64::from(destination.origin.y)) * scale,
        sy * f64::from(destination.size.height) * scale,
        target.height,
        1.,
    ) else {
        return true;
    };
    // Equality stays conservative at a shared fractional boundary.
    right < f64::from(scissor.x)
        || left > f64::from(scissor.right())
        || bottom < f64::from(scissor.y)
        || top > f64::from(scissor.bottom())
}

/// A deliberately small flat-command proof. Any uncertain transform,
/// effect, mask, slot, malformed stack or destination-reading command
/// reverts the whole prepass to the original eager order. We collect first
/// so a later unsupported command can never strand an earlier recording.
fn placements(
    commands: &[PaintCommand],
    target: LayerImageVisibility,
    rect_only: bool,
) -> Option<Vec<(&Arc<LayerImageScene>, bool)>> {
    if !axis_aligned(target.transform) || !target.scale.is_finite() || target.scale <= 0. {
        return None;
    }
    let mut transform = target.transform;
    let mut transforms = Vec::new();
    let mut clip = ClipState::Unbounded;
    let mut clips = Vec::new();
    let mut images = Vec::new();
    for command in incular_rendering::expand_pictures(commands) {
        match command {
            PaintCommand::PushTransform { transform: next } => {
                transforms.push(transform);
                transform = transform.then(*next);
                if !axis_aligned(transform) {
                    return None;
                }
            }
            PaintCommand::PopTransform => transform = transforms.pop()?,
            PaintCommand::PushClip { rect } => {
                clips.push(clip);
                clip = intersect_clip_with_rect(
                    clip,
                    ClipRect::hard(transform.try_transform_rect_bbox(*rect)?),
                );
            }
            PaintCommand::PopClip => clip = clips.pop()?,
            PaintCommand::LayerImage { image, destination } if !rect_only => {
                images.push((image, invisible(*destination, transform, clip, target)))
            }
            PaintCommand::Rect { rect, .. }
            | PaintCommand::CanvasRect { rect, .. }
            | PaintCommand::HardEdgeRect { rect, .. } => {
                if rect_only {
                    // Only defer modest, finite device geometry. A huge
                    // but finite input can overflow during GPU conversion;
                    // leave its validation to the original raster path.
                    let placed = transform.try_transform_rect_bbox(*rect)?;
                    if ![
                        placed.origin.x,
                        placed.origin.y,
                        placed.origin.x + placed.size.width,
                        placed.origin.y + placed.size.height,
                    ]
                    .into_iter()
                    .all(|v| (v * target.scale).abs() <= 1_048_576.)
                    {
                        return None;
                    }
                }
            }
            // Ordinary independent leaf paints do not change this grid or
            // the clip. Other commands (including effects) are conservative.
            PaintCommand::RRect { .. }
            | PaintCommand::Border { .. }
            | PaintCommand::GlyphRun { .. }
            | PaintCommand::ClearGlyphRun { .. }
            | PaintCommand::Image { .. }
            | PaintCommand::TintedAtlasSprite { .. }
            | PaintCommand::FillPath { .. }
            | PaintCommand::StrokePath { .. }
            | PaintCommand::HardEdgePath { .. }
                if !rect_only => {}
            PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
            _ => return None,
        }
    }
    (transforms.is_empty() && clips.is_empty()).then_some(images)
}

impl WgpuRenderer {
    /// Only defer recordings which are structurally simple and whose
    /// capture preconditions already hold. Invalid size/format/device
    /// and uncertain nested/effect recordings take the old submit path,
    /// preserving its existing error/validation behavior.
    fn can_defer_layer_image(&self, image: &LayerImageScene) -> bool {
        let (width, height) = image.physical_size();
        let limit = self.device.limits().max_texture_dimension_2d;
        let scale = image.pixel_ratio() as f32;
        width > 0
            && height > 0
            && width <= limit
            && height <= limit
            && scale.is_finite()
            && scale > 0.
            && !self.shared.inner.gpu.is_lost()
            && matches!(
                self.config.format,
                wgpu::TextureFormat::Rgba8Unorm
                    | wgpu::TextureFormat::Rgba8UnormSrgb
                    | wgpu::TextureFormat::Bgra8Unorm
                    | wgpu::TextureFormat::Bgra8UnormSrgb
            )
            && image.display_list().slot_table().is_none()
            // Captured picture recordings include balanced placement/clip
            // wrappers even when their only paint is a solid rectangle.
            && placements(image.display_list().commands(), LayerImageVisibility {
                transform: Transform::IDENTITY, scale, width,height,
            },true).is_some()
    }

    /// Retained layer-image texture allocations, not caller-owned explicit
    /// readbacks. Shared one-texel textures are charged exactly once.
    pub(super) fn retained_layer_image_usage(&self) -> (u64, u64) {
        let shared = self
            .uniform_layer_images
            .values()
            .filter(|image| image.strong_count() != 0)
            .count() as u64;
        self.retained_layer_images
            .values()
            .filter_map(|entry| match &entry.raster {
                RetainedRaster::Owned(image) => Some(image.target.bytes() as u64),
                RetainedRaster::Shared(_) => None,
            })
            .fold((shared, shared * 4), |(count, bytes), size| {
                (count + 1, bytes + size)
            })
    }

    fn uniform_retained_raster(&mut self, scene: &LayerImageScene) -> Option<RetainedRaster> {
        if self.shared.inner.gpu.is_lost() {
            return None;
        }
        let format = self.config.format;
        let color =
            uniform_layer_color(scene, format, self.device.limits().max_texture_dimension_2d)?;
        let key = (color, format);
        if let Some(image) = self.uniform_layer_images.get(&key).and_then(Weak::upgrade) {
            return Some(RetainedRaster::Shared(image));
        }
        self.uniform_layer_images
            .retain(|_, image| image.strong_count() != 0);
        let target = self.create_offscreen_target(1, 1, "incular uniform retained image texel");
        // The normal rectangular pipeline renders opaque encoded UNORM8
        // components exactly. Identical stored bytes and the same composite
        // sampler preserve native UNORM expansion, alpha and edge behavior.
        let mut pixel = [color.red, color.green, color.blue, 255];
        if format == wgpu::TextureFormat::Bgra8Unorm {
            pixel.swap(0, 2);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &target._color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixel,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let image = self.owned_layer_image(target);
        if self.uniform_layer_images.len() >= MAX_SHARED_UNIFORM_RASTERS {
            return Some(RetainedRaster::Owned(image));
        }
        let image = Arc::new(image);
        self.uniform_layer_images
            .insert(key, Arc::downgrade(&image));
        Some(RetainedRaster::Shared(image))
    }

    pub(super) fn prepare_retained_layer_images(
        &mut self,
        commands: &[PaintCommand],
        visibility: Option<LayerImageVisibility>,
    ) -> Result<(), RendererError> {
        // Prepare before lowering the enclosing pass so the nested capture
        // cannot discard any glyph-page pins of that pass. Do not mark a
        // skipped placement as prepared: a later visible occurrence of
        // the same immutable recording must still rasterize in this frame.
        if let Some(images) = visibility.and_then(|grid| placements(commands, grid, false)) {
            for (image, hidden) in images {
                if hidden
                    && (self.has_retained_layer_image(identity(image))
                        || self.can_defer_layer_image(image))
                {
                    continue;
                }
                self.prepare_retained_layer_image(image)?;
            }
        } else {
            for command in incular_rendering::expand_pictures(commands) {
                if let PaintCommand::LayerImage { image, .. } = command {
                    self.prepare_retained_layer_image(image)?;
                }
            }
        }
        Ok(())
    }

    fn has_retained_layer_image(&self, key: usize) -> bool {
        self.retained_layer_images
            .get(&key)
            .is_some_and(|entry| entry.raster.target.format == self.config.format)
    }

    fn prepare_retained_layer_image(
        &mut self,
        image: &Arc<LayerImageScene>,
    ) -> Result<(), RendererError> {
        let key = identity(image);
        if self.has_retained_layer_image(key) {
            return Ok(());
        }
        let raster = if let Some(uniform) = self.uniform_retained_raster(image) {
            uniform
        } else {
            let outer = std::mem::replace(&mut self.preparing_nested, true);
            let result = self.submit_layer_image(image);
            self.preparing_nested = outer;
            RetainedRaster::Owned(result.map_err(RendererError::RetainedLayerImage)?)
        };
        let bind_group =
            self.create_composite_bind_group(&raster.target, "incular retained layer image");
        self.retained_layer_images.insert(
            key,
            RetainedLayerImage {
                scene: Arc::downgrade(image),
                bind_group,
                revision: next_texture_revision(),
                raster,
            },
        );
        Ok(())
    }

    pub(super) fn lower_retained_layer_image(
        &self,
        image: &Arc<LayerImageScene>,
        destination: Rect,
        transform: Transform,
        scale: f32,
        clip: ClipState,
    ) -> Option<DrawBatch> {
        if clip == ClipState::Empty || destination.size.width <= 0. || destination.size.height <= 0.
        {
            return None;
        }
        let key = identity(image);
        self.retained_layer_images.get(&key)?;
        // Sampling a uniform texel still uses the original logical/physical
        // source geometry; only its storage shrank.
        let (width, height) = image.physical_size();

        let source_uv = |logical: f32, pixels: u32| {
            (f64::from(logical) * image.pixel_ratio() / f64::from(pixels)).min(1.) as f32
        };
        let u = source_uv(image.logical_size().width, width);
        let v = source_uv(image.logical_size().height, height);
        let [sx, ky, kx, sy, tx, ty] = transform.coefficients();
        let instance = if ky == 0. && kx == 0. {
            let scale = f64::from(scale);
            let pixel_x = (tx + sx * f64::from(destination.origin.x)) * scale;
            let pixel_y = (ty + sy * f64::from(destination.origin.y)) * scale;
            let (left, right, u0, u1) = retained_image_axis(
                pixel_x,
                sx * f64::from(destination.size.width) * scale,
                self.target_width,
                u,
            )?;
            let (top, bottom, v0, v1) = retained_image_axis(
                pixel_y,
                sy * f64::from(destination.size.height) * scale,
                self.target_height,
                v,
            )?;
            let ndc_x = 2. / f64::from(self.target_width);
            let ndc_y = 2. / f64::from(self.target_height);
            GpuCompositeInstance {
                slot: 0,
                rect: [
                    (left * ndc_x - 1.) as f32,
                    (1. - top * ndc_y) as f32,
                    ((right - left) * ndc_x) as f32,
                    (-(bottom - top) * ndc_y) as f32,
                ],
                uv: [u0, v0, u1, v1],
                alpha: self.content_opacity,
                color: [0.; 4],
                options: [0.; 4],
                clip_rect: [0.; 4],
                clip_radii: [0.; 4],
            }
        } else {
            let place = transform
                .then(Transform::translation(destination.origin))
                .then(Transform::scale_non_uniform(
                    destination.size.width * scale / width as f32,
                    destination.size.height * scale / height as f32,
                ));
            let mut instance = projective_composite_instance(
                Placed::new(Offset::ZERO, width, height),
                Placed::new(Offset::ZERO, self.target_width, self.target_height),
                scale,
                incular_core::Matrix4::from_affine(place),
                false,
            )?;
            instance.alpha = self.content_opacity;
            instance.uv = [0., 0., u, v];
            instance
        };
        Some(DrawBatch::RetainedLayerImage {
            clip,
            key: RasterKey::Layer(key),
            instance,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/uniform_layer_images.rs"]
mod tests;
