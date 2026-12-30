use super::prelude::*;
use super::resources::SharedGpuImage;
use super::*;
pub(crate) use crate::bind_layouts::{BindingKind, Layout, ResourceSet, SLOT_TABLE_BINDING};
#[cfg(not(incular_d3d11))]
use crate::built_in_shaders::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
#[cfg(incular_d3d11)]
use crate::d3d11::shaders::*;

// Only positive integral *target texture* dimensions enter this encoding.
// Unlike positions, UVs and baseline offsets these never carry fractions.
// A bias of one includes 65536. Uint16x2 fetch preserves both lanes even on
// WebGL2, without routing arbitrary bit patterns through a floating input.
pub(crate) fn target_extent(width: f32, height: f32) -> [u16; 2] {
    [width, height].map(|v| {
        debug_assert!((1.0..=65536.).contains(&v) && v.fract() == 0.);
        (v - 1.) as u16
    })
}
// The slot and following flags form one Uint16x2 vertex attribute. No
// assumptions about native byte order or the precision of a float slot.
const _: () = assert!(SLOT_TABLE_SLOTS <= 65536);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuInstance {
    pub(crate) rect: [f32; 4],
    /// sRGB channels as recorded; the vertex fetch normalizes them.
    pub(crate) color: [u8; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuGlyphInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) affine: [f32; 4],
    pub(crate) translation: [f32; 2],
    pub(crate) extent: [u16; 2],
    pub(crate) baseline: f32,
    pub(crate) uv: [f32; 4],
    /// sRGB channels as recorded; the vertex fetch normalizes them.
    pub(crate) color: [u8; 4],
    /// Slot of the scene's slot table that moves or fades this draw;
    /// zero outside every slot.
    pub(crate) slot: u16,
    /// Whether baseline snapping applies.
    pub(crate) flags: u16,
}
/// Snapped glyphs already occupy device pixels. The affine is identity,
/// the translation zero and the snap flag one. Keep the baseline in full
/// precision: a moving slot rounds it again at its new vertical position.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuSnappedGlyph {
    rect: [f32; 4],
    extent: [u16; 2],
    baseline: f32,
    uv: [f32; 4],
    color: [u8; 4],
    slot: u16,
    flags: u16,
}

// indirect_glyphs.wgsl reads these fields as scalar words before
// compacting whole records unchanged for the normal vertex fetch.
const _: () = assert!(
    std::mem::offset_of!(GpuSnappedGlyph, rect) == 0
        && std::mem::offset_of!(GpuSnappedGlyph, baseline) == 5 * size_of::<u32>()
);

impl From<&GpuGlyphInstance> for GpuSnappedGlyph {
    fn from(glyph: &GpuGlyphInstance) -> Self {
        debug_assert_eq!(glyph.affine, [1., 0., 0., 1.]);
        debug_assert_eq!(glyph.translation, [0.; 2]);
        debug_assert_eq!(glyph.flags & !AFFINE_FLAG, 1);
        Self {
            rect: glyph.rect,
            extent: glyph.extent,
            baseline: glyph.baseline,
            flags: glyph.flags,
            uv: glyph.uv,
            color: glyph.color,
            slot: glyph.slot,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuImageInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) affine: [f32; 4],
    pub(crate) translation: [f32; 4],
    pub(crate) extent: [u16; 2],
    /// One minus local opacity; the slot applies its fade separately.
    pub(crate) fade: f32,
    pub(crate) uv: [f32; 4],
    /// Slot of the scene's slot table that moves or fades this draw;
    /// zero outside every slot.
    pub(crate) slot: u16,
    /// Source clamp (bit 0) and edge antialiasing (bit 1).
    pub(crate) flags: u16,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuRRectInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) affine: [f32; 4],
    pub(crate) translation: [f32; 2],
    pub(crate) extent: [u16; 2],
    /// Radii in physical pixels, TL/TR/BR/BL.
    pub(crate) radii: [f32; 4],
    /// Solid fill as recorded sRGB bytes, normalized by the same UNORM
    /// fetch as the rectangle pipeline. Gradients ignore it.
    pub(crate) color: [u8; 4],
    /// Gradient start/end in physical pixels, or radial center/radius.
    pub(crate) gradient: [f32; 4],
    /// x=kind (0 solid, 1 linear, 2 radial, 3 full sweep, 4 focal radial, 5 sweep sector),
    /// y=inside border width.
    pub(crate) options: [f32; 4],
    /// x=tile mode; yzw=focal center/radius or yz=sweep inverse rotation basis.
    pub(crate) gradient_ext: [f32; 4],
    /// Slot of the scene's slot table that moves or fades this draw;
    /// zero outside every slot.
    pub(crate) slot: u16,
    pub(crate) flags: u16,
}
/// A solid-filled rounded rectangle as the GPU reads it: a
/// [`GpuRRectInstance`] without the gradient lanes, which a solid fill never
/// reads. 80 instead of 116 bytes per instance; solid batches, the common
/// case, upload this form and draw through the `vs_solid` entry points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuSolidRRectInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) affine: [f32; 4],
    pub(crate) translation: [f32; 2],
    pub(crate) extent: [u16; 2],
    pub(crate) radii: [f32; 4],
    pub(crate) color: [u8; 4],
    pub(crate) options: [f32; 3],
    pub(crate) slot: u16,
    pub(crate) flags: u16,
}
// Slot bit 16 is a CPU ordering and culling barrier, not a GPU index.
// Retain it in the unused high flag bit so every u16 index remains usable.
// Shaders mask the bit before interpreting the remaining paint flags.
const AFFINE_FLAG: u16 = 1 << 15;

macro_rules! packed_slot {
    ($ty:ty) => {
        impl $ty {
            pub(crate) fn set_slot(&mut self, slot: u32) {
                self.slot = slot as u16;
                self.flags &= !AFFINE_FLAG;
                if slot & crate::render_plan::AFFINE_SLOT != 0 {
                    self.flags |= AFFINE_FLAG;
                }
            }

            pub(crate) fn draw_slot(&self) -> u32 {
                u32::from(self.slot) | (u32::from(self.flags & AFFINE_FLAG) << 1)
            }
        }
    };
}

packed_slot!(GpuImageInstance);
packed_slot!(GpuGlyphInstance);
packed_slot!(GpuRRectInstance);

impl GpuRRectInstance {
    // Low byte is the device coordinate mode; high byte is hard coverage.
    pub(crate) fn set_mode(&mut self, mode: u8) {
        self.flags = self.flags & 0xff00 | u16::from(mode);
    }
    pub(crate) fn set_coverage(&mut self, coverage: u8) {
        self.flags = self.flags & (255 | AFFINE_FLAG) | (u16::from(coverage) << 8);
    }
}
impl From<&GpuRRectInstance> for GpuSolidRRectInstance {
    fn from(instance: &GpuRRectInstance) -> Self {
        debug_assert_eq!(instance.options[0], 0., "solid rounded rectangle");
        Self {
            rect: instance.rect,
            affine: instance.affine,
            translation: instance.translation,
            extent: instance.extent,
            flags: instance.flags,
            radii: instance.radii,
            color: instance.color,
            options: [
                instance.options[1],
                instance.options[2],
                instance.options[3],
            ],
            slot: instance.slot,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuPathInstance {
    /// Physical-space affine linear matrix `[a, b, c, d]`.
    pub(crate) affine: [f32; 4],
    /// Physical-space translation `[e, f]`; `zw` hold homogeneous W coefficients for a projected stroke.
    pub(crate) translation: [f32; 4],
    pub(crate) extent: [u16; 2],
    /// Hard-edge mode and sweep scale, or continuous projective / scan data.
    /// z is a fractional neighbor terminal row for compound scans or Canvas paint alpha.
    pub(crate) edge: [f32; 3],
    /// Straight RGBA or the second inline stop on Canvas meshes.
    pub(crate) color: [u8; 4],
    pub(crate) gradient: [f32; 4],
    pub(crate) options: [f32; 4],
    /// x=tile mode; yzw=focal center/radius or yz=sweep inverse rotation basis.
    pub(crate) gradient_ext: [f32; 4],
    /// Slot of the scene's slot table that moves or fades this draw;
    /// zero outside every slot.
    pub(crate) slot: u32,
}
impl GpuPathInstance {
    pub(crate) fn hard_edges(mut self, snap_device_coordinates: bool) -> Self {
        debug_assert!(self.options[1] >= 0.);
        self.edge[0] = if snap_device_coordinates { 2. } else { 1. };
        self
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuCompositeInstance {
    pub(crate) rect: [f32; 4],
    pub(crate) uv: [f32; 4],
    pub(crate) alpha: f32,
    /// Straight shadow color; the shader converts it to premultiplied output
    /// using the sampled blurred alpha. Zero means ordinary offscreen draw.
    pub(crate) color: [f32; 4],
    pub(crate) options: [f32; 4],
    /// Optional rounded clip in framebuffer pixels (x, y, width, height).
    pub(crate) clip_rect: [f32; 4],
    /// Negative mode has no local rounded clip; xyz carry the second homogeneous column instead.
    pub(crate) clip_radii: [f32; 4],
    /// Slot of the scene's slot table that moves or fades this draw;
    /// zero outside every slot.
    pub(crate) slot: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuSoftClip {
    /// Bounds, or center plus conservative dimensions for an affine ellipse.
    pub(crate) rect: [f32; 4],
    /// Corner radii, or inverse unit-ellipse matrix for an affine ellipse.
    pub(crate) radii: [f32; 4],
    /// Parent index and shape tag (0 rounded, 1 ellipse, 2 rect,
    /// 3 affine ellipse, 4 convex half-planes, 5 elliptical rounded rect,
    /// 6 scan-converted convex path, 7 simple polygon, 8 rectangle pair,
    /// 9 fixed straight scan, 10â€“12 rectangle holes, 13 fixed oval scan).
    pub(crate) link: [u32; 4],
}

/// Clip nodes per row of the clip table texture. Each node is three
/// `Rgba32Uint` texels, so a row is 768 texels wide: within the 2048-texel
/// minimum that WebGL2 adapters guarantee. Must match `soft_clip.wgsl`.
#[cfg(not(incular_d3d11))]
const SOFT_CLIPS_PER_ROW: usize = 256;
#[cfg(not(incular_d3d11))]
const SOFT_CLIP_TEXELS: usize = size_of::<GpuSoftClip>() / 16;

/// Per-draw bindings for the clip table and its index uniforms. The table is
/// a `Rgba32Uint` texture rather than a storage buffer because WebGL2 has no
/// fragment storage buffers; `textureLoad` returns the exact bits.
#[cfg(not(incular_d3d11))]
#[derive(Clone)]
pub(crate) struct SoftClipBindings {
    pub(crate) group: wgpu::BindGroup,
    pub(crate) stride: u32,
}

/// The renderer's persistent clip table. Every pass is submitted right
/// after it is encoded, so queue writes land in order and the table can be
/// updated in place: only nodes that differ from what the texture already
/// holds are written, and the texture and bind group are reallocated only
/// when a frame needs more nodes than ever before.
#[cfg(not(incular_d3d11))]
pub(crate) struct SoftClipTable {
    pub(crate) bindings: SoftClipBindings,
    texture: wgpu::Texture,
    /// The renderer's slot table, bound alongside the clips.
    slots: wgpu::Buffer,
    page: wgpu::Texture,
    /// Nodes the texture holds, including the empty stack at index zero.
    capacity: usize,
    /// Nodes `1..` as last written to the texture.
    uploaded: Vec<GpuSoftClip>,
}

#[cfg(not(incular_d3d11))]
impl SoftClipTable {
    /// An all-zero table. Node zero, the empty stack, is all zeros, so a new
    /// texture needs no upload until a clip is pushed.
    pub(crate) fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        capacity: usize,
        slots: &wgpu::Buffer,
        page: &wgpu::Texture,
    ) -> Self {
        let row = capacity.min(SOFT_CLIPS_PER_ROW);
        let rows = capacity.div_ceil(SOFT_CLIPS_PER_ROW);
        let capacity = row * rows;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("incular rounded clip stack"),
            size: wgpu::Extent3d {
                width: (row * SOFT_CLIP_TEXELS) as u32,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bindings = SoftClipBindings::create(device, layout, &texture, capacity, slots, page);
        Self {
            bindings,
            texture,
            slots: slots.clone(),
            page: page.clone(),
            capacity,
            uploaded: Vec::new(),
        }
    }

    /// Room for `nodes` plus the empty stack, rounded up so a stack that
    /// grows by a few clips per frame does not reallocate every frame.
    pub(crate) fn capacity_for(nodes: usize) -> usize {
        (nodes + 1).next_power_of_two().max(SOFT_CLIPS_PER_ROW)
    }

    /// Makes the texture hold `nodes` at indices `1..`, writing only the
    /// nodes that changed. Returns whether the table had to be reallocated.
    pub(crate) fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        nodes: &[GpuSoftClip],
        uploaded_bytes: &mut u64,
    ) -> bool {
        let grown = nodes.len() + 1 > self.capacity;
        if grown {
            let slots = self.slots.clone();
            *self = Self::new(
                device,
                layout,
                Self::capacity_for(nodes.len()),
                &slots,
                &self.page,
            );
        }
        let unchanged = self
            .uploaded
            .iter()
            .zip(nodes)
            .take_while(|(held, node)| bytemuck::bytes_of(*held) == bytemuck::bytes_of(*node))
            .count();
        let mut first = unchanged;
        while first < nodes.len() {
            // Node `n` lives at table index `n + 1`; write one row segment.
            let index = first + 1;
            let row_end = (index / SOFT_CLIPS_PER_ROW + 1) * SOFT_CLIPS_PER_ROW;
            let last = nodes.len().min(row_end - 1);
            let bytes = bytemuck::cast_slice(&nodes[first..last]);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: (index % SOFT_CLIPS_PER_ROW * SOFT_CLIP_TEXELS) as u32,
                        y: (index / SOFT_CLIPS_PER_ROW) as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes.len() as u32),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: ((last - first) * SOFT_CLIP_TEXELS) as u32,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            *uploaded_bytes += bytes.len() as u64;
            first = last;
        }
        self.uploaded.truncate(unchanged);
        self.uploaded.extend_from_slice(&nodes[unchanged..]);
        grown
    }
}

#[cfg(not(incular_d3d11))]
impl SoftClipBindings {
    fn create(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        texture: &wgpu::Texture,
        count: usize,
        slots: &wgpu::Buffer,
        page: &wgpu::Texture,
    ) -> Self {
        let stride = device.limits().min_uniform_buffer_offset_alignment.max(16);
        let masks = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut indices = vec![0; count * stride as usize];
        for (index, block) in indices.chunks_exact_mut(stride as usize).enumerate() {
            block[..4].copy_from_slice(&(index as u32).to_le_bytes());
        }
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("incular rounded clip indices"),
            contents: &indices,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("incular rounded clip state"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&masks),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &indices,
                        offset: 0,
                        size: wgpu::BufferSize::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(
                        &page.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: SLOT_TABLE_BINDING,
                    resource: slots.as_entire_binding(),
                },
            ],
        });
        Self { group, stride }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuBlurParams {
    /// Source coordinate of the first output pixel, in input physical pixels.
    pub(crate) source_origin: [f32; 2],
    /// Input source dimensions in physical pixels.
    pub(crate) source_size: [f32; 2],
    /// Output dimensions in physical pixels.
    pub(crate) output_size: [f32; 2],
    /// For direct blur this is a unit axis; for resampling it is the input
    /// pixels traversed by one output pixel.
    pub(crate) direction: [f32; 2],
    pub(crate) radius: u32,
    pub(crate) mode: u32,
    /// 0 samples transparent outside the source; 1, 2 and 3 select the
    /// clamp, repeated and mirrored hardware samplers.
    pub(crate) sampling_mode: u32,
    pub(crate) _padding: u32,
    pub(crate) weights: [f32; BLUR_WEIGHT_SLOTS],
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuColorMatrixParams {
    pub(crate) matrix: [f32; 20],
    /// Stage code, blend mode, shader-specific opacity bits, and a
    /// shader-specific mask.
    pub(crate) stage: [u32; 4],
    /// The premultiplied blend source of a blend stage.
    pub(crate) color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuImageColorParams {
    /// For image draws, stage.w encodes the atlas blend mode plus one.
    pub(crate) paint: GpuColorMatrixParams,
    /// The premultiplied destination of a sprite's pre-paint color blend.
    pub(crate) atlas_color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BlurKernelKey {
    pub(crate) profile: BlurProfile,
    /// Quantized Gaussian sigma bits or the integer coverage-mask window.
    pub(crate) strength: u32,
    pub(crate) downsample_factor: u32,
    pub(crate) radius: Option<u32>,
}
#[derive(Clone, Debug)]
pub(crate) struct BlurKernel {
    /// Bilinear tap pairs after the centre weight.
    pub(crate) pairs: u32,
    pub(crate) weights: [f32; BLUR_WEIGHT_SLOTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PathMeshKind {
    Fill(FillRule),
    /// A finer outline for fills drawn above two device pixels per path unit.
    DetailedFill(FillRule),
    HardEdgeRect,
    VertexList,
    Stroke {
        width: u32,
        cap: LineCap,
        join: LineJoin,
        miter_limit: u32,
        // Linear local-to-device transform for one-pixel hairlines.
        // Translation cannot change the stroke mesh.
        device_linear: Option<[u64; 4]>,
        extend_concave_fringe: bool,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PathMeshKey {
    pub(crate) path: PathId,
    pub(crate) kind: PathMeshKind,
}
/// A renderer-built shape at the origin: its kind and the bit patterns of
/// its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ShapePathKey {
    pub(crate) oval: bool,
    pub(crate) width: u32,
    pub(crate) height: u32,
}
pub(crate) struct RetainedShapePath {
    pub(crate) path: std::sync::Arc<Path>,
    pub(crate) last_used_frame: u64,
}
#[derive(Clone)]
pub(crate) struct GpuGradient {
    pub(crate) _texture: wgpu::Texture,
    pub(crate) bind_group: wgpu::BindGroup,
}

pub(crate) struct GpuAtlasPage {
    pub(crate) _texture: wgpu::Texture,
    pub(crate) bind_group: wgpu::BindGroup,
}
pub(crate) struct GpuImageMips {
    pub(crate) view: wgpu::TextureView,
    pub(crate) bytes: u64,
    #[cfg(not(incular_d3d11))]
    pub(crate) shared: std::sync::atomic::AtomicBool,
}

impl GpuImageMips {
    #[cfg(not(incular_d3d11))]
    pub(crate) fn mark_shared(&self) {
        self.shared
            .store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn local_bytes(&self) -> u64 {
        #[cfg(not(incular_d3d11))]
        if self.shared.load(std::sync::atomic::Ordering::Acquire) {
            return 0;
        }
        self.bytes
    }
}
pub(crate) struct GpuImage {
    pub(crate) resource: Arc<SharedGpuImage>,
    pub(crate) mips: Option<Arc<GpuImageMips>>,
    pub(crate) bind_groups: FastHashMap<ImageSampling, wgpu::BindGroup>,
}
/// Resources that are immutable for a target format and can therefore be
/// cloned by every surface using that format. A clone is another handle to the
/// same `wgpu` object, not a duplicate GPU allocation.
#[derive(Clone)]
pub(crate) struct SharedPipelineResources {
    pub(crate) rectangle_pipeline: DeferredPipeline,
    pub(crate) text_pipeline: DeferredPipeline,
    pub(crate) clear_text_pipeline: DeferredPipeline,
    pub(crate) snapped_text_pipeline: DeferredPipeline,
    pub(crate) snapped_clear_text_pipeline: DeferredPipeline,
    pub(crate) table_pipeline: Option<crate::image_tables::TablePipeline>,
    pub(crate) image_pipeline: DeferredPipeline,
    pub(crate) filtered_image_pipeline: DeferredPipeline,
    pub(crate) yuv_image_pipeline: DeferredPipeline,
    pub(crate) rounded_rect_pipeline: DeferredPipeline,
    pub(crate) square_rect_pipeline: DeferredPipeline,
    pub(crate) solid_rounded_rect_pipeline: DeferredPipeline,
    pub(crate) solid_square_rect_pipeline: DeferredPipeline,
    pub(crate) path_pipeline: DeferredPipeline,
    pub(crate) vertex_mesh_pipeline: DeferredPipeline,
    pub(crate) filtered_path_pipeline: DeferredPipeline,
    pub(crate) erase_path_pipeline: DeferredPipeline,
    pub(crate) src_in_rgb_path_pipeline: DeferredPipeline,
    pub(crate) erase_alpha_path_pipeline: DeferredPipeline,
    pub(crate) dst_atop_rgb_path_pipeline: DeferredPipeline,
    pub(crate) add_alpha_path_pipeline: DeferredPipeline,
    pub(crate) src_out_rgb_path_pipeline: DeferredPipeline,
    pub(crate) src_out_alpha_path_pipeline: DeferredPipeline,
    pub(crate) covered_path_blend_pipelines: [DeferredPipeline; COVERED_PATH_BLEND_MODES.len()],
    pub(crate) convex_path_pipeline: DeferredPipeline,
    pub(crate) composite_pipeline: DeferredPipeline,
    pub(crate) straight_alpha_present_pipeline: DeferredPipeline,
    pub(crate) fixed_blend_pipelines: Vec<DeferredPipeline>,
    pub(crate) blur_pipeline: DeferredPipeline,
    pub(crate) resample_pipeline: DeferredPipeline,
    pub(crate) alpha_blur_pipeline: DeferredPipeline,
    pub(crate) alpha_resample_pipeline: DeferredPipeline,
    pub(crate) color_matrix_pipeline: DeferredPipeline,
    pub(crate) blend_pipeline: DeferredPipeline,
    pub(crate) stencil_rrect_increment_pipeline: DeferredPipeline,
    pub(crate) stencil_rrect_decrement_pipeline: DeferredPipeline,
    pub(crate) stencil_path_increment_pipeline: DeferredPipeline,
    pub(crate) stencil_path_decrement_pipeline: DeferredPipeline,
    pub(crate) mesh: wgpu::Buffer,
    pub(crate) gradient_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) gradient_sampler: wgpu::Sampler,
    pub(crate) solid_gradient: GpuGradient,
    #[cfg(not(incular_d3d11))]
    pub(crate) opacity_ramp: GpuGradient,
    pub(crate) atlas_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) atlas_sampler: wgpu::Sampler,
    pub(crate) image_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) image_samplers: FastHashMap<ImageSampling, wgpu::Sampler>,
    pub(crate) composite_bind_group_layout: wgpu::BindGroupLayout,
    #[cfg(not(incular_d3d11))]
    pub(crate) soft_clip_layout: wgpu::BindGroupLayout,
    pub(crate) composite_sampler: wgpu::Sampler,
    pub(crate) blur_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) blur_sampler: wgpu::Sampler,
    pub(crate) matrix_mip_sampler: wgpu::Sampler,
    pub(crate) tiled_blur_samplers: [wgpu::Sampler; 2],
    pub(crate) color_matrix_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) color_matrix_sampler: wgpu::Sampler,
    pub(crate) blend_bind_group_layout: wgpu::BindGroupLayout,
    pub(crate) blend_sampler: wgpu::Sampler,
}
impl SharedPipelineResources {
    /// Start common draws while a native window opens. A headless capture
    /// may exit before background shader compilation finishes, so it
    /// compiles only the pipelines it draws or explicitly warms.
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pub(crate) fn warm_window_pipelines(&self) {
        crate::deferred_pipeline::warm(&[
            &self.rectangle_pipeline,
            &self.snapped_text_pipeline,
            &self.image_pipeline,
            &self.solid_square_rect_pipeline,
            &self.solid_rounded_rect_pipeline,
            &self.path_pipeline,
            &self.convex_path_pipeline,
            &self.composite_pipeline,
        ]);
    }

    pub(crate) fn created_count(&self) -> usize {
        [
            &self.rectangle_pipeline,
            &self.text_pipeline,
            &self.clear_text_pipeline,
            &self.snapped_text_pipeline,
            &self.snapped_clear_text_pipeline,
            &self.image_pipeline,
            &self.filtered_image_pipeline,
            &self.yuv_image_pipeline,
            &self.rounded_rect_pipeline,
            &self.square_rect_pipeline,
            &self.solid_rounded_rect_pipeline,
            &self.solid_square_rect_pipeline,
            &self.path_pipeline,
            &self.vertex_mesh_pipeline,
            &self.filtered_path_pipeline,
            &self.erase_path_pipeline,
            &self.src_in_rgb_path_pipeline,
            &self.erase_alpha_path_pipeline,
            &self.dst_atop_rgb_path_pipeline,
            &self.add_alpha_path_pipeline,
            &self.src_out_rgb_path_pipeline,
            &self.src_out_alpha_path_pipeline,
            &self.convex_path_pipeline,
            &self.composite_pipeline,
            &self.straight_alpha_present_pipeline,
            &self.blur_pipeline,
            &self.resample_pipeline,
            &self.alpha_blur_pipeline,
            &self.alpha_resample_pipeline,
            &self.color_matrix_pipeline,
            &self.blend_pipeline,
            &self.stencil_rrect_increment_pipeline,
            &self.stencil_rrect_decrement_pipeline,
            &self.stencil_path_increment_pipeline,
            &self.stencil_path_decrement_pipeline,
        ]
        .into_iter()
        .chain(self.table_pipeline.iter().map(|t| &t.pipeline))
        .chain(self.fixed_blend_pipelines.iter())
        .chain(self.covered_path_blend_pipelines.iter())
        .filter(|pipeline| pipeline.is_created())
        .count()
    }
}
/// Direction of a clip mask's stencil write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ClipStencilDirection {
    Increment,
    Decrement,
}
impl From<ClipStencilDirection> for wgpu::StencilOperation {
    fn from(direction: ClipStencilDirection) -> Self {
        match direction {
            ClipStencilDirection::Increment => Self::IncrementClamp,
            ClipStencilDirection::Decrement => Self::DecrementClamp,
        }
    }
}

// Plus also adds the covered source after a Src mask pass.
pub(crate) const COVERED_PATH_BLEND_MODES: [BlendMode; 6] = [
    BlendMode::DstOver,
    BlendMode::SrcAtop,
    BlendMode::Xor,
    BlendMode::Plus,
    BlendMode::Screen,
    BlendMode::Modulate,
];

/// Identifies exactly one production render pipeline class. This enum is the
/// registry of deferred descriptors the renderer retains per target format.
/// Each entry in [`pipeline_contracts`] supplies the complete GPU state used
/// when that pipeline first renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PipelineClass {
    Rectangle,
    Text,
    ClearText,
    SnappedText,
    SnappedClearText,
    Image,
    FilteredImage,
    /// Images from the planes of a YUV frame, with or without a filter.
    YuvImage,
    RoundedRect,
    /// Rounded-rectangle instances without corner radii: the same streams
    /// and bindings through a fragment stage with no rounded distance field.
    SquareRect,
    /// [`Self::RoundedRect`] and [`Self::SquareRect`] over compact solid
    /// instances.
    SolidRoundedRect,
    SolidSquareRect,
    /// Retained tessellated geometry: Kurbo paths filled/stroked through Lyon.
    Path,
    FilteredPath,
    ErasePath,
    SrcInRgbPath,
    EraseAlphaPath,
    DstAtopRgbPath,
    AddAlphaPath,
    SrcOutRgbPath,
    SrcOutAlphaPath,
    CoveredPathBlend(BlendMode),
    /// Analytic device-pixel coverage of a small solid convex polygon.
    ConvexPath,
    VertexMesh,
    /// Offscreen group composite (opacity, drop shadows).
    Composite,
    /// Premultiplied retained scene -> straight-alpha native presentation.
    StraightAlphaPresent,
    /// Fixed-function Porter-Duff blending over offscreen groups.
    FixedBlend(BlendMode),
    /// Direct separable Gaussian blur pass.
    Blur,
    /// Multi-scale blur resampling pass (downsample/upsample).
    Resample,
    /// [`Self::Blur`] into a single-channel coverage target: drop-shadow
    /// blurs keep only alpha, in the red channel.
    AlphaBlur,
    /// [`Self::Resample`] into a single-channel coverage target.
    AlphaResample,
    /// Color-matrix filter pass.
    ColorMatrix,
    /// Shader-based artistic blend modes reading source and destination.
    DestinationBlend,
    RoundedClipMask(ClipStencilDirection),
    PathClipMask(ClipStencilDirection),
}

/// The format of drop-shadow coverage targets: one byte per texel, the
/// blurred alpha in the red channel.
pub(crate) const COVERAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// `GpuBlurParams::sampling_mode` bit of an effect pass that reads a colour
/// source into a [`COVERAGE_FORMAT`] target: the shader writes the alpha it
/// computed into every channel, so the target's red channel keeps it.
pub(crate) const COVERAGE_OUTPUT: u32 = 256;

impl PipelineClass {
    /// The color target this class renders into, given the window format.
    pub(crate) fn target_format(self, window: wgpu::TextureFormat) -> wgpu::TextureFormat {
        match self {
            Self::AlphaBlur | Self::AlphaResample => COVERAGE_FORMAT,
            _ => window,
        }
    }
}

/// Which vertex/instance streams feed the vertex stage. Every pipeline binds
/// the unit quad at slot zero; the variant names the additional
/// instance-stream family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VertexStreams {
    EffectQuad,
    RectInstances,
    GlyphInstances,
    SnappedGlyphInstances,
    ImageInstances,
    RRectInstances,
    /// [`GpuSolidRRectInstance`]s, read by the shader's `vs_solid` entry.
    SolidRRectInstances,
    PathInstances,
    VertexMeshInstances,
    CompositeInstances,
}

impl VertexStreams {
    /// The shader's vertex entry point that reads these streams.
    pub(crate) const fn vertex_entry(self) -> &'static str {
        match self {
            Self::SnappedGlyphInstances => "vs_snapped",
            Self::SolidRRectInstances => "vs_solid",
            _ => "vs_main",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorBlend {
    /// Straight-alpha source-over (`ALPHA_BLENDING`).
    StraightAlpha,
    /// Premultiplied-alpha source-over for offscreen groups.
    PremultipliedAlpha,
    /// No hardware blending; the fragment result replaces the target.
    Replace,
    /// Fixed-function Porter-Duff factors selected per mode.
    FixedPorterDuff(BlendMode),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StencilRequirement {
    /// Draw only where the clip stencil equals the current clip depth.
    ContentEqualKeep,
    Mask(ClipStencilDirection),
    Disabled,
}

/// The complete declarative description of one production render pipeline.
///
/// Production creation ([`create_shared_pipeline_resources`]) consumes the
/// list produced by [`pipeline_contracts`], the source of truth for shader
/// entry points, vertex/instance layouts, bindings, blending, and stencil
/// state.
pub(crate) struct PipelineContract {
    pub(crate) class: PipelineClass,
    pub(crate) label: &'static str,
    #[cfg_attr(
        all(incular_d3d11, not(incular_runtime_fxc)),
        expect(dead_code, reason = "embedded bytecode needs no module")
    )]
    pub(crate) shader_module_label: &'static str,
    #[cfg(not(incular_d3d11))]
    pub(crate) shader: &'static [u8],
    #[cfg(incular_d3d11)]
    pub(crate) shader: Shader,
    pub(crate) resources: ResourceSet,
    pub(crate) streams: VertexStreams,
    pub(crate) blend: ColorBlend,
    pub(crate) stencil: StencilRequirement,
    pub(crate) color_writes: wgpu::ColorWrites,
}
impl PipelineContract {
    #[cfg(not(incular_d3d11))]
    pub(crate) const FRAGMENT_ENTRY: &'static str = "fs_main";
}

/// Porter-Duff modes implemented by fixed-function blend pipelines; artistic
/// modes route through `BLEND_SHADER` instead.
pub(crate) const PORTER_DUFF_BLEND_MODES: [BlendMode; 13] = [
    BlendMode::SrcOver,
    BlendMode::Src,
    BlendMode::DstOver,
    BlendMode::SrcIn,
    BlendMode::DstIn,
    BlendMode::SrcOut,
    BlendMode::DstOut,
    BlendMode::SrcAtop,
    BlendMode::DstAtop,
    BlendMode::Xor,
    BlendMode::Plus,
    BlendMode::Clear,
    BlendMode::Dst,
];

/// The compact pipeline array keeps the original codes for the first
/// eleven Porter-Duff modes and appends the later Clear/Dst codes.
pub(crate) fn porter_duff_pipeline_index(mode: BlendMode) -> usize {
    match mode {
        BlendMode::Clear => 11,
        BlendMode::Dst => 12,
        _ => mode.code() as usize,
    }
}

pub(crate) const CLIP_STENCIL_DIRECTIONS: [ClipStencilDirection; 2] = [
    ClipStencilDirection::Increment,
    ClipStencilDirection::Decrement,
];

/// Every render pipeline the retained renderer creates for one target format.
/// Entries describe deferred pipelines. The first draw using an entry compiles
/// and validates it; unused effects do not allocate driver pipeline resources.
pub(crate) fn pipeline_contracts() -> Vec<PipelineContract> {
    let mut contracts = vec![
        PipelineContract {
            class: PipelineClass::Rectangle,
            label: "incular rectangle pipeline",
            shader_module_label: "incular rectangle pipeline",
            shader: RECT_SHADER,
            resources: ResourceSet::None,
            streams: VertexStreams::RectInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Text,
            label: "incular text pipeline",
            shader_module_label: "incular text pipeline",
            shader: TEXT_SHADER,
            resources: ResourceSet::GlyphAtlas,
            streams: VertexStreams::GlyphInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::ClearText,
            label: "incular glyph coverage clear pipeline",
            shader_module_label: "incular text pipeline",
            shader: TEXT_SHADER,
            resources: ResourceSet::GlyphAtlas,
            streams: VertexStreams::GlyphInstances,
            // With an opaque input, source alpha is precisely the glyph
            // coverage. DstOut multiplies destination by its complement.
            blend: ColorBlend::FixedPorterDuff(BlendMode::DstOut),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SnappedText,
            label: "incular snapped text pipeline",
            shader_module_label: "incular text pipeline",
            shader: TEXT_SHADER,
            resources: ResourceSet::GlyphAtlas,
            streams: VertexStreams::SnappedGlyphInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SnappedClearText,
            label: "incular snapped glyph coverage clear pipeline",
            shader_module_label: "incular text pipeline",
            shader: TEXT_SHADER,
            resources: ResourceSet::GlyphAtlas,
            streams: VertexStreams::SnappedGlyphInstances,
            blend: ColorBlend::FixedPorterDuff(BlendMode::DstOut),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Image,
            label: "incular image pipeline",
            shader_module_label: "incular image pipeline",
            shader: IMAGE_SHADER,
            resources: ResourceSet::Images,
            streams: VertexStreams::ImageInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::FilteredImage,
            label: "incular filtered image pipeline",
            shader_module_label: "incular filtered image pipeline",
            shader: FILTERED_IMAGE_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::ImageInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::YuvImage,
            label: "incular YUV image pipeline",
            shader_module_label: "incular YUV image pipeline",
            shader: YUV_IMAGE_SHADER,
            resources: ResourceSet::YuvImages,
            streams: VertexStreams::ImageInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::RoundedRect,
            label: "incular analytic rounded rectangle pipeline",
            shader_module_label: "incular analytic rounded rectangle pipeline",
            shader: RRECT_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::RRectInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SquareRect,
            label: "incular analytic square rectangle pipeline",
            shader_module_label: "incular analytic square rectangle pipeline",
            shader: SQUARE_RECT_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::RRectInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SolidRoundedRect,
            label: "incular analytic solid rounded rectangle pipeline",
            shader_module_label: "incular analytic rounded rectangle pipeline",
            shader: RRECT_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::SolidRRectInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SolidSquareRect,
            label: "incular analytic solid square rectangle pipeline",
            shader_module_label: "incular analytic square rectangle pipeline",
            shader: SQUARE_RECT_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::SolidRRectInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::VertexMesh,
            label: "incular Canvas triangle mesh",
            shader_module_label: "incular Canvas triangle scan",
            shader: VERTEX_MESH_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::VertexMeshInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Path,
            label: "incular retained path pipeline",
            shader_module_label: "incular retained path shader",
            shader: PATH_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::FilteredPath,
            label: "incular filtered path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::ErasePath,
            label: "incular destination-out path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            // DstOut ignores source RGB, so the shared straight-color
            // shader is suitable. Its alpha already includes coverage.
            blend: ColorBlend::FixedPorterDuff(BlendMode::DstOut),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::SrcInRgbPath,
            label: "incular source-in RGB path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            // SrcAtop's RGB factors are DstAlpha, OneMinusSrcAlpha.
            // Shader alpha here represents coverage, not source opacity.
            blend: ColorBlend::FixedPorterDuff(BlendMode::SrcAtop),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::RED
                | wgpu::ColorWrites::GREEN
                | wgpu::ColorWrites::BLUE,
        },
        PipelineContract {
            class: PipelineClass::EraseAlphaPath,
            label: "incular erase alpha-only path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::FixedPorterDuff(BlendMode::DstOut),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALPHA,
        },
        PipelineContract {
            class: PipelineClass::DstAtopRgbPath,
            label: "incular destination-atop RGB path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::FixedPorterDuff(BlendMode::DstAtop),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::RED
                | wgpu::ColorWrites::GREEN
                | wgpu::ColorWrites::BLUE,
        },
        PipelineContract {
            class: PipelineClass::AddAlphaPath,
            label: "incular add alpha-only path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::FixedPorterDuff(BlendMode::Plus),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALPHA,
        },
        PipelineContract {
            class: PipelineClass::SrcOutRgbPath,
            label: "incular source-out RGB path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            // Xor's RGB factors are OneMinusDstAlpha, OneMinusSrcAlpha.
            // Shader alpha here represents coverage, not source opacity.
            blend: ColorBlend::FixedPorterDuff(BlendMode::Xor),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::RED
                | wgpu::ColorWrites::GREEN
                | wgpu::ColorWrites::BLUE,
        },
        PipelineContract {
            class: PipelineClass::SrcOutAlphaPath,
            label: "incular source-out alpha-only path pipeline",
            shader_module_label: "incular filtered path shader",
            shader: FILTERED_PATH_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::FixedPorterDuff(BlendMode::Xor),
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALPHA,
        },
        PipelineContract {
            class: PipelineClass::ConvexPath,
            label: "incular analytic convex path pipeline",
            shader_module_label: "incular analytic convex path shader",
            shader: CONVEX_PATH_SHADER,
            resources: ResourceSet::Gradients,
            streams: VertexStreams::PathInstances,
            blend: ColorBlend::StraightAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Composite,
            label: "incular opacity composite pipeline",
            shader_module_label: "incular opacity composite shader",
            shader: COMPOSITE_SHADER,
            resources: ResourceSet::Composite,
            streams: VertexStreams::CompositeInstances,
            blend: ColorBlend::PremultipliedAlpha,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::StraightAlphaPresent,
            label: "incular straight-alpha presentation pipeline",
            shader_module_label: "incular straight-alpha presentation shader",
            shader: STRAIGHT_ALPHA_PRESENT_SHADER,
            resources: ResourceSet::Composite,
            streams: VertexStreams::CompositeInstances,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Blur,
            label: "incular separable gaussian blur pipeline",
            shader_module_label: "incular separable gaussian blur pipeline",
            shader: BLUR_SHADER,
            resources: ResourceSet::BlurUniforms,
            streams: VertexStreams::EffectQuad,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::Resample,
            label: "incular effect resample pipeline",
            shader_module_label: "incular effect resample pipeline",
            shader: RESAMPLE_SHADER,
            resources: ResourceSet::BlurUniforms,
            streams: VertexStreams::EffectQuad,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::AlphaBlur,
            label: "incular coverage blur pipeline",
            shader_module_label: "incular separable gaussian blur pipeline",
            shader: BLUR_SHADER,
            resources: ResourceSet::BlurUniforms,
            streams: VertexStreams::EffectQuad,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::AlphaResample,
            label: "incular coverage resample pipeline",
            shader_module_label: "incular effect resample pipeline",
            shader: RESAMPLE_SHADER,
            resources: ResourceSet::BlurUniforms,
            streams: VertexStreams::EffectQuad,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::ColorMatrix,
            label: "incular color matrix pipeline",
            shader_module_label: "incular color matrix pipeline",
            shader: COLOR_MATRIX_SHADER,
            resources: ResourceSet::ColorMatrixUniforms,
            streams: VertexStreams::EffectQuad,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::Disabled,
            color_writes: wgpu::ColorWrites::ALL,
        },
        PipelineContract {
            class: PipelineClass::DestinationBlend,
            label: "incular destination blend pipeline",
            shader_module_label: "incular destination blend shader",
            shader: BLEND_SHADER,
            resources: ResourceSet::DestinationBlend,
            streams: VertexStreams::CompositeInstances,
            blend: ColorBlend::Replace,
            stencil: StencilRequirement::ContentEqualKeep,
            color_writes: wgpu::ColorWrites::ALL,
        },
    ];
    contracts.extend(COVERED_PATH_BLEND_MODES.map(|mode| PipelineContract {
        class: PipelineClass::CoveredPathBlend(mode),
        label: "incular covered path blend pipeline",
        shader_module_label: "incular filtered path shader",
        shader: FILTERED_PATH_SHADER,
        resources: ResourceSet::ColorMatrixUniforms,
        streams: VertexStreams::PathInstances,
        blend: ColorBlend::FixedPorterDuff(mode),
        stencil: StencilRequirement::ContentEqualKeep,
        color_writes: wgpu::ColorWrites::ALL,
    }));
    contracts.extend(PORTER_DUFF_BLEND_MODES.map(|mode| PipelineContract {
        class: PipelineClass::FixedBlend(mode),
        label: "incular fixed-function blend pipeline",
        shader_module_label: "incular fixed-function blend shader",
        shader: FIXED_BLEND_SHADER,
        resources: ResourceSet::Composite,
        streams: VertexStreams::CompositeInstances,
        blend: ColorBlend::FixedPorterDuff(mode),
        stencil: StencilRequirement::ContentEqualKeep,
        color_writes: wgpu::ColorWrites::ALL,
    }));
    contracts.extend(CLIP_STENCIL_DIRECTIONS.map(|direction| PipelineContract {
        class: PipelineClass::RoundedClipMask(direction),
        label: match direction {
            ClipStencilDirection::Increment => "incular rounded clip mask increment",
            ClipStencilDirection::Decrement => "incular rounded clip mask decrement",
        },
        shader_module_label: "incular rounded clip mask",
        shader: RRECT_CLIP_MASK_SHADER,
        resources: ResourceSet::Gradients,
        streams: VertexStreams::RRectInstances,
        blend: ColorBlend::StraightAlpha,
        stencil: StencilRequirement::Mask(direction),
        color_writes: wgpu::ColorWrites::empty(),
    }));
    contracts.extend(CLIP_STENCIL_DIRECTIONS.map(|direction| PipelineContract {
        class: PipelineClass::PathClipMask(direction),
        label: match direction {
            ClipStencilDirection::Increment => "incular path clip mask pipeline increment",
            ClipStencilDirection::Decrement => "incular path clip mask pipeline decrement",
        },
        shader_module_label: "incular path clip mask shader",
        shader: PATH_CLIP_MASK_SHADER,
        resources: ResourceSet::Gradients,
        streams: VertexStreams::PathInstances,
        blend: ColorBlend::Replace,
        stencil: StencilRequirement::Mask(direction),
        color_writes: wgpu::ColorWrites::empty(),
    }));
    contracts
}

/// Bind-group layouts every pipeline variant can reference, created once per
/// device and reused across target formats and windows.
pub(crate) struct SharedBindGroupLayouts<'a> {
    pub(crate) atlas: &'a wgpu::BindGroupLayout,
    pub(crate) images: &'a wgpu::BindGroupLayout,
    pub(crate) yuv_images: &'a wgpu::BindGroupLayout,
    pub(crate) gradients: &'a wgpu::BindGroupLayout,
    pub(crate) composite: &'a wgpu::BindGroupLayout,
    pub(crate) blur: &'a wgpu::BindGroupLayout,
    pub(crate) color_matrix: &'a wgpu::BindGroupLayout,
    pub(crate) destination_blend: &'a wgpu::BindGroupLayout,
    #[cfg(not(incular_d3d11))]
    pub(crate) soft_clip: &'a wgpu::BindGroupLayout,
}

/// Owned bind-group layouts created once per device. Extracted from renderer
/// initialization so headless validation tests construct identical GPU
/// resources without needing a window surface.
#[derive(Clone)]
pub(crate) struct SharedBindGroupLayoutsOwned {
    pub(crate) atlas: wgpu::BindGroupLayout,
    pub(crate) images: wgpu::BindGroupLayout,
    pub(crate) yuv_images: wgpu::BindGroupLayout,
    pub(crate) gradients: wgpu::BindGroupLayout,
    pub(crate) composite: wgpu::BindGroupLayout,
    pub(crate) blur: wgpu::BindGroupLayout,
    pub(crate) color_matrix: wgpu::BindGroupLayout,
    pub(crate) destination_blend: wgpu::BindGroupLayout,
    #[cfg(not(incular_d3d11))]
    pub(crate) soft_clip: wgpu::BindGroupLayout,
}
impl SharedBindGroupLayoutsOwned {
    pub(crate) fn create(device: &wgpu::Device) -> Self {
        let create = |label: &'static str, layout: Layout| {
            let entries: Vec<_> = layout
                .iter()
                .map(|&(binding, kind)| layout_entry(binding, kind))
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            })
        };
        let layout =
            |resources: ResourceSet| resources.layout().expect("the resource set binds group 0");
        Self {
            atlas: create(
                "incular glyph atlas layout",
                layout(ResourceSet::GlyphAtlas),
            ),
            images: create("incular image layout", layout(ResourceSet::Images)),
            yuv_images: create("incular YUV image layout", layout(ResourceSet::YuvImages)),
            gradients: create(
                "incular gradient lookup layout",
                layout(ResourceSet::Gradients),
            ),
            composite: create(
                "incular opacity composite layout",
                layout(ResourceSet::Composite),
            ),
            blur: create(
                "incular gaussian effect layout",
                layout(ResourceSet::BlurUniforms),
            ),
            color_matrix: create(
                "incular color matrix layout",
                layout(ResourceSet::ColorMatrixUniforms),
            ),
            destination_blend: create(
                "incular destination blend layout",
                layout(ResourceSet::DestinationBlend),
            ),
            #[cfg(not(incular_d3d11))]
            soft_clip: create(
                "incular rounded clip state layout",
                crate::bind_layouts::SOFT_CLIP,
            ),
        }
    }
    pub(crate) fn borrowed(&self) -> SharedBindGroupLayouts<'_> {
        SharedBindGroupLayouts {
            atlas: &self.atlas,
            images: &self.images,
            yuv_images: &self.yuv_images,
            gradients: &self.gradients,
            composite: &self.composite,
            blur: &self.blur,
            color_matrix: &self.color_matrix,
            destination_blend: &self.destination_blend,
            #[cfg(not(incular_d3d11))]
            soft_clip: &self.soft_clip,
        }
    }
}

pub(crate) fn stream_layouts(
    streams: VertexStreams,
) -> Vec<Option<wgpu::VertexBufferLayout<'static>>> {
    match streams {
        VertexStreams::EffectQuad => vec![Some(quad_layout())],
        VertexStreams::RectInstances => {
            vec![Some(quad_layout()), Some(rectangle_layout())]
        }
        VertexStreams::SnappedGlyphInstances => {
            vec![Some(quad_layout()), Some(snapped_glyph_layout())]
        }
        VertexStreams::GlyphInstances => vec![Some(quad_layout()), Some(glyph_layout())],
        VertexStreams::ImageInstances => vec![Some(quad_layout()), Some(image_layout())],
        VertexStreams::RRectInstances => {
            vec![Some(quad_layout()), Some(rrect_layout())]
        }
        VertexStreams::SolidRRectInstances => {
            vec![Some(quad_layout()), Some(solid_rrect_layout())]
        }
        VertexStreams::PathInstances => {
            vec![Some(path_vertex_layout()), Some(path_instance_layout())]
        }
        VertexStreams::VertexMeshInstances => {
            vec![
                Some(vertex_mesh_layout()),
                Some(vertex_mesh_instance_layout()),
            ]
        }
        VertexStreams::CompositeInstances => {
            vec![Some(quad_layout()), Some(composite_layout())]
        }
    }
}

pub(crate) fn porter_duff_factors(mode: BlendMode) -> (wgpu::BlendComponent, wgpu::BlendComponent) {
    let component =
        |source: wgpu::BlendFactor, destination: wgpu::BlendFactor| wgpu::BlendComponent {
            src_factor: source,
            dst_factor: destination,
            operation: wgpu::BlendOperation::Add,
        };
    let factors = |source, destination| {
        (
            component(source, destination),
            component(source, destination),
        )
    };
    match mode {
        BlendMode::Clear => factors(wgpu::BlendFactor::Zero, wgpu::BlendFactor::Zero),
        BlendMode::Dst => factors(wgpu::BlendFactor::Zero, wgpu::BlendFactor::One),
        BlendMode::SrcOver => factors(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrcAlpha),
        BlendMode::Src => factors(wgpu::BlendFactor::One, wgpu::BlendFactor::Zero),
        BlendMode::DstOver => factors(wgpu::BlendFactor::OneMinusDstAlpha, wgpu::BlendFactor::One),
        BlendMode::SrcIn => factors(wgpu::BlendFactor::DstAlpha, wgpu::BlendFactor::Zero),
        BlendMode::DstIn => factors(wgpu::BlendFactor::Zero, wgpu::BlendFactor::SrcAlpha),
        BlendMode::SrcOut => factors(wgpu::BlendFactor::OneMinusDstAlpha, wgpu::BlendFactor::Zero),
        BlendMode::DstOut => factors(wgpu::BlendFactor::Zero, wgpu::BlendFactor::OneMinusSrcAlpha),
        BlendMode::SrcAtop => factors(
            wgpu::BlendFactor::DstAlpha,
            wgpu::BlendFactor::OneMinusSrcAlpha,
        ),
        BlendMode::DstAtop => factors(
            wgpu::BlendFactor::OneMinusDstAlpha,
            wgpu::BlendFactor::SrcAlpha,
        ),
        BlendMode::Xor => factors(
            wgpu::BlendFactor::OneMinusDstAlpha,
            wgpu::BlendFactor::OneMinusSrcAlpha,
        ),
        BlendMode::Plus => factors(wgpu::BlendFactor::One, wgpu::BlendFactor::One),
        // These two multiply channel by channel. Direct3D 11 takes no color
        // factor for alpha, where it would mean the same as the alpha one.
        BlendMode::Screen => (
            component(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrc),
            component(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrcAlpha),
        ),
        BlendMode::Modulate => (
            component(wgpu::BlendFactor::Zero, wgpu::BlendFactor::Src),
            component(wgpu::BlendFactor::Zero, wgpu::BlendFactor::SrcAlpha),
        ),
        _ => unreachable!("mode without fixed blend factors"),
    }
}

pub(crate) fn color_target_state(
    format: wgpu::TextureFormat,
    blend: ColorBlend,
    write_mask: wgpu::ColorWrites,
) -> wgpu::ColorTargetState {
    let hardware_blend = match blend {
        ColorBlend::StraightAlpha => Some(wgpu::BlendState::ALPHA_BLENDING),
        ColorBlend::PremultipliedAlpha => Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        ColorBlend::Replace => None,
        ColorBlend::FixedPorterDuff(mode) => {
            let (color, alpha) = porter_duff_factors(mode);
            Some(wgpu::BlendState { color, alpha })
        }
    };
    wgpu::ColorTargetState {
        format,
        blend: hardware_blend,
        write_mask,
    }
}

/// Depth-stencil state of a contract; content pipelines drop the test when
/// drawn in a pass without a stencil attachment (`stenciled == false`).
pub(crate) fn depth_stencil_state(
    stencil: StencilRequirement,
    stenciled: bool,
) -> Option<wgpu::DepthStencilState> {
    match stencil {
        StencilRequirement::ContentEqualKeep if stenciled => content_stencil(),
        StencilRequirement::ContentEqualKeep => None,
        StencilRequirement::Mask(direction) => Some(stencil_state(direction.into())),
        StencilRequirement::Disabled => None,
    }
}

/// Builds one production pipeline from its contract. Pure descriptor
/// assembly; error scopes are applied by the caller.
pub(crate) fn create_contract_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    contract: &PipelineContract,
    layouts: &SharedBindGroupLayouts<'_>,
    stenciled: bool,
) -> crate::deferred_pipeline::CreatedPipeline {
    let bind_group = match contract.resources {
        ResourceSet::None => None,
        ResourceSet::GlyphAtlas => Some(layouts.atlas),
        ResourceSet::Images => Some(layouts.images),
        ResourceSet::YuvImages => Some(layouts.yuv_images),
        ResourceSet::Gradients => Some(layouts.gradients),
        ResourceSet::Composite => Some(layouts.composite),
        ResourceSet::BlurUniforms => Some(layouts.blur),
        ResourceSet::ColorMatrixUniforms => Some(layouts.color_matrix),
        ResourceSet::DestinationBlend => Some(layouts.destination_blend),
        ResourceSet::RawImageMip => unreachable!("the mip pass builds its own pipelines"),
    };
    #[cfg(incular_d3d11)]
    {
        device.pipeline(contract, format, stenciled, bind_group)
    }
    #[cfg(not(incular_d3d11))]
    {
        let uses_coverage = matches!(
            contract.class,
            PipelineClass::Rectangle
                | PipelineClass::Text
                | PipelineClass::ClearText
                | PipelineClass::SnappedText
                | PipelineClass::SnappedClearText
                | PipelineClass::Image
                | PipelineClass::FilteredImage
                | PipelineClass::YuvImage
                | PipelineClass::RoundedRect
                | PipelineClass::SquareRect
                | PipelineClass::SolidRoundedRect
                | PipelineClass::SolidSquareRect
                | PipelineClass::Path
                | PipelineClass::FilteredPath
                | PipelineClass::ErasePath
                | PipelineClass::SrcInRgbPath
                | PipelineClass::EraseAlphaPath
                | PipelineClass::DstAtopRgbPath
                | PipelineClass::AddAlphaPath
                | PipelineClass::SrcOutRgbPath
                | PipelineClass::SrcOutAlphaPath
                | PipelineClass::CoveredPathBlend(_)
                | PipelineClass::ConvexPath
                | PipelineClass::VertexMesh
                | PipelineClass::Composite
                | PipelineClass::DestinationBlend
        );
        let bindings = [bind_group, Some(layouts.soft_clip)];
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(contract.label),
            bind_group_layouts: &bindings[..if uses_coverage { 2 } else { 1 }],
            immediate_size: 0,
        });
        let vertex_entry = contract.streams.vertex_entry();
        let fragment_entry = if uses_coverage {
            "fs_clipped"
        } else {
            PipelineContract::FRAGMENT_ENTRY
        };
        let (vertex_module, fragment_module) = shader_modules(
            device,
            contract.shader_module_label,
            contract.shader,
            contract.resources,
            vertex_entry,
            fragment_entry,
        );
        let buffers = stream_layouts(contract.streams);
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(contract.label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_module,
                entry_point: Some(vertex_entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth_stencil_state(contract.stencil, stenciled),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &fragment_module,
                entry_point: Some(fragment_entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(color_target_state(
                    format,
                    contract.blend,
                    contract.color_writes,
                ))],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Creates every device-level render resource for one target format: shared
/// bind-group layouts, samplers, the unit quad mesh, the solid-gradient LUT,
/// and deferred pipeline descriptors shared by every window using this format.
pub(crate) async fn create_shared_pipeline_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
) -> Result<SharedPipelineResources, RendererError> {
    let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("incular unit quad mesh"),
        contents: bytemuck::cast_slice(&[
            [0_f32, 0_f32],
            [1., 0.],
            [0., 1.],
            [0., 1.],
            [1., 0.],
            [1., 1.],
        ]),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let owned_bind_group_layouts = SharedBindGroupLayoutsOwned::create(device);
    let SharedBindGroupLayoutsOwned {
        atlas: atlas_bind_group_layout,
        images: image_bind_group_layout,
        yuv_images: _,
        gradients: gradient_bind_group_layout,
        composite: composite_bind_group_layout,
        blur: blur_bind_group_layout,
        color_matrix: color_matrix_bind_group_layout,
        destination_blend: blend_bind_group_layout,
        #[cfg(not(incular_d3d11))]
            soft_clip: soft_clip_layout,
    } = owned_bind_group_layouts.clone();
    let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular glyph atlas sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        // Coverage masks can be positioned at fractional physical pixels.
        // Bilinear filtering preserves grayscale antialiasing; each atlas
        // allocation has a zero-coverage border to prevent glyph bleed.
        mag_filter: GLYPH_ATLAS_FILTER,
        min_filter: GLYPH_ATLAS_FILTER,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });
    let composite_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular opacity composite sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });
    let blur_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular gaussian linear sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });
    let matrix_mip_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular matrix trilinear sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let tiled_blur_samplers =
        [wgpu::AddressMode::Repeat, wgpu::AddressMode::MirrorRepeat].map(|address_mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("incular gaussian tiled sampler"),
                address_mode_u: address_mode,
                address_mode_v: address_mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            })
        });
    let color_matrix_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular color matrix sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });
    let blend_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular destination blend sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });
    let gradient_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("incular gradient lookup sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let solid_gradient = create_gradient_resource(
        device,
        queue,
        &gradient_bind_group_layout,
        &gradient_sampler,
        &[[255, 255, 255, 255]; 1],
        [1, 1],
    );
    let mut image_samplers = FastHashMap::default();
    for (sampling, filter) in [
        (ImageSampling::Linear, wgpu::FilterMode::Linear),
        (ImageSampling::LinearMipmap, wgpu::FilterMode::Linear),
        (ImageSampling::MatrixCubic, wgpu::FilterMode::Linear),
        (ImageSampling::Nearest, wgpu::FilterMode::Nearest),
    ] {
        image_samplers.insert(
            sampling,
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("incular retained image sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            }),
        );
    }
    #[cfg(not(incular_d3d11))]
    let table_pipeline =
        crate::image_tables::TablePipeline::new(device, format, owned_bind_group_layouts.clone());
    #[cfg(incular_d3d11)]
    let table_pipeline = None;
    let layouts = Arc::new(owned_bind_group_layouts);
    let mut created_pipelines: FastHashMap<_, _> = pipeline_contracts()
        .into_iter()
        .map(|contract| {
            let class = contract.class;
            let label = contract.label;
            let pipeline_device = device.clone();
            let layouts = layouts.clone();
            let format = contract.class.target_format(format);
            let stencil_optional = contract.stencil == StencilRequirement::ContentEqualKeep;
            let pipeline =
                DeferredPipeline::new(device, label, stencil_optional, move |stenciled| {
                    create_contract_pipeline(
                        &pipeline_device,
                        format,
                        &contract,
                        &layouts.borrowed(),
                        stenciled,
                    )
                });
            (class, pipeline)
        })
        .collect();
    let mut take_pipeline = |class: PipelineClass| -> DeferredPipeline {
        created_pipelines
            .remove(&class)
            .expect("every pipeline class has a deferred contract")
    };
    let rectangle_pipeline = take_pipeline(PipelineClass::Rectangle);
    let text_pipeline = take_pipeline(PipelineClass::Text);
    let clear_text_pipeline = take_pipeline(PipelineClass::ClearText);
    let snapped_text_pipeline = take_pipeline(PipelineClass::SnappedText);
    let snapped_clear_text_pipeline = take_pipeline(PipelineClass::SnappedClearText);
    let image_pipeline = take_pipeline(PipelineClass::Image);
    let filtered_image_pipeline = take_pipeline(PipelineClass::FilteredImage);
    let yuv_image_pipeline = take_pipeline(PipelineClass::YuvImage);
    let rounded_rect_pipeline = take_pipeline(PipelineClass::RoundedRect);
    let square_rect_pipeline = take_pipeline(PipelineClass::SquareRect);
    let solid_rounded_rect_pipeline = take_pipeline(PipelineClass::SolidRoundedRect);
    let solid_square_rect_pipeline = take_pipeline(PipelineClass::SolidSquareRect);
    let path_pipeline = take_pipeline(PipelineClass::Path);
    let vertex_mesh_pipeline = take_pipeline(PipelineClass::VertexMesh);
    let filtered_path_pipeline = take_pipeline(PipelineClass::FilteredPath);
    let erase_path_pipeline = take_pipeline(PipelineClass::ErasePath);
    let src_in_rgb_path_pipeline = take_pipeline(PipelineClass::SrcInRgbPath);
    let erase_alpha_path_pipeline = take_pipeline(PipelineClass::EraseAlphaPath);
    let dst_atop_rgb_path_pipeline = take_pipeline(PipelineClass::DstAtopRgbPath);
    let add_alpha_path_pipeline = take_pipeline(PipelineClass::AddAlphaPath);
    let src_out_rgb_path_pipeline = take_pipeline(PipelineClass::SrcOutRgbPath);
    let src_out_alpha_path_pipeline = take_pipeline(PipelineClass::SrcOutAlphaPath);
    let covered_path_blend_pipelines =
        COVERED_PATH_BLEND_MODES.map(|mode| take_pipeline(PipelineClass::CoveredPathBlend(mode)));
    let convex_path_pipeline = take_pipeline(PipelineClass::ConvexPath);
    let composite_pipeline = take_pipeline(PipelineClass::Composite);
    let straight_alpha_present_pipeline = take_pipeline(PipelineClass::StraightAlphaPresent);
    let fixed_blend_pipelines: Vec<_> = PORTER_DUFF_BLEND_MODES
        .map(|mode| take_pipeline(PipelineClass::FixedBlend(mode)))
        .into_iter()
        .collect();
    let blur_pipeline = take_pipeline(PipelineClass::Blur);
    let resample_pipeline = take_pipeline(PipelineClass::Resample);
    let alpha_blur_pipeline = take_pipeline(PipelineClass::AlphaBlur);
    let alpha_resample_pipeline = take_pipeline(PipelineClass::AlphaResample);
    let color_matrix_pipeline = take_pipeline(PipelineClass::ColorMatrix);
    let blend_pipeline = take_pipeline(PipelineClass::DestinationBlend);
    let stencil_rrect_increment_pipeline = take_pipeline(PipelineClass::RoundedClipMask(
        ClipStencilDirection::Increment,
    ));
    let stencil_rrect_decrement_pipeline = take_pipeline(PipelineClass::RoundedClipMask(
        ClipStencilDirection::Decrement,
    ));
    let stencil_path_increment_pipeline =
        take_pipeline(PipelineClass::PathClipMask(ClipStencilDirection::Increment));
    let stencil_path_decrement_pipeline =
        take_pipeline(PipelineClass::PathClipMask(ClipStencilDirection::Decrement));
    Ok(SharedPipelineResources {
        rectangle_pipeline,
        text_pipeline,
        clear_text_pipeline,
        snapped_text_pipeline,
        snapped_clear_text_pipeline,
        table_pipeline,
        image_pipeline,
        filtered_image_pipeline,
        yuv_image_pipeline,
        rounded_rect_pipeline,
        square_rect_pipeline,
        solid_rounded_rect_pipeline,
        solid_square_rect_pipeline,
        path_pipeline,
        vertex_mesh_pipeline,
        filtered_path_pipeline,
        erase_path_pipeline,
        src_in_rgb_path_pipeline,
        erase_alpha_path_pipeline,
        dst_atop_rgb_path_pipeline,
        add_alpha_path_pipeline,
        src_out_rgb_path_pipeline,
        src_out_alpha_path_pipeline,
        covered_path_blend_pipelines,
        convex_path_pipeline,
        composite_pipeline,
        straight_alpha_present_pipeline,
        fixed_blend_pipelines,
        blur_pipeline,
        resample_pipeline,
        alpha_blur_pipeline,
        alpha_resample_pipeline,
        color_matrix_pipeline,
        blend_pipeline,
        stencil_rrect_increment_pipeline,
        stencil_rrect_decrement_pipeline,
        stencil_path_increment_pipeline,
        stencil_path_decrement_pipeline,
        mesh,
        gradient_bind_group_layout,
        gradient_sampler,
        solid_gradient,
        #[cfg(not(incular_d3d11))]
        opacity_ramp: create_gradient_resource(
            device,
            queue,
            &composite_bind_group_layout,
            &composite_sampler,
            &std::array::from_fn::<_, 256, _>(|i| [i as u8; 4]),
            [256, 1],
        ),
        atlas_bind_group_layout,
        atlas_sampler,
        image_bind_group_layout,
        image_samplers,
        composite_bind_group_layout,
        #[cfg(not(incular_d3d11))]
        soft_clip_layout,
        composite_sampler,
        blur_bind_group_layout,
        blur_sampler,
        matrix_mip_sampler,
        tiled_blur_samplers,
        color_matrix_bind_group_layout,
        color_matrix_sampler,
        blend_bind_group_layout,
        blend_sampler,
    })
}

/// Clip stencils use only the stencil aspect. `Stencil8` is one byte per texel
/// where the backend has it (Vulkan, Metal, GL); wgpu substitutes a combined
/// depth-stencil format where it does not (D3D12). D3D11 has no stencil-only
/// format.
#[cfg(not(incular_d3d11))]
pub(crate) const STENCIL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Stencil8;
#[cfg(incular_d3d11)]
pub(crate) const STENCIL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

pub(crate) fn stencil_state(operation: wgpu::StencilOperation) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: STENCIL_FORMAT,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Equal,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: operation,
            },
            back: wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Equal,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: operation,
            },
            read_mask: u32::from(u8::MAX),
            write_mask: u32::from(u8::MAX),
        },
        bias: wgpu::DepthBiasState::default(),
    }
}
pub(crate) fn content_stencil() -> Option<wgpu::DepthStencilState> {
    Some(stencil_state(wgpu::StencilOperation::Keep))
}
pub(crate) fn create_stencil_attachment(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("incular retained stencil attachment"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: STENCIL_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}
/// One typed attribute read from field `$field` of the actual
/// `#[repr(C)]` instance struct at shader location `$location`. Deriving the
/// byte offset from the struct keeps WGSL locations, `bytemuck` uploads, and
/// vertex-buffer strides in lockstep; hand-written offsets have already drifted
/// once (Task 13 sweep-gradient `options`), so they are no longer used.
macro_rules! attr {
    ($instance:ty, $field:ident, $location:expr, $format:ident) => {
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::$format,
            offset: ::std::mem::offset_of!($instance, $field) as u64,
            shader_location: $location,
        }
    };
}
pub(crate) fn quad_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<[f32; 2]>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        }],
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuVertexMesh {
    pub(crate) corner: [f32; 2],
    pub(crate) points: [[f32; 2]; 3],
    pub(crate) colors: [u32; 3],
    pub(crate) texture: [[f32; 2]; 3],
}

pub(crate) fn vertex_mesh_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x2, 8 => Float32x2, 9 => Float32x2, 10 => Float32x2, 11 => Uint32x3, 12 => Float32x4, 13 => Float32x2];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuVertexMesh>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}
/// Retained path vertices: position, antialiasing extrusion and coverage
/// (`PathMesh::gpu_vertices`). The extrusion and coverage sit past the
/// instance attributes so path and clip-mask shaders share one layout.
pub(crate) fn path_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 8,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32,
            offset: 16,
            shader_location: 9,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<[f32; 5]>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}
pub(crate) fn rectangle_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuInstance, rect, 1, Float32x4),
            attr!(GpuInstance, color, 2, Unorm8x4),
        ],
    }
}
pub(crate) fn glyph_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuGlyphInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuGlyphInstance, rect, 1, Float32x4),
            attr!(GpuGlyphInstance, affine, 2, Float32x4),
            attr!(GpuGlyphInstance, translation, 3, Float32x2),
            attr!(GpuGlyphInstance, extent, 4, Uint16x2),
            attr!(GpuGlyphInstance, baseline, 8, Float32),
            attr!(GpuGlyphInstance, uv, 5, Float32x4),
            attr!(GpuGlyphInstance, color, 6, Unorm8x4),
            attr!(GpuGlyphInstance, slot, 7, Uint16x2),
        ],
    }
}
fn snapped_glyph_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<GpuSnappedGlyph>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuSnappedGlyph, rect, 1, Float32x4),
            attr!(GpuSnappedGlyph, extent, 4, Uint16x2),
            attr!(GpuSnappedGlyph, baseline, 8, Float32),
            attr!(GpuSnappedGlyph, uv, 5, Float32x4),
            attr!(GpuSnappedGlyph, color, 6, Unorm8x4),
            attr!(GpuSnappedGlyph, slot, 7, Uint16x2),
        ],
    }
}
pub(crate) fn image_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuImageInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuImageInstance, rect, 1, Float32x4),
            attr!(GpuImageInstance, affine, 2, Float32x4),
            attr!(GpuImageInstance, translation, 3, Float32x4),
            attr!(GpuImageInstance, extent, 4, Uint16x2),
            attr!(GpuImageInstance, fade, 8, Float32),
            attr!(GpuImageInstance, uv, 5, Float32x4),
            attr!(GpuImageInstance, slot, 6, Uint16x2),
        ],
    }
}
pub(crate) fn rrect_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuRRectInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuRRectInstance, rect, 1, Float32x4),
            attr!(GpuRRectInstance, affine, 2, Float32x4),
            attr!(GpuRRectInstance, translation, 3, Float32x2),
            attr!(GpuRRectInstance, extent, 4, Uint16x2),
            attr!(GpuRRectInstance, radii, 5, Float32x4),
            attr!(GpuRRectInstance, color, 6, Unorm8x4),
            attr!(GpuRRectInstance, gradient, 8, Float32x4),
            attr!(GpuRRectInstance, options, 9, Float32x4),
            attr!(GpuRRectInstance, gradient_ext, 10, Float32x4),
            attr!(GpuRRectInstance, slot, 11, Uint16x2),
        ],
    }
}
pub(crate) fn solid_rrect_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuSolidRRectInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuSolidRRectInstance, rect, 1, Float32x4),
            attr!(GpuSolidRRectInstance, affine, 2, Float32x4),
            attr!(GpuSolidRRectInstance, translation, 3, Float32x2),
            attr!(GpuSolidRRectInstance, extent, 4, Uint16x2),
            attr!(GpuSolidRRectInstance, radii, 5, Float32x4),
            attr!(GpuSolidRRectInstance, color, 6, Unorm8x4),
            attr!(GpuSolidRRectInstance, options, 9, Float32x3),
            attr!(GpuSolidRRectInstance, slot, 11, Uint16x2),
        ],
    }
}
/// Instance streams for [`PATH_SHADER`] must supply every brush parameter the
/// vertex stage forwards to the fragment stage: `options.x` selects solid /
/// linear / radial / sweep lookup, so omitting it breaks validation even when
/// only solid fills are drawn.
pub(crate) fn path_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuPathInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuPathInstance, affine, 1, Float32x4),
            attr!(GpuPathInstance, translation, 2, Float32x4),
            attr!(GpuPathInstance, extent, 3, Uint16x2),
            attr!(GpuPathInstance, edge, 14, Float32x3),
            attr!(GpuPathInstance, color, 4, Uint8x4),
            attr!(GpuPathInstance, gradient, 5, Float32x4),
            attr!(GpuPathInstance, options, 6, Float32x4),
            attr!(GpuPathInstance, gradient_ext, 7, Float32x4),
            attr!(GpuPathInstance, slot, 10, Uint32),
        ],
    }
}
/// The path instance stream without its slot: the Canvas triangle mesh
/// uses locations 8 and up for its own vertices and never moves with a
/// compositor slot.
pub(crate) fn vertex_mesh_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuPathInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuPathInstance, affine, 1, Float32x4),
            attr!(GpuPathInstance, translation, 2, Float32x4),
            attr!(GpuPathInstance, extent, 3, Uint16x2),
            attr!(GpuPathInstance, edge, 14, Float32x3),
            attr!(GpuPathInstance, color, 4, Uint8x4),
            attr!(GpuPathInstance, gradient, 5, Float32x4),
            attr!(GpuPathInstance, options, 6, Float32x4),
            attr!(GpuPathInstance, gradient_ext, 7, Float32x4),
        ],
    }
}
pub(crate) fn composite_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GpuCompositeInstance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            attr!(GpuCompositeInstance, rect, 1, Float32x4),
            attr!(GpuCompositeInstance, uv, 2, Float32x4),
            attr!(GpuCompositeInstance, alpha, 3, Float32),
            attr!(GpuCompositeInstance, color, 4, Float32x4),
            attr!(GpuCompositeInstance, options, 5, Float32x4),
            attr!(GpuCompositeInstance, clip_rect, 6, Float32x4),
            attr!(GpuCompositeInstance, clip_radii, 7, Float32x4),
            attr!(GpuCompositeInstance, slot, 8, Uint32),
        ],
    }
}
pub(crate) fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular rectangle instances"),
        size: (capacity * std::mem::size_of::<GpuInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_glyph_buffer(device: &wgpu::Device, bytes: usize) -> wgpu::Buffer {
    let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
    #[cfg(not(incular_d3d11))]
    let usage = if device
        .features()
        .contains(crate::renderer::indirect_glyphs::features())
    {
        usage | wgpu::BufferUsages::STORAGE
    } else {
        usage
    };
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular glyph instances"),
        size: bytes as u64,
        usage,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_image_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular image instances"),
        size: (capacity * std::mem::size_of::<GpuImageInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_rrect_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular rounded rectangle instances"),
        size: (capacity * std::mem::size_of::<GpuRRectInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_path_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular path paint instances"),
        size: (capacity * std::mem::size_of::<GpuPathInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_composite_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular opacity composite instances"),
        size: (capacity * std::mem::size_of::<GpuCompositeInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
pub(crate) fn create_gradient_resource(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    pixels: &[[u8; 4]],
    [width, height]: [u32; 2],
) -> GpuGradient {
    debug_assert_eq!(pixels.len(), width as usize * height as usize);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("incular retained gradient lookup"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(pixels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("incular retained gradient bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    GpuGradient {
        _texture: texture,
        bind_group,
    }
}
fn gradient_lut_pixels(stops: &incular_painting::GradientStops) -> Vec<[u8; 4]> {
    (0..GRADIENT_LUT_SAMPLES)
        .map(|index| {
            let t = index as f32 / (GRADIENT_LUT_SAMPLES - 1) as f32;
            stops
                .sample_straight(t)
                .map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8)
        })
        .collect()
}

/// One RGBA8 texture: a single row for the smooth LUT, or a packed
/// exact stop table with a count, then pairs of f32 offsets and colors.
pub(crate) struct GradientTextureUpload {
    pub(crate) pixels: Vec<[u8; 4]>,
    pub(crate) size: [u32; 2],
}

pub(crate) fn gradient_texture_upload(
    stops: &incular_painting::GradientStops,
    max_dimension: u32,
) -> GradientTextureUpload {
    if let [first, last] = stops.as_slice()
        && first.offset == 0.
        && last.offset == 1.
        && max_dimension >= 2
        && [first.color.red, first.color.green, first.color.blue]
            == [last.color.red, last.color.green, last.color.blue]
    {
        // A constant hue with changing alpha is already linear between its
        // two texels. Baking and filtering an intermediate RGBA8 ramp
        // quantizes alpha twice, while a two-texel lookup weights it once.
        let rgba = |c: incular_core::Color| [c.red, c.green, c.blue, c.alpha];
        return GradientTextureUpload {
            pixels: vec![rgba(first.color), rgba(last.color)],
            size: [2, 1],
        };
    }
    let count = stops.as_slice().len();
    if stops.has_repeated_offsets()
        && max_dimension >= 2
        && let Some(texels) = count.checked_mul(2).and_then(|size| size.checked_add(1))
        && let Ok(texels) = u32::try_from(texels)
    {
        let width = texels.div_ceil(2).min(max_dimension);
        let height = texels.div_ceil(width).max(2);
        if height <= max_dimension {
            let mut pixels = vec![[0; 4]; width as usize * height as usize];
            pixels[0] = (count as u32).to_le_bytes();
            for (index, stop) in stops.as_slice().iter().enumerate() {
                pixels[index * 2 + 1] = stop.offset.to_bits().to_le_bytes();
                let c = stop.color;
                pixels[index * 2 + 2] = [c.red, c.green, c.blue, c.alpha];
            }
            return GradientTextureUpload {
                pixels,
                size: [width, height],
            };
        }
    }
    GradientTextureUpload {
        pixels: gradient_lut_pixels(stops),
        size: [GRADIENT_LUT_SAMPLES, 1],
    }
}

/// Slots the table holds, slot zero included: four entries each in a
/// 16 KiB uniform, the smallest uniform block WebGL2 guarantees.
#[cfg(not(incular_d3d11))]
pub(crate) const SLOT_TABLE_SLOTS: usize = 256;
/// D3D11 exposes 4096 constant vectors per buffer.
#[cfg(incular_d3d11)]
pub(crate) const SLOT_TABLE_SLOTS: usize = 1024;
pub(crate) const SLOT_TABLE_BYTES: u64 = (SLOT_TABLE_SLOTS * size_of::<GpuSlot>()) as u64;

/// One slot of the slot table, laid out as `slot_table.wgsl` reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuSlot {
    /// Device offset, opacity factor minus one, and motion mode.
    pub(crate) now: [f32; 4],
    /// The animation's end values and curve.
    pub(crate) end: [f32; 4],
    /// Start time and duration in seconds.
    pub(crate) timing: [f32; 4],
    /// Cubic control points.
    pub(crate) curve: [f32; 4],
}

/// A zeroed slot table: every slot holds still.
pub(crate) fn create_slot_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular slot table"),
        size: SLOT_TABLE_BYTES,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Binds `slots` to constant buffer `b13`, which every content shader
/// declares on Direct3D 11.
#[cfg(incular_d3d11)]
pub(crate) fn slot_bind_group(device: &wgpu::Device, slots: &wgpu::Buffer) -> wgpu::BindGroup {
    let layout = device.create_bind_group_layout(&::wgpu::BindGroupLayoutDescriptor {
        label: Some("incular slot table layout"),
        entries: &[::wgpu::BindGroupLayoutEntry {
            binding: SLOT_TABLE_BINDING,
            visibility: ::wgpu::ShaderStages::VERTEX,
            ty: ::wgpu::BindingType::Buffer {
                ty: ::wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("incular slot table"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: SLOT_TABLE_BINDING,
            resource: slots.as_entire_binding(),
        }],
    })
}

/// The wgpu entry for one binding of a shared layout. Effect passes bind one
/// parameter block of a ring with a dynamic offset, so a whole blur records
/// into one encoder; the clip state does the same per clip.
pub(crate) fn layout_entry(binding: u32, kind: BindingKind) -> wgpu::BindGroupLayoutEntry {
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let uniform = |has_dynamic_offset, min_binding_size| wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset,
        min_binding_size: wgpu::BufferSize::new(min_binding_size),
    };
    let ty = match kind {
        BindingKind::FloatTexture => texture(wgpu::TextureSampleType::Float { filterable: true }),
        BindingKind::UnfilterableTexture => {
            texture(wgpu::TextureSampleType::Float { filterable: false })
        }
        BindingKind::UintTexture | BindingKind::SlotPage => texture(wgpu::TextureSampleType::Uint),
        BindingKind::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        BindingKind::Uniform => uniform(false, 0),
        BindingKind::SizedUniform(bytes) => uniform(false, bytes),
        BindingKind::ClipState => uniform(true, 16),
        BindingKind::EffectParams => uniform(true, size_of::<GpuBlurParams>() as u64),
        BindingKind::SlotTable => uniform(false, SLOT_TABLE_BYTES),
    };
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: if kind.vertex_visible() {
            wgpu::ShaderStages::VERTEX
        } else {
            wgpu::ShaderStages::FRAGMENT
        },
        ty,
        count: None,
    }
}

/// The vertex and fragment modules of a built-in pipeline: the stages the
/// build compiled for this backend when there are any (DXIL on DX12, Metal
/// libraries on Apple), otherwise `shader` compiled by wgpu.
#[cfg(not(incular_d3d11))]
pub(crate) fn shader_modules(
    device: &wgpu::Device,
    label: &str,
    shader: &'static [u8],
    resources: ResourceSet,
    vertex: &str,
    fragment: &str,
) -> (wgpu::ShaderModule, wgpu::ShaderModule) {
    #[cfg(incular_precompiled)]
    // The optional table layout is negotiated at device creation, unlike
    // the fixed register layouts in the precompiled pipeline manifest.
    if shader != crate::built_in_shaders::IMAGE_FIXED
        && shader != crate::built_in_shaders::IMAGE_INDEXED
        && let Some(modules) =
            crate::precompiled_shaders::modules(device, shader, resources, vertex, fragment)
    {
        return modules;
    }
    #[cfg(not(incular_precompiled))]
    let _ = (resources, vertex, fragment);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: crate::built_in_shaders::decode(shader),
    });
    (module.clone(), module)
}
