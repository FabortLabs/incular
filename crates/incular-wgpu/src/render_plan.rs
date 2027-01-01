use super::prelude::*;
use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClipRect {
    pub(crate) rect: Rect,
    pub(crate) soft: u32,
}
impl ClipRect {
    pub(crate) fn hard(rect: Rect) -> Self {
        Self { rect, soft: 0 }
    }
    fn intersect(self, next: Self) -> Option<Self> {
        intersect_rect(self.rect, next.rect).map(|rect| Self {
            rect,
            soft: if next.soft == 0 { self.soft } else { next.soft },
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ClipState {
    Unbounded,
    Rect(ClipRect),
    /// `rect` remains the conservative scissor while `depth` is the exact
    /// nested non-rectangular stencil membership required by content.
    Stencil {
        rect: Option<ClipRect>,
        depth: u8,
    },
    Empty,
}
impl ClipState {
    /// The soft clip this state samples, or 0 for none. Only wgpu lowering
    /// creates soft clips; D3D11 clips by stencil, so it always sees 0.
    pub(crate) fn soft_index(self) -> u32 {
        match self {
            Self::Rect(rect)
            | Self::Stencil {
                rect: Some(rect), ..
            } => rect.soft,
            _ => 0,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum ClipMask {
    RRect(GpuRRectInstance),
    Path {
        key: PathMeshKey,
        instance: GpuPathInstance,
    },
}
/// Blend-instance flag for integer UNORM8 opacity restores. Such draws
/// sample a clipped snapshot, not the compositing frame's alternate target.
pub(crate) const PRECISE_OPACITY_RESTORE: f32 = 1.;

/// Per-instance source mode in blend_shader.wgsl, set only at upload.
#[cfg(not(incular_d3d11))]
pub(crate) const SOLID_RECT_RESTORE: f32 = 2.;

/// Source for a `DrawBatch::Blend`.
#[derive(Clone, Debug)]
pub(crate) enum BlendSource {
    /// The layer's isolated group (`offscreen_cache`): a blend group.
    Group,
    /// The layer's effect texture (`effect_cache`): a shader-mask fill,
    /// blended over the group being painted.
    Effect,
    /// Disjoint physical spans: NDC rect, packed premultiplied RGB24 and alpha byte.
    #[cfg(not(incular_d3d11))]
    SolidRects(std::sync::Arc<[[f32; 6]]>),
}

impl BlendSource {
    pub(crate) fn instance_count(&self) -> usize {
        match self {
            #[cfg(not(incular_d3d11))]
            Self::SolidRects(rects) => rects.len(),
            _ => 1,
        }
    }
}
#[derive(Debug)]
pub(crate) struct SourcePaintFilter {
    pub(crate) params: GpuColorMatrixParams,
    pub(crate) binding: wgpu::BindGroup,
    pub(crate) coverage_blend: incular_painting::PathCoverageBlend,
    pub(crate) alpha_only: bool,
}
#[derive(Debug)]
pub(crate) struct ImagePaintFilter {
    pub(crate) params: GpuImageColorParams,
    /// Whether the image is a YUV frame, with bindings of its own.
    pub(crate) yuv: bool,
    pub(crate) binding: wgpu::BindGroup,
}
/// What an image batch binds.
#[derive(Clone, Debug)]
pub(crate) enum ImageBinding {
    /// The renderer's own upload of a decoded image.
    Cached,
    /// A texture its producer made, kept until the batch is gone.
    External(crate::GpuTexture),
    /// Either of them with a paint's color filter.
    Filtered(std::sync::Arc<ImagePaintFilter>),
}
impl ImageBinding {
    pub(crate) fn filter(&self) -> Option<&GpuImageColorParams> {
        match self {
            Self::Filtered(filter) => Some(&filter.params),
            Self::Cached | Self::External(_) => None,
        }
    }

    pub(crate) fn is_yuv(&self) -> bool {
        match self {
            Self::Cached => false,
            Self::External(texture) => texture.is_yuv(),
            Self::Filtered(filter) => filter.yuv,
        }
    }
}
/// Prepared children for a backdrop layer restored with an isolated blend.
#[derive(Clone, Debug)]
pub(crate) struct BackdropRestoreGroup {
    pub(crate) origin: Offset,
    pub(crate) bounds: PixelRect,
    pub(crate) batches: Vec<DrawBatch>,
}

/// A retained layer is looked up by scene identity. Computed path masks
/// are pinned by every batch using them, including slot-table replays.
#[derive(Clone, Debug)]
pub(crate) enum RasterKey {
    Layer(usize),
    #[cfg(not(incular_d3d11))]
    Tile(Arc<TileMask>),
}

#[cfg(not(incular_d3d11))]
#[derive(Debug)]
pub(crate) struct TileMask {
    pub(crate) view: wgpu::TextureView,
    pub(crate) bind_group: wgpu::BindGroup,
    pub(crate) revision: u64,
    /// Device x, y, width and height.
    pub(crate) rect: [u32; 4],
}

#[derive(Clone, Debug)]
pub(crate) enum DrawBatch {
    Rectangles {
        clip: ClipState,
        instances: Vec<RectangleInstance>,
        bounds: BatchBounds,
    },
    Glyphs {
        /// All glyphs in this draw are already positioned in device pixels.
        /// A single affine glyph keeps the entire draw on the full stream.
        snapped: bool,
        clear: bool,
        page: u16,
        clip: ClipState,
        instances: Vec<GpuGlyphInstance>,
        /// Device coverage of every quad in `instances`, so later batches
        /// can test overlap without walking the glyphs.
        bounds: GlyphCoverage,
    },
    Images {
        table: Option<crate::image_tables::ImageTable>,
        image: ImageId,
        sampling: ImageSampling,
        clip: ClipState,
        instances: Vec<GpuImageInstance>,
        binding: ImageBinding,
        bounds: BatchBounds,
    },
    RoundedRects {
        clip: ClipState,
        gradient: Option<GradientId>,
        instances: Vec<GpuRRectInstance>,
        bounds: BatchBounds,
    },
    /// Kept as individual commands so cached geometry can interleave with all
    /// other painter operations without global pipeline reordering.
    Path {
        clip: ClipState,
        key: PathMeshKey,
        gradient: Option<GradientId>,
        instance: GpuPathInstance,
        /// Instances that join `instance` in one instanced draw, painted
        /// after it in order.
        more: Vec<GpuPathInstance>,
        filter: Option<std::sync::Arc<SourcePaintFilter>>,
        /// Device bounds of the mesh's paint, or [`BatchBounds::UNKNOWN`]
        /// for a path draws must not move past.
        bounds: BatchBounds,
    },
    StencilRRect {
        clip: ClipState,
        instance: GpuRRectInstance,
        increment: bool,
    },
    /// Draws `instance`, then `more`: sibling clips of one mesh with
    /// disjoint scissors share one mask draw (`merge_sibling_path_clips`).
    StencilPath {
        clip: ClipState,
        key: PathMeshKey,
        instance: GpuPathInstance,
        more: Vec<GpuPathInstance>,
        increment: bool,
    },
    Offscreen {
        clip: ClipState,
        layer: incular_painting::LayerId,
        instance: GpuCompositeInstance,
    },
    RetainedLayerImage {
        clip: ClipState,
        key: RasterKey,
        instance: GpuCompositeInstance,
    },
    Filtered {
        clip: ClipState,
        layer: incular_painting::LayerId,
        instance: GpuCompositeInstance,
    },
    Shadow {
        clip: ClipState,
        layer: incular_painting::LayerId,
        instance: GpuCompositeInstance,
    },
    Blend {
        clip: ClipState,
        layer: incular_painting::LayerId,
        /// Which retained texture of `layer` is the blend source.
        source: BlendSource,
        mode: BlendMode,
        instance: GpuCompositeInstance,
    },
    /// A backdrop-filter stage: at this point in painter order the
    /// destination path captures the target (or reuses a keyed capture) and
    /// filters it into the effect cache entry of `layer`. A following
    /// `Filtered` draws it, or a `Blend` restores the isolated result.
    Backdrop {
        layer: incular_painting::LayerId,
        sample: incular_painting::BackdropSample,
        op: BackdropOp,
        region: BackdropRegion,
        group: Option<Box<BackdropRestoreGroup>>,
    },
}

/// Draw batches in painter order: `prefix`, then `rest`.
///
/// A destination-reading frame is painted in segments, and each segment's
/// pass starts with the clip masks that were open where the previous one
/// ended. This names that sequence without copying the segment's batches.
#[derive(Clone, Copy)]
pub(crate) struct BatchSpan<'a> {
    prefix: &'a [DrawBatch],
    rest: &'a [DrawBatch],
}

impl<'a> BatchSpan<'a> {
    pub(crate) const fn new(prefix: &'a [DrawBatch], rest: &'a [DrawBatch]) -> Self {
        Self { prefix, rest }
    }

    /// The prefix consists entirely of masks inherited from the preceding
    /// destination segment. Color draws always come from the body.
    pub(crate) const fn body(self) -> &'a [DrawBatch] {
        self.rest
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = &'a DrawBatch> {
        self.prefix.iter().chain(self.rest)
    }

    /// `count` summed over both parts.
    pub(crate) fn count(self, count: fn(&[DrawBatch]) -> usize) -> usize {
        count(self.prefix) + count(self.rest)
    }
}

impl<'a> From<&'a [DrawBatch]> for BatchSpan<'a> {
    fn from(batches: &'a [DrawBatch]) -> Self {
        Self::new(&[], batches)
    }
}

/// The device pixels of its target a backdrop-filter stage reads and writes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BackdropRegion {
    /// What the stage's `Filtered` composite can show: the parent clip's
    /// conservative rectangle within the target.
    pub(crate) output: PixelRect,
    /// What the filter reads to produce `output`: for a blur, `output` grown
    /// by the kernel's reach and clamped to the target.
    pub(crate) input: PixelRect,
}

/// How a backdrop-filter stage filters its backdrop.
#[derive(Clone, Debug)]
pub(crate) enum BackdropOp {
    /// A Gaussian blur, sigma in logical pixels.
    Blur(PlacedGaussian),
    /// `ImageFilter.matrix`: each output device pixel shows the backdrop at
    /// this transform of its position.
    Matrix(Transform, ImageSampling),
    /// A general filter (Flutter `ImageFilter.compose`, or a colour filter
    /// used as an image filter): its stages in application order, each over
    /// the whole target.
    Chain(std::sync::Arc<[BackdropStage]>),
}

/// The target-space Gaussian, optionally with projected pass directions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedGaussian {
    pub(crate) blur: GaussianBlur,
    pub(crate) axes: Option<[[f32; 2]; 2]>,
}

impl PlacedGaussian {
    pub(crate) fn for_placement(blur: GaussianBlur, transform: Transform) -> Self {
        if let Some(blur) = blur.after_axis_aligned_placement(transform) {
            return PlacedGaussian { blur, axes: None };
        }
        let fallback = PlacedGaussian { blur, axes: None };
        let [xx, yx, xy, yy, _, _] = transform.coefficients();
        let [x, y] = [f64::from(blur.sigma_x), f64::from(blur.sigma_y)];
        let width = xx.hypot(yx);
        let height = xy.hypot(yy);
        if !width.is_finite()
            || !height.is_finite()
            || width == 0.
            || height == 0.
            || !transform.has_drawable_area()
        {
            return fallback;
        }
        // Each local Gaussian convolves along a projected basis vector. The
        // two passes remain separable in those local axes under shear.
        PlacedGaussian {
            blur: GaussianBlur::new((x * width) as f32, (y * height) as f32),
            axes: Some([
                [(xx / width) as f32, (yx / width) as f32],
                [(xy / height) as f32, (yy / height) as f32],
            ]),
        }
    }

    pub(crate) fn physical_sigma(self, scale: f32) -> [f32; 2] {
        [self.blur.sigma_x, self.blur.sigma_y].map(|sigma| normalize_sigma(sigma * scale))
    }
}

/// One stage of a [`BackdropOp::Chain`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum BackdropStage {
    /// A Gaussian blur, sigma in logical pixels.
    Blur {
        blur: PlacedGaussian,
        tile_mode: incular_painting::TileMode,
        bounds: Option<BlurMaskBounds>,
    },
    /// Each output device pixel shows its input at this transform of its
    /// position.
    Matrix(Transform, ImageSampling),
    Color(incular_painting::ColorFilter),
    Morphology {
        filter: incular_painting::Morphology,
        device_from_local: Transform,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BlurMaskBounds {
    /// Inverse of the filter's local-to-target transform, including DPR.
    pub(crate) local_from_device: Transform,
    pub(crate) rect: Rect,
}

#[derive(Clone, Copy)]
pub(crate) struct GlyphSurface {
    pub(crate) transform: Transform,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) scale: f32,
}
#[derive(Clone, Copy)]
pub(crate) struct PathPlacement {
    pub(crate) transform: Transform,
    pub(crate) scale: f32,
}
pub(crate) fn stroke_mesh_kind(stroke: Stroke, placement: PathPlacement) -> Option<PathMeshKind> {
    if !stroke.width.is_finite() || stroke.width < 0. {
        return None;
    }
    let device_linear = if stroke.width == 0. {
        let [a, b, c, d, _, _] = placement.transform.coefficients();
        let scale = f64::from(placement.scale);
        let matrix = [a * scale, b * scale, c * scale, d * scale];
        hairline_transform(matrix.map(f64::to_bits)).inverse()?;
        Some(matrix.map(|value| if value == 0. { 0 } else { value.to_bits() }))
    } else {
        None
    };
    Some(PathMeshKind::Stroke {
        width: if stroke.width == 0. {
            0
        } else {
            stroke.width.to_bits()
        },
        cap: stroke.cap,
        join: stroke.join,
        miter_limit: stroke.miter_limit.max(1.01).to_bits(),
        device_linear,
        extend_concave_fringe: false,
    })
}

pub(crate) fn fill_mesh_kind(rule: FillRule, placement: PathPlacement) -> PathMeshKind {
    let physical_scale = if placement.transform.is_translation() {
        f64::from(placement.scale)
    } else {
        let [a, b, c, d, ..] = placement.transform.to_kurbo().as_coeffs();
        f64::from(placement.scale) * a.hypot(b).max(c.hypot(d))
    };
    if physical_scale > 2. {
        PathMeshKind::DetailedFill(rule)
    } else {
        PathMeshKind::Fill(rule)
    }
}

pub(crate) fn stroke_fringe_for_placement(
    path: &Path,
    mut kind: PathMeshKind,
    placement: PathPlacement,
) -> PathMeshKind {
    // Ordinary strokes share a tessellation across transforms. The
    // extended notch fringe needs a separate mesh only for a small
    // compound polygon whose adjoining lines cannot shrink in place.
    if let PathMeshKind::Stroke {
        width,
        extend_concave_fringe,
        ..
    } = &mut kind
        && f32::from_bits(*width) >= 1.
    {
        let [a, b, c, d, ..] = placement.transform.coefficients();
        let scale = a.abs() * f64::from(placement.scale);
        let segments = path.bez_path().elements();
        if b == 0. && c == 0. && a.abs() == d.abs() && scale >= 1. && segments.len() <= 16 {
            let mut contours = 0;
            for segment in segments {
                match segment {
                    kurbo::PathEl::MoveTo(_) => contours += 1,
                    kurbo::PathEl::LineTo(_) | kurbo::PathEl::ClosePath => {}
                    _ => return kind,
                }
            }
            *extend_concave_fringe = contours > 1;
        }
    }
    kind
}

pub(crate) fn hairline_transform(bits: [u64; 4]) -> Transform {
    let [a, b, c, d] = bits.map(f64::from_bits);
    Transform::from_coefficients([a, b, c, d, 0., 0.])
}

pub(crate) fn rect_path(rect: Rect) -> Path {
    let mut builder = Path::builder();
    builder
        .move_to(rect.origin)
        .line_to(Offset::new(rect.origin.x + rect.size.width, rect.origin.y))
        .line_to(Offset::new(
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ))
        .line_to(Offset::new(rect.origin.x, rect.origin.y + rect.size.height))
        .close();
    builder.build()
}
pub(crate) fn oval_path(rect: Rect) -> Path {
    const KAPPA: f32 = 0.552_284_8;
    let rx = rect.size.width * 0.5;
    let ry = rect.size.height * 0.5;
    let cx = rect.origin.x + rx;
    let cy = rect.origin.y + ry;
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(cx + rx, cy))
        .cubic_to(
            Offset::new(cx + rx, cy + KAPPA * ry),
            Offset::new(cx + KAPPA * rx, cy + ry),
            Offset::new(cx, cy + ry),
        )
        .cubic_to(
            Offset::new(cx - KAPPA * rx, cy + ry),
            Offset::new(cx - rx, cy + KAPPA * ry),
            Offset::new(cx - rx, cy),
        )
        .cubic_to(
            Offset::new(cx - rx, cy - KAPPA * ry),
            Offset::new(cx - KAPPA * rx, cy - ry),
            Offset::new(cx, cy - ry),
        )
        .cubic_to(
            Offset::new(cx + KAPPA * rx, cy - ry),
            Offset::new(cx + rx, cy - KAPPA * ry),
            Offset::new(cx + rx, cy),
        )
        .close();
    builder.build()
}
/// Maximum distance from a stroke center line as a factor of its half-width.
pub(crate) fn stroke_reach_factor(cap: LineCap, join: LineJoin, miter_limit: f32) -> f32 {
    let join_reach = match join {
        LineJoin::Miter => miter_limit.max(1.01),
        LineJoin::Round | LineJoin::Bevel => 1.,
    };
    let cap_reach = match cap {
        LineCap::Square => std::f32::consts::SQRT_2,
        LineCap::Butt | LineCap::Round => 1.,
    };
    join_reach.max(cap_reach)
}

/// How far a mesh of `kind` reaches past its path's geometric bounds, in
/// path units. A stroke covers half its width on each side, more at miter
/// joins and square caps; culling the raw bounds would drop a straight
/// line, whose bounds have zero area, although its stroke has area.
pub(crate) fn mesh_bounds_outset(kind: PathMeshKind) -> f32 {
    match kind {
        PathMeshKind::Fill(_)
        | PathMeshKind::DetailedFill(_)
        | PathMeshKind::HardEdgeRect
        | PathMeshKind::VertexList => 0.,
        PathMeshKind::Stroke {
            width,
            cap,
            join,
            miter_limit,
            device_linear,
            ..
        } => {
            let half = if let Some(matrix) = device_linear {
                hairline_transform(matrix).inverse().map_or(0., |inverse| {
                    let [a, b, c, d, _, _] = inverse.coefficients();
                    ((a.abs() + c.abs()).max(b.abs() + d.abs()) * 0.5) as f32
                })
            } else {
                f32::from_bits(width) * 0.5
            };
            half * stroke_reach_factor(cap, join, f32::from_bits(miter_limit))
        }
    }
}
/// Whether a path mesh of `kind` can touch the clip. The bounds include
/// the stroke's reach ([`mesh_bounds_outset`]) and one logical pixel for
/// the antialiasing fringe.
pub(crate) fn path_visible(
    path: &Path,
    kind: PathMeshKind,
    placement: PathPlacement,
    clip: ClipState,
) -> bool {
    let Some(bounds) = path.tight_bounds() else {
        return false;
    };
    let outset = mesh_bounds_outset(kind);
    let Some(expanded) = Size::maybe_new(
        bounds.size.width + outset * 2.,
        bounds.size.height + outset * 2.,
    ) else {
        // An extreme transform still cannot be rejected on raw path bounds.
        return clip != ClipState::Empty;
    };
    let bounds = Rect::from_origin_size(
        Offset::new(bounds.origin.x - outset, bounds.origin.y - outset),
        expanded,
    );
    let mut world = placement.transform.transform_rect_bbox(bounds);
    let fringe = if matches!(
        kind,
        PathMeshKind::Stroke {
            device_linear: Some(_),
            ..
        }
    ) {
        // Under a fractional device scale a hairline's fringe can extend
        // past one logical pixel, including inside a clipped offscreen group.
        1. / placement.scale
    } else {
        1.
    };
    world.origin.x -= fringe;
    world.origin.y -= fringe;
    world.size.width += fringe * 2.;
    world.size.height += fringe * 2.;
    match clip {
        ClipState::Unbounded => true,
        ClipState::Rect(clip) => intersect_rect(world, clip.rect).is_some(),
        ClipState::Stencil { rect, .. } => {
            rect.is_none_or(|clip| intersect_rect(world, clip.rect).is_some())
        }
        ClipState::Empty => false,
    }
}
pub(crate) fn stencil_depth(clip: ClipState) -> u8 {
    match clip {
        ClipState::Stencil { depth, .. } => depth,
        _ => 0,
    }
}
pub(crate) fn with_stencil_depth(clip: ClipState, depth: u8) -> ClipState {
    match clip {
        ClipState::Unbounded => ClipState::Stencil { rect: None, depth },
        ClipState::Rect(rect) => ClipState::Stencil {
            rect: Some(rect),
            depth,
        },
        ClipState::Stencil { rect, .. } => ClipState::Stencil { rect, depth },
        ClipState::Empty => ClipState::Empty,
    }
}
pub(crate) fn intersect_clip_with_rect(clip: ClipState, next: ClipRect) -> ClipState {
    match clip {
        ClipState::Unbounded => ClipState::Rect(next),
        ClipState::Rect(current) => current
            .intersect(next)
            .map(ClipState::Rect)
            .unwrap_or(ClipState::Empty),
        ClipState::Stencil { rect: None, depth } => ClipState::Stencil {
            rect: Some(next),
            depth,
        },
        ClipState::Stencil {
            rect: Some(current),
            depth,
        } => current
            .intersect(next)
            .map(|rect| ClipState::Stencil {
                rect: Some(rect),
                depth,
            })
            .unwrap_or(ClipState::Empty),
        ClipState::Empty => ClipState::Empty,
    }
}

pub(crate) fn batches_have_content(batches: &[DrawBatch]) -> bool {
    batches.iter().any(|batch| match batch {
        DrawBatch::Rectangles {
            clip, instances, ..
        } if *clip != ClipState::Empty => !instances.is_empty(),
        DrawBatch::RoundedRects {
            clip, instances, ..
        } if *clip != ClipState::Empty => !instances.is_empty(),
        DrawBatch::Glyphs {
            clip, instances, ..
        } if *clip != ClipState::Empty => !instances.is_empty(),
        DrawBatch::Images {
            clip, instances, ..
        } if *clip != ClipState::Empty => !instances.is_empty(),
        DrawBatch::Path { clip, .. }
        | DrawBatch::Offscreen { clip, .. }
        | DrawBatch::RetainedLayerImage { clip, .. }
        | DrawBatch::Filtered { clip, .. }
        | DrawBatch::Shadow { clip, .. }
        | DrawBatch::Blend { clip, .. }
            if *clip != ClipState::Empty =>
        {
            true
        }
        // Stencil increment/decrement batches are only clip setup; they
        // become useful when paired with actual content above.
        _ => false,
    })
}
pub(crate) fn count_rectangles(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .map(|batch| match batch {
            DrawBatch::Rectangles {
                clip, instances, ..
            } if *clip != ClipState::Empty => instances.len(),
            _ => 0,
        })
        .sum()
}
pub(crate) fn count_images(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .map(|batch| match batch {
            DrawBatch::Images {
                clip, instances, ..
            } if *clip != ClipState::Empty => instances.len(),
            _ => 0,
        })
        .sum()
}
pub(crate) fn count_rounded(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .map(|batch| match batch {
            DrawBatch::RoundedRects {
                clip, instances, ..
            } if *clip != ClipState::Empty => instances.len(),
            DrawBatch::StencilRRect { clip, .. } if *clip != ClipState::Empty => 1,
            _ => 0,
        })
        .sum()
}
pub(crate) fn count_paths(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .map(|batch| match batch {
            DrawBatch::Path { clip, more, .. } if *clip != ClipState::Empty => 1 + more.len(),
            DrawBatch::StencilPath { clip, more, .. } if *clip != ClipState::Empty => {
                1 + more.len()
            }
            _ => 0,
        })
        .sum()
}
pub(crate) fn count_composites(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .filter(|batch| {
            matches!(
                batch,
                    DrawBatch::Offscreen { clip, .. }
                    | DrawBatch::RetainedLayerImage { clip, .. }
                    | DrawBatch::Filtered { clip, .. }
                    | DrawBatch::Shadow { clip, .. }
                    | DrawBatch::Blend { clip, .. }
                    if *clip != ClipState::Empty
            )
        })
        .map(|batch| match batch {
            DrawBatch::Blend { source, .. } => source.instance_count(),
            _ => 1,
        })
        .sum()
}
/// The downsample factor a Gaussian blur of `sigma_physical` device pixels
/// runs at: Impeller's `GaussianBlurFilterContents::CalculateScale`. Up to
/// [`BLUR_TARGET_SIGMA`] it blurs at full resolution; above, at the
/// power-of-two scale nearest `BLUR_TARGET_SIGMA / sigma`, at most 1/16,
/// keeping 1/8 over 1/16 while that kernel stays narrow enough not to
/// shimmer. The pass then runs at an effective sigma near the target.
#[must_use]
pub(crate) fn choose_blur_downsample_factor(sigma_physical: f32) -> u32 {
    let sigma = normalize_sigma(sigma_physical);
    if sigma <= BLUR_TARGET_SIGMA {
        return 1;
    }
    let min_exponent = -(MAX_BLUR_DOWNSAMPLE.ilog2() as f32);
    let exponent = (BLUR_TARGET_SIGMA / sigma).log2().round().max(min_exponent);
    let mut scale = exponent.exp2();
    if scale < 0.125 {
        let coarser = (exponent + 1.).exp2();
        // Impeller's `CalculateBlurRadius`: (sigma - 0.5) * sqrt(3).
        let radius = (sigma - 0.5) * 3_f32.sqrt();
        let kernel_width = (radius * coarser).round() as i32 * 2 + 1;
        if kernel_width <= EIGHTH_DOWNSAMPLE_KERNEL_WIDTH_MAX {
            scale = coarser;
        }
    }
    ((1. / scale).round() as u32).clamp(1, MAX_BLUR_DOWNSAMPLE)
}

/// How far, in device pixels of the blurred image, a blur of
/// `sigma_physical` run at `downsample_factor` reads around an output
/// pixel: the 3-sigma kernel, plus the box downsample and bilinear
/// upsample footprints and the low-resolution kernel's rounding.
#[must_use]
pub(crate) fn blur_read_margin(sigma_physical: f32, downsample_factor: u32) -> u32 {
    let sigma = normalize_sigma(sigma_physical);
    if sigma <= f32::EPSILON {
        return 0;
    }
    let kernel = (3. * sigma)
        .ceil()
        .min(MAX_BLUR_RADIUS as f32 * downsample_factor as f32);
    let margin = kernel as u32;
    if downsample_factor > 1 {
        margin + 2 * downsample_factor
    } else {
        margin.max(1)
    }
}

/// Support of a directional pass, including its prefilter and bilinear taps.
pub(crate) fn directional_blur_margin(sigma: f32, axis: [f32; 2], step: u32) -> [u32; 2] {
    let radius = blur_read_margin(sigma, step);
    axis.map(|component| {
        if radius == 0 || component == 0. {
            0
        } else {
            (component.abs() * radius as f32).ceil() as u32 + 1
        }
    })
}

/// A rectangle of device pixels in a render target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl PixelRect {
    pub(crate) const fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    pub(crate) const fn right(self) -> u32 {
        self.x + self.width
    }

    pub(crate) const fn bottom(self) -> u32 {
        self.y + self.height
    }

    pub(crate) const fn area(self) -> u64 {
        self.width as u64 * self.height as u64
    }

    pub(crate) const fn touches(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// The smallest rectangle containing both.
    pub(crate) fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    /// Grown by `margin_x` and `margin_y` on each side, the near edge
    /// rounded out to a multiple of `align`, and clamped to a
    /// `width` x `height` target.
    pub(crate) fn expanded(
        self,
        margin_x: u32,
        margin_y: u32,
        align: u32,
        width: u32,
        height: u32,
    ) -> Self {
        let align = align.max(1);
        let x = self.x.saturating_sub(margin_x) / align * align;
        let y = self.y.saturating_sub(margin_y) / align * align;
        let right = self.right().saturating_add(margin_x).min(width);
        let bottom = self.bottom().saturating_add(margin_y).min(height);
        Self {
            x,
            y,
            width: right.saturating_sub(x),
            height: bottom.saturating_sub(y),
        }
    }
}

/// The device pixels of a `width` x `height` target that `clip` can show,
/// rounded out as the scissor is: the clip's conservative rectangle, or the
/// whole target when the clip has none (Flutter's backdrop coverage hint).
/// `None` when the clip shows nothing.
#[must_use]
pub(crate) fn clip_device_region(
    clip: ClipState,
    scale: f32,
    width: u32,
    height: u32,
) -> Option<PixelRect> {
    let rect = match clip {
        ClipState::Empty => return None,
        ClipState::Unbounded | ClipState::Stencil { rect: None, .. } => {
            return (width > 0 && height > 0).then_some(PixelRect::full(width, height));
        }
        ClipState::Rect(clip)
        | ClipState::Stencil {
            rect: Some(clip), ..
        } => clip.rect,
    };
    let edge = |value: f32, round: fn(f32) -> f32, limit: u32| {
        let value = round(value * scale);
        if value.is_nan() {
            0
        } else {
            value.clamp(0., limit as f32) as u32
        }
    };
    let x0 = edge(rect.origin.x, f32::floor, width);
    let y0 = edge(rect.origin.y, f32::floor, height);
    let x1 = edge(rect.origin.x + rect.size.width, f32::ceil, width);
    let y1 = edge(rect.origin.y + rect.size.height, f32::ceil, height);
    (x1 > x0 && y1 > y0).then_some(PixelRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}
#[must_use]
pub(crate) fn quantize_blur_sigma(sigma: f32) -> f32 {
    let sigma = normalize_sigma(sigma);
    if sigma <= f32::EPSILON {
        return 0.;
    }
    (sigma / BLUR_KERNEL_QUANTUM).round() * BLUR_KERNEL_QUANTUM
}
/// Whether every edge of `rect` lands on a device pixel boundary, so the
/// unantialiased rectangle pipeline paints it exactly.
pub(crate) fn device_pixel_aligned(rect: Rect, scale: f32) -> bool {
    let aligned = |value: f32| {
        let device = value * scale;
        (device - device.round()).abs() <= 1e-3
    };
    aligned(rect.origin.x)
        && aligned(rect.origin.y)
        && aligned(rect.origin.x + rect.size.width)
        && aligned(rect.origin.y + rect.size.height)
}

/// Batches a new draw looks back through for a batch it can join.
const LOOKBACK: usize = 4;

/// Device pixels each kind's paint may reach past its quad bounds, with a
/// margin for filtering. Two draws whose bounds are further apart than the
/// sum of their fringes share no pixel.
const RECT_FRINGE: f32 = 1.;
const GLYPH_FRINGE: f32 = 1.;
/// Antialiased image edges reach a pixel past the quad.
const IMAGE_FRINGE: f32 = 2.;
/// The analytic rounded-rectangle quad's fringe reaches two device pixels
/// past its rectangle.
const RRECT_FRINGE: f32 = 2.;
/// A path mesh's antialiasing fringe, for the meshes that get bounds
/// (`BatchBounds` on [`DrawBatch::Path`]): two device pixels, plus one.
pub(crate) const PATH_FRINGE: f32 = 3.;

/// The index of the batch, among the last [`LOOKBACK`] draws, that a draw
/// with device `bounds` and `fringe` moving with `slot` joins: the first
/// one `joins` accepts, provided every batch after it is one the draw may
/// move ahead of.
///
/// Rows of a list paint background, icon, label, background, icon, label.
/// A draw that touches nothing painted since a batch of its kind paints
/// the same pixels in that batch as at the end, so each row's draws join
/// the first row's batches and a list of any length costs one draw per
/// kind.
pub(crate) fn joined_batch(
    batches: &[DrawBatch],
    bounds: [f32; 4],
    fringe: f32,
    slot: u32,
    joins: impl Fn(&DrawBatch) -> bool,
) -> Option<usize> {
    for (index, batch) in batches.iter().enumerate().rev().take(LOOKBACK) {
        if joins(batch) {
            return Some(index);
        }
        if !passable(batch, bounds, fringe, slot) {
            return None;
        }
    }
    None
}

/// CPU ordering barrier for transform-table entries. The shader reads
/// the low sixteen bits as the uniform index. A future downscale can close
/// any gap between antialiased fringes, even within a single slot.
pub(crate) const AFFINE_SLOT: u32 = 1 << 16;

/// Whether a draw with device `bounds` and `fringe` moving with `slot` may
/// be painted before `batch`: they share no pixel and stay where they are
/// relative to each other. Only plain draws qualify; anything that
/// changes state (clip masks, layers, effects) keeps its place.
fn passable(batch: &DrawBatch, bounds: [f32; 4], fringe: f32, slot: u32) -> bool {
    if slot & AFFINE_SLOT != 0 || !bounds.iter().all(|edge| edge.is_finite()) {
        return false;
    }
    match batch {
        DrawBatch::Glyphs {
            bounds: coverage,
            instances,
            ..
        } => same_slot(instances, slot) && !coverage.touches(bounds, fringe + GLYPH_FRINGE),
        DrawBatch::Rectangles { bounds: quads, .. } => {
            quads.clear_of(bounds, fringe + RECT_FRINGE, slot)
        }
        DrawBatch::Images { bounds: quads, .. } => {
            quads.clear_of(bounds, fringe + IMAGE_FRINGE, slot)
        }
        DrawBatch::RoundedRects { bounds: quads, .. } => {
            quads.clear_of(bounds, fringe + RRECT_FRINGE, slot)
        }
        DrawBatch::Path { bounds: mesh, .. } => mesh.clear_of(bounds, fringe + PATH_FRINGE, slot),
        _ => false,
    }
}

/// Device coverage of a quad or mesh batch and the slot it moves with,
/// so later draws can test whether they may be painted ahead of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BatchBounds {
    // The current row and the union of everything preceding it. A single
    // box would cover the still-empty cells as soon as row two begins.
    row: [f32; 4],
    prior: Option<[f32; 4]>,
    /// The slot every quad moves with; `None` when they differ.
    slot: Option<u32>,
}

impl BatchBounds {
    /// Bounds nothing may move past.
    pub(crate) const UNKNOWN: Self = Self {
        prior: None,
        row: [
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::INFINITY,
        ],
        slot: None,
    };

    pub(crate) fn new(rect: [f32; 4], slot: u32) -> Self {
        if !rect.iter().all(|edge| edge.is_finite()) {
            return Self::UNKNOWN;
        }
        Self {
            row: rect,
            prior: None,
            slot: Some(slot),
        }
    }

    pub(crate) fn add(&mut self, rect: [f32; 4], slot: u32) {
        self.extend(&Self::new(rect, slot));
    }

    pub(crate) fn extend(&mut self, other: &Self) {
        if self.slot.is_none() || self.slot != other.slot {
            *self = Self::UNKNOWN;
            return;
        }
        // Cached pictures can append multiple rows at once. Cover their
        // earlier rows too, even if they intersect the current one.
        if let Some(prior) = other.prior {
            self.cover_prior(prior);
        }
        if other.row[1] >= self.row[3] || other.row[3] <= self.row[1] {
            self.cover_prior(self.row);
            self.row = other.row;
        } else {
            self.row = union_bounds(self.row, other.row);
        }
    }

    fn cover_prior(&mut self, rect: [f32; 4]) {
        self.prior = Some(self.prior.map_or(rect, |old| union_bounds(old, rect)));
    }

    // A hard-rectangle batch has only static geometry. Include every
    // preceding row in the proof, not just the most recent row.
    fn inside_scissor(&self, scissor: [f32; 4]) -> bool {
        self.slot == Some(0)
            && inside_hard_scissor(self.row, scissor)
            && self
                .prior
                .is_none_or(|prior| inside_hard_scissor(prior, scissor))
    }

    fn clear_of(&self, bounds: [f32; 4], pad: f32, slot: u32) -> bool {
        self.slot == Some(slot)
            && !bounds_within(bounds, self.row, pad)
            && self
                .prior
                .is_none_or(|prior| !bounds_within(bounds, prior, pad))
    }
}

// One full device-pixel guard handles vertex/scale rounding and proves no
// sample can have been rejected by the old scissor. The target's own
// clipping still applies; neither soft nor stencil clips qualify.
fn inside_hard_scissor(bounds: [f32; 4], scissor: [f32; 4]) -> bool {
    bounds.iter().chain(&scissor).all(|v| v.is_finite())
        && bounds[0] < bounds[2]
        && bounds[1] < bounds[3]
        && bounds[0] >= scissor[0] + 1.
        && bounds[1] >= scissor[1] + 1.
        && bounds[2] <= scissor[2] - 1.
        && bounds[3] <= scissor[3] - 1.
}

fn hard_scissor(rect: Rect, scale: f32) -> [f32; 4] {
    let [l, t, r, b] = rect_device_bounds(rect, scale);
    [l.floor(), t.floor(), r.ceil(), b.ceil()]
}

fn common_hard_clip(
    old: ClipState,
    next: ClipState,
    old_bounds: &BatchBounds,
    next_bounds: [f32; 4],
    scale: f32,
) -> Option<ClipState> {
    let (
        ClipState::Rect(ClipRect { rect: a, soft: 0 }),
        ClipState::Rect(ClipRect { rect: b, soft: 0 }),
    ) = (old, next)
    else {
        return None;
    };
    if !old_bounds.inside_scissor(hard_scissor(a, scale))
        || !inside_hard_scissor(next_bounds, hard_scissor(b, scale))
    {
        return None;
    }
    let left = a.origin.x.min(b.origin.x);
    let top = a.origin.y.min(b.origin.y);
    let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    let common = Rect::from_origin_size(
        Offset::new(left, top),
        Size::maybe_new(right - left, bottom - top)?,
    );
    // Recheck the chosen scissor after f32 union arithmetic. It must
    // contain all the original samples, not merely both logical origins.
    let scissor = hard_scissor(common, scale);
    (old_bounds.inside_scissor(scissor) && inside_hard_scissor(next_bounds, scissor))
        .then_some(ClipState::Rect(ClipRect::hard(common)))
}

/// Appends a pixel-aligned rectangle (logical `instance.rect`, `scale`
/// physical pixels per logical pixel), joining an earlier rectangle batch
/// under `clip` when it may move ahead of the batches since
/// ([`joined_batch`]). Hard rectangles never sit in a slot.
pub(crate) fn append_rectangle(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    instance: RectangleInstance,
    scale: f32,
) {
    let device = rect_device_bounds(instance.rect, scale);
    // Only consecutive otherwise compatible rectangles qualify; never
    // reorder across intervening draws when the clip is widened.
    if let Some(DrawBatch::Rectangles {
        clip: old,
        instances,
        bounds,
    }) = batches.last_mut()
        && *old != clip
        && let Some(common) = common_hard_clip(*old, clip, bounds, device, scale)
    {
        *old = common;
        bounds.add(device, 0);
        instances.push(instance);
        return;
    }
    let joined = joined_batch(
        batches,
        device,
        RECT_FRINGE,
        0,
        |batch| matches!(batch, DrawBatch::Rectangles { clip: old, .. } if *old == clip),
    );
    if let Some(DrawBatch::Rectangles {
        instances, bounds, ..
    }) = joined.map(|index| &mut batches[index])
    {
        bounds.add(device, 0);
        instances.push(instance);
    } else {
        batches.push(DrawBatch::Rectangles {
            clip,
            instances: crate::batch_vecs::rectangles(instance),
            bounds: BatchBounds::new(device, 0),
        });
    }
}
pub(crate) fn append_glyph(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    clear: bool,
    page: u16,
    instance: GpuGlyphInstance,
) {
    let joins = |batch: &DrawBatch| {
        matches!(
            batch,
            DrawBatch::Glyphs {
                clear: old_clear,
                page: old_page,
                clip: old_clip,
                instances,
                ..
            } if *old_page == page
                && *old_clip == clip
                && *old_clear == clear
                // Each text batch moves with one slot.
                && same_slot(instances, instance.draw_slot())
        )
    };
    let device = glyph_bounds(&instance);
    // Most glyphs continue the run before them: try the last batch before
    // looking further back.
    let joined = if batches.last().is_some_and(joins) {
        Some(batches.len() - 1)
    } else {
        joined_batch(batches, device, GLYPH_FRINGE, instance.draw_slot(), joins)
    };
    let snapped = instance.flags & 1 != 0;
    if let Some(DrawBatch::Glyphs {
        instances,
        bounds,
        snapped: all_snapped,
        ..
    }) = joined.map(|index| &mut batches[index])
    {
        *all_snapped &= snapped;
        bounds.add(device);
        instances.push(instance);
    } else {
        batches.push(DrawBatch::Glyphs {
            snapped,
            clear,
            page,
            clip,
            bounds: GlyphCoverage::new(device),
            instances: crate::batch_vecs::glyphs(instance),
        });
    }
}
/// Adds an image draw to the last batch it can join. `image` names the
/// pixels, so equal names and filters mean equal bindings; `make_binding`
/// runs for a new batch only.
pub(crate) fn append_image(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    image: ImageId,
    sampling: ImageSampling,
    instance: GpuImageInstance,
    filter_params: Option<GpuImageColorParams>,
    make_binding: impl FnOnce() -> Option<ImageBinding>,
) {
    let device = quad_bounds(instance.rect, instance.affine, &instance.translation);
    let joined = joined_batch(
        batches,
        device,
        IMAGE_FRINGE,
        instance.draw_slot(),
        |batch| {
            matches!(
                batch,
                DrawBatch::Images {
                    table: None,
                    image: old_image,
                    sampling: old_sampling,
                    clip: old_clip,
                    binding,
                    ..
                } if *old_image == image
                    && *old_sampling == sampling
                    && *old_clip == clip
                    && binding.filter() == filter_params.as_ref()
            )
        },
    );
    if let Some(DrawBatch::Images {
        instances, bounds, ..
    }) = joined.map(|index| &mut batches[index])
    {
        bounds.add(device, instance.draw_slot());
        instances.push(instance);
    } else {
        let Some(binding) = make_binding() else {
            return;
        };
        batches.push(DrawBatch::Images {
            table: None,
            image,
            sampling,
            clip,
            instances: crate::batch_vecs::images(instance),
            binding,
            bounds: BatchBounds::new(device, instance.draw_slot()),
        });
    }
}
/// Whether the rounded-rectangle shader would take its square path for
/// `instance`: no corner has a radius.
pub(crate) fn is_square_rect(instance: &GpuRRectInstance) -> bool {
    instance.radii == [0.; 4]
}

/// Bytes a rounded-rectangle batch of `len` instances takes in the instance
/// stream: solid batches (no gradient) upload [`GpuSolidRRectInstance`]s.
pub(crate) const fn rrect_batch_bytes(gradient: Option<GradientId>, len: usize) -> u64 {
    let stride = if gradient.is_none() {
        std::mem::size_of::<GpuSolidRRectInstance>()
    } else {
        std::mem::size_of::<GpuRRectInstance>()
    };
    (len * stride) as u64
}

/// Whether the glyphs of a text batch move with `slot`. A draw only moves
/// past text that stays where it is relative to the draw.
pub(crate) fn same_slot(glyphs: &[GpuGlyphInstance], slot: u32) -> bool {
    glyphs
        .first()
        .is_some_and(|glyph| glyph.draw_slot() == slot)
}

/// Whether `instance` leaves its target unchanged: a solid fill whose colour
/// is fully transparent, drawn source-over.
pub(crate) fn rrect_is_invisible(instance: &GpuRRectInstance) -> bool {
    instance.options[0] == 0. && instance.color[3] == 0
}

pub(crate) fn append_rrect(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    gradient: Option<GradientId>,
    instance: GpuRRectInstance,
) {
    if rrect_is_invisible(&instance) {
        return;
    }
    let device = quad_bounds(instance.rect, instance.affine, &instance.translation);
    let joined = joined_batch(
        batches,
        device,
        RRECT_FRINGE,
        instance.draw_slot(),
        |batch| {
            matches!(
                batch,
                DrawBatch::RoundedRects {
                    clip: old,
                    gradient: old_gradient,
                    ..
                } if *old == clip && *old_gradient == gradient
            )
        },
    );
    if let Some(DrawBatch::RoundedRects {
        instances, bounds, ..
    }) = joined.map(|index| &mut batches[index])
    {
        bounds.add(device, instance.draw_slot());
        instances.push(instance);
    } else {
        batches.push(DrawBatch::RoundedRects {
            clip,
            gradient,
            instances: crate::batch_vecs::rrects(instance),
            bounds: BatchBounds::new(device, instance.draw_slot()),
        });
    }
}
pub(crate) fn gradient_id(brush: &Brush) -> Option<GradientId> {
    match brush {
        Brush::Solid(_) => None,
        Brush::LinearGradient(g) => Some(g.stops.id()),
        Brush::RadialGradient(g) => Some(g.stops.id()),
        Brush::SweepGradient(g) => Some(g.stops.id()),
    }
}
pub(crate) fn brush_has_repeated_offsets(brush: &Brush) -> bool {
    match brush {
        Brush::Solid(_) => false,
        Brush::LinearGradient(g) => g.stops.has_repeated_offsets(),
        Brush::RadialGradient(g) => g.stops.has_repeated_offsets(),
        Brush::SweepGradient(g) => g.stops.has_repeated_offsets(),
    }
}
/// The shader's gradient kind and `gradient_ext`: tile mode plus the
/// scaled focal circle (conical) or inverse rotation basis (bounded sweep).
fn gradient_kind_and_ext(brush: &Brush, scale: f32) -> (f32, [f32; 4]) {
    match brush {
        Brush::Solid(_) => (0., [0.; 4]),
        Brush::LinearGradient(g) => (1., [g.tile_mode.shader_code(), 0., 0., 0.]),
        Brush::RadialGradient(g) if g.is_focal() => {
            let focal = g.focal.unwrap_or(g.center);
            (
                4.,
                [
                    g.tile_mode.shader_code(),
                    focal.x * scale,
                    focal.y * scale,
                    g.focal_radius.max(0.) * scale,
                ],
            )
        }
        Brush::RadialGradient(g) => (2., [g.tile_mode.shader_code(), 0., 0., 0.]),
        Brush::SweepGradient(g) if g.end_angle.is_some() => {
            let (sin, cos) = g.rotation.sin_cos();
            (5., [g.tile_mode.shader_code(), cos, sin, 0.])
        }
        Brush::SweepGradient(g) => (3., [g.tile_mode.shader_code(), 0., 0., 0.]),
    }
}
pub(crate) fn path_paint(brush: &Brush) -> (Color, [f32; 4], [f32; 4], [f32; 4]) {
    let (kind, ext) = gradient_kind_and_ext(brush, 1.);
    let (color, gradient) = match brush {
        Brush::Solid(color) => (*color, [0.; 4]),
        Brush::LinearGradient(g) => (Color::TRANSPARENT, [g.start.x, g.start.y, g.end.x, g.end.y]),
        Brush::RadialGradient(g) => (
            Color::TRANSPARENT,
            [g.center.x, g.center.y, g.radius.max(0.), 0.],
        ),
        Brush::SweepGradient(g) => (
            Color::TRANSPARENT,
            [
                g.center.x,
                g.center.y,
                g.start_angle,
                g.end_angle.unwrap_or(0.),
            ],
        ),
    };
    (color, gradient, [kind, 0., 0., 0.], ext)
}
pub(crate) fn clip_path_instance(
    transform: Transform,
    scale: f32,
    width: f32,
    height: f32,
) -> GpuPathInstance {
    let (affine, translation) = physical_affine(transform, scale);
    GpuPathInstance {
        slot: 0,
        affine,
        translation,
        extent: target_extent(width, height),
        edge: [0.; 3],
        color: [0; 4],
        gradient: [0.; 4],
        options: [0.; 4],
        gradient_ext: [0.; 4],
    }
}

// Slopes use 16.16 precision; short edges use a quantized reciprocal
// before multiplication. Both directions are prepared on the CPU.
pub(crate) fn convex_edge_ratio(numerator: i64, denominator: i64) -> i64 {
    let magnitude = denominator.abs();
    if (8..1024).contains(&magnitude) && numerator.abs() < 131072 {
        let reciprocal = ((1 << 22) / magnitude) * denominator.signum();
        (numerator * reciprocal) >> 6
    } else {
        (numerator << 16) / denominator
    }
}

/// The pinned Canvas converts device points to single precision
/// before quantizing edges. Round once at that boundary: a tiny
/// affine residue below a lattice edge must not move its phase.
fn canvas_scan_point(point: kurbo::Point, affine: kurbo::Affine, scale: f64) -> kurbo::Point {
    let p = affine * point;
    kurbo::Point::new(
        f64::from((p.x * scale) as f32),
        f64::from((p.y * scale) as f32),
    )
}

/// Reuse the path's device scan conversion for opaque affine rectangles,
/// without constructing a path or changing axis-aligned fill batching.
pub(crate) fn convex_rectangle_instance(
    rect: Rect,
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<GpuPathInstance> {
    if color.alpha != 255 || rect.size.width <= 0. || rect.size.height <= 0. {
        return None;
    }
    let affine = placement.transform.to_kurbo();
    let [a, b, c, d, ..] = affine.as_coeffs();
    if (b == 0. && c == 0.) || (a == 0. && d == 0.) {
        return None;
    }
    let x = f64::from(rect.origin.x);
    let y = f64::from(rect.origin.y);
    let right = x + f64::from(rect.size.width);
    let bottom = y + f64::from(rect.size.height);
    let scale = f64::from(placement.scale);
    scissored_convex_solid_instance(
        [(x, y), (right, y), (right, bottom), (x, bottom)]
            .map(|point| canvas_scan_point(kurbo::Point::from(point), affine, scale)),
        4,
        color,
        surface,
        clip,
        placement.scale,
    )
}

/// An opaque hard rectangle follows the same fixed-point row crossings
/// as a hard image quad. Keep axis-aligned rectangles on their batch path.
pub(crate) fn hard_convex_rectangle_instance(
    rect: Rect,
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<GpuPathInstance> {
    if rect.size.width <= 0. || rect.size.height <= 0. {
        return None;
    }
    let left = f64::from(rect.origin.x);
    let top = f64::from(rect.origin.y);
    let right = left + f64::from(rect.size.width);
    let bottom = top + f64::from(rect.size.height);
    let corners = [
        kurbo::Point::new(left, top),
        kurbo::Point::new(right, top),
        kurbo::Point::new(right, bottom),
        kurbo::Point::new(left, bottom),
    ];
    hard_convex_quad_instance(corners, color, placement, surface, clip)
}

pub(crate) fn hard_convex_path_instance(
    path: &Path,
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<GpuPathInstance> {
    use kurbo::PathEl::{ClosePath, LineTo, MoveTo};
    match path.bez_path().elements() {
        [MoveTo(a), LineTo(b), LineTo(c), LineTo(d)]
        | [MoveTo(a), LineTo(b), LineTo(c), LineTo(d), ClosePath] => {
            hard_convex_quad_instance([*a, *b, *c, *d], color, placement, surface, clip)
        }
        _ => None,
    }
}

fn hard_convex_quad_instance(
    corners: [kurbo::Point; 4],
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<GpuPathInstance> {
    if color.alpha != 255 || preserves_device_axes(placement.transform) {
        return None;
    }
    let affine = placement.transform.to_kurbo();
    let scale = f64::from(placement.scale);
    let clip_rect = match clip {
        ClipState::Unbounded => None,
        ClipState::Rect(clip)
        | ClipState::Stencil {
            rect: Some(clip), ..
        } => Some(clip.rect),
        ClipState::Stencil { rect: None, .. } => None,
        ClipState::Empty => return None,
    };
    let mut corners = corners.map(|p| canvas_scan_point(p, affine, scale));
    let mut lo = corners[0];
    let mut hi = lo;
    for point in &mut corners {
        if !point.is_finite()
            || point.x < 0.
            || point.y < 0.
            || point.x > f64::from(surface[0]).min(16384.)
            || point.y > f64::from(surface[1]).min(16384.)
        {
            return None;
        }
        if let Some(rect) = clip_rect {
            let left = f64::from(rect.origin.x) * scale;
            let top = f64::from(rect.origin.y) * scale;
            if point.x < left
                || point.y < top
                || point.x > left + f64::from(rect.size.width) * scale
                || point.y > top + f64::from(rect.size.height) * scale
            {
                return None;
            }
        }
        lo.x = lo.x.min(point.x);
        lo.y = lo.y.min(point.y);
        hi.x = hi.x.max(point.x);
        hi.y = hi.y.max(point.y);
        point.x = (point.x * 64.).trunc() / 64.;
        point.y = (point.y * 64.).trunc() / 64.;
    }
    let bounds = kurbo::Vec2::new(hi.x.ceil() - lo.x.floor(), hi.y.ceil() - lo.y.floor());
    if bounds.x > 480. || bounds.y > 480. {
        return None;
    }
    let winding = (corners[1] - corners[0]).cross(corners[2] - corners[1]);
    if winding < 0. {
        corners.reverse();
    }
    let mut has_diagonal = false;
    let mut slopes = [0.; 4];
    for (i, slope) in slopes.iter_mut().enumerate() {
        let edge = corners[(i + 1) % 4] - corners[i];
        let next = corners[(i + 2) % 4] - corners[(i + 1) % 4];
        if edge.cross(next) < 1. {
            return None;
        }
        has_diagonal |= edge.x.abs() >= 0.25 && edge.y.abs() >= 0.25;
        let delta = if edge.y < 0. { -edge } else { edge };
        if delta.y > 0. {
            let dx = (delta.x * 64.) as i64;
            let dy = (delta.y * 64.) as i64;
            *slope = ((dx << 16) / dy) as f32 / 65536.;
        }
    }
    let [a, b, c, d] = corners;
    let twice_area = (b - a).cross(c - a) + (c - a).cross(d - a);
    if !has_diagonal || bounds.x * bounds.y > 2. * twice_area {
        return None;
    }
    Some(GpuPathInstance {
        slot: 0,
        affine: [bounds.x as f32, 0., 0., bounds.y as f32],
        translation: [
            lo.x.floor() as f32,
            lo.y.floor() as f32,
            slopes[0],
            slopes[1],
        ],
        extent: target_extent(surface[0], surface[1]),
        edge: [slopes[2], slopes[3], 0.],
        color: [color.red, color.green, color.blue, color.alpha],
        gradient: [a.x as f32, a.y as f32, b.x as f32, b.y as f32],
        options: [0., 0., 0x800000 as f32, 0.],
        gradient_ext: [c.x as f32, c.y as f32, d.x as f32, d.y as f32],
    })
}

/// A small convex solid polygon can cover a pixel analytically with a
/// single conservative unit quad. Keep curves, self-intersections,
/// nearly collapsed polygons and high-overdraw slivers on the mesh path.
pub(crate) fn convex_path_instance(
    path: &Path,
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<GpuPathInstance> {
    use kurbo::PathEl;
    if color.alpha != 255 {
        return None;
    }
    let elements = path.bez_path().elements();
    if !(3..=5).contains(&elements.len()) {
        return None;
    }
    let mut polygon = [kurbo::Point::ZERO; 4];
    let mut count = 0;
    let affine = placement.transform.to_kurbo();
    let scale = f64::from(placement.scale);
    for (i, element) in elements.iter().enumerate() {
        let point = match *element {
            PathEl::MoveTo(p) if i == 0 => p,
            PathEl::LineTo(p) if i > 0 => p,
            PathEl::ClosePath if i == elements.len() - 1 => break,
            _ => return None,
        };
        let point = canvas_scan_point(point, affine, scale);
        if !point.is_finite() || point.x.abs() > 65536. || point.y.abs() > 65536. {
            return None;
        }
        if count >= polygon.len() {
            return None;
        }
        polygon[count] = point;
        count += 1;
    }
    scissored_convex_solid_instance(polygon, count, color, surface, clip, placement.scale)
}

/// Return a butt stroke's outline without tessellating or allocating a path.
/// Axis-aligned strokes, other cap styles, and hairlines keep their own AA.
pub(crate) fn diagonal_stroke_corners(
    path: &Path,
    width: f32,
    cap: incular_painting::LineCap,
) -> Option<[kurbo::Point; 4]> {
    use kurbo::PathEl;
    let [PathEl::MoveTo(start), PathEl::LineTo(end)] = path.bez_path().elements() else {
        return None;
    };
    diagonal_segment_corners(*start, *end, width, cap)
}

fn diagonal_segment_corners(
    start: kurbo::Point,
    end: kurbo::Point,
    width: f32,
    cap: incular_painting::LineCap,
) -> Option<[kurbo::Point; 4]> {
    if !width.is_finite() || width <= 0. || cap != incular_painting::LineCap::Butt {
        return None;
    }
    let delta = end - start;
    if !delta.is_finite() || delta.x == 0. || delta.y == 0. {
        return None;
    }
    let length = delta.hypot();
    if !length.is_finite() || length == 0. {
        return None;
    }
    let normal = kurbo::Vec2::new(-delta.y, delta.x) * (f64::from(width) / (2. * length));
    Some([start + normal, end + normal, end - normal, start - normal])
}

const COMPOUND_STROKE_SCAN: u32 = 1 << 21;
const TERMINAL_QUARTER_WALK: u32 = 1 << 22;

/// Analytic coverage for disjoint diagonal stroke contours. Crossings
/// or clip boundaries that require a shared winding scan keep the mesh.
pub(crate) fn disjoint_stroke_instances(
    path: &Path,
    width: f32,
    cap: incular_painting::LineCap,
    color: Color,
    placement: PathPlacement,
    surface: [f32; 2],
    clip: ClipState,
) -> Option<[Option<GpuPathInstance>; 4]> {
    use kurbo::PathEl;
    let elements = path.bez_path().elements();
    if !matches!(elements.len(), 4 | 6 | 8) || color.alpha != 255 {
        return None;
    }
    let scale = f64::from(placement.scale);
    let transform = placement.transform.to_kurbo();
    let mut device = [0., 0., f64::from(surface[0]), f64::from(surface[1])];
    match clip {
        ClipState::Unbounded => {}
        ClipState::Rect(ClipRect { rect, soft: 0 }) => {
            let x = f64::from(rect.origin.x) * scale;
            let y = f64::from(rect.origin.y) * scale;
            device[0] = device[0].max(x);
            device[1] = device[1].max(y);
            device[2] = device[2].min(x + f64::from(rect.size.width) * scale);
            device[3] = device[3].min(y + f64::from(rect.size.height) * scale);
        }
        _ => return None,
    }
    let [left, top, right, bottom] = device;
    let mut rows: [(f64, f64); 4] = [(0., 0.); 4];
    let mut shares_rows = false;
    let mut instances = [None; 4];
    for (index, contour) in elements.as_chunks::<2>().0.iter().enumerate() {
        let [PathEl::MoveTo(start), PathEl::LineTo(end)] = contour else {
            return None;
        };
        let polygon = diagonal_segment_corners(*start, *end, width, cap)?
            .map(|p| canvas_scan_point(p, transform, scale));
        if polygon.iter().any(|p| {
            !p.is_finite()
                || p.x < left
                || p.x > right
                || p.y < top
                || p.y > bottom
                || p.x.abs() > 16384.
                || p.y.abs() > 16384.
        }) {
            return None;
        }
        let y0 = polygon
            .iter()
            .map(|p| p.y)
            .fold(f64::INFINITY, f64::min)
            .floor();
        let y1 = polygon
            .iter()
            .map(|p| p.y)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil();
        shares_rows |= rows[..index]
            .iter()
            .any(|&(old_y0, old_y1)| y0 < old_y1 && y1 > old_y0);
        rows[index] = (y0, y1);
        let mut instance = convex_solid_instance(polygon, 4, color, surface)?;
        let scan = instance.options[2] as u32;
        if scan & 8 == 0 {
            // Small contours can select a different mask writer when
            // submitted independently. Leave them on the union route.
            return None;
        }
        let terminal = if terminal_quarter_walk(instance) {
            TERMINAL_QUARTER_WALK
        } else {
            0
        };
        instance.options[2] = (scan | COMPOUND_STROKE_SCAN | terminal) as f32;

        instances[index] = Some(instance);
    }
    if shares_rows {
        // Permit two parallel contours with separated conservative
        // covers. Each edge walker still needs the other contour's
        // fractional endpoints when choosing its next horizontal strip.
        let [
            PathEl::MoveTo(a),
            PathEl::LineTo(b),
            PathEl::MoveTo(c),
            PathEl::LineTo(d),
        ] = elements
        else {
            return None;
        };
        if (*b - *a).cross(*d - *c) != 0. {
            return None;
        }
        let direction = transform * *b - transform * *a;
        // Keep the shared-row route to moderate slopes so the capped
        // edges cannot forecast a crossing with the other contour.
        let x = direction.x.abs();
        let y = direction.y.abs();
        if !(x.min(y) > 0. && x.max(y) <= 2. * x.min(y)) {
            return None;
        }
        let inverse_len = direction.hypot().recip();
        let normal = kurbo::Vec2::new(-direction.y, direction.x) * inverse_len;
        let [Some(mut first), Some(mut second), None, None] = instances else {
            return None;
        };
        let project_cover = |instance: GpuPathInstance| {
            let [a, b, c, d] = instance.affine.map(f64::from);
            let [x, y, ..] = instance.translation.map(f64::from);
            let origin = normal.dot(kurbo::Vec2::new(x, y));
            let u = normal.dot(kurbo::Vec2::new(a, b));
            let v = normal.dot(kurbo::Vec2::new(c, d));
            (
                origin + u.min(0.) + v.min(0.),
                origin + u.max(0.) + v.max(0.),
            )
        };
        let (first_lo, first_hi) = project_cover(first);
        let (second_lo, second_hi) = project_cover(second);
        // A gap beyond both padded covers also excludes the neighbor's
        // close-edge accumulation path.
        if !(second_lo - first_hi > 2. || first_lo - second_hi > 2.) {
            return None;
        }
        let other_breaks = |owner: GpuPathInstance, other: GpuPathInstance| {
            let own = scan_corner_ys(owner);
            let min = own.into_iter().fold(f32::INFINITY, f32::min);
            let max = own.into_iter().fold(f32::NEG_INFINITY, f32::max);
            let base = min.floor();
            if (max - base) * 4. >= 4096. {
                return None;
            }
            let [a, b, c, d] = scan_corner_ys(other).map(|y| {
                if y > min && y < max && y.fract() != 0. {
                    ((y - base) * 4.) as u32
                } else {
                    0
                }
            });
            Some([(a | b << 12) as f32, (c | d << 12) as f32])
        };
        let neighbor_terminal = |owner: GpuPathInstance, other: GpuPathInstance| {
            if other.options[2] as u32 & TERMINAL_QUARTER_WALK == 0 {
                return 0.;
            }
            let own = scan_corner_ys(owner);
            let base = own.into_iter().fold(f32::INFINITY, f32::min).floor();
            let end = own.into_iter().fold(f32::NEG_INFINITY, f32::max).ceil();
            let row = scan_corner_ys(other)
                .into_iter()
                .fold(f32::NEG_INFINITY, f32::max)
                - 1.;
            if row >= base && row < end {
                row - base + 1.
            } else {
                0.
            }
        };
        let first_terminal = neighbor_terminal(first, second);
        let second_terminal = neighbor_terminal(second, first);
        let first_breaks = other_breaks(first, second)?;
        let second_breaks = other_breaks(second, first)?;
        first.edge[2] = first_terminal;
        second.edge[2] = second_terminal;
        first.options[..2].copy_from_slice(&first_breaks);
        second.options[..2].copy_from_slice(&second_breaks);
        instances[0] = Some(first);
        instances[1] = Some(second);
    }
    Some(instances)
}

fn scan_corner_ys(instance: GpuPathInstance) -> [f32; 4] {
    [
        instance.gradient[1],
        instance.gradient[3],
        instance.gradient_ext[1],
        instance.gradient_ext[3],
    ]
}

/// A projected crossing in the last complete row makes the general
/// walker schedule quarter-row intersection checks before the tip.
fn terminal_quarter_walk(instance: GpuPathInstance) -> bool {
    let corners = [
        [instance.gradient[0], instance.gradient[1]],
        [instance.gradient[2], instance.gradient[3]],
        [instance.gradient_ext[0], instance.gradient_ext[1]],
        [instance.gradient_ext[2], instance.gradient_ext[3]],
    ];
    let end = corners
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    if end.fract() != 0. {
        return false;
    }
    let row = end - 1.;
    let slopes = [
        instance.translation[2],
        instance.translation[3],
        instance.edge[0],
        instance.edge[1],
    ];
    let mut sides = [[0.; 2]; 2];
    let mut count = 0;
    for i in 0..4 {
        let [mut a, mut b] = [corners[i], corners[(i + 1) % 4]];
        if a[1] > b[1] {
            std::mem::swap(&mut a, &mut b);
        }
        if a[1] <= row && b[1] >= end {
            if count == 2 {
                return false;
            }
            let slope = f64::from(slopes[i]);
            let at = |y: f32| f64::from(a[0]) + (f64::from(y) - f64::from(a[1])) * slope;
            sides[count] = [at(row), at(end)];
            count += 1;
        }
    }
    if count != 2 {
        return false;
    }
    if sides[0][0] > sides[1][0] {
        sides.swap(0, 1);
    }
    // Tiny differences at the 16.16 rounding boundary are ambiguous.
    sides[0][1] - sides[1][1] > 2. / 65536.
}

pub(crate) fn convex_solid_instance(
    polygon: [kurbo::Point; 4],
    count: usize,
    color: Color,
    surface: [f32; 2],
) -> Option<GpuPathInstance> {
    if color.alpha != 255 {
        return None;
    }
    let scan = prepare_convex_scan(polygon, count)?;
    let ConvexScan {
        vertices: polygon,
        slopes,
        shape: scan_shape,
        edge_drift,
    } = scan;
    let vertices = &polygon[..count];
    let phase_margin = edge_drift + 1. / 32.;
    let mut lo = vertices[0];
    let mut hi = vertices[0];
    for point in &vertices[1..] {
        lo.x = lo.x.min(point.x);
        lo.y = lo.y.min(point.y);
        hi.x = hi.x.max(point.x);
        hi.y = hi.y.max(point.y);
    }
    let left = (lo.x - edge_drift).floor();
    let right = (hi.x + edge_drift).ceil();
    let bounds = kurbo::Vec2::new(right - left, hi.y.ceil() - lo.y.floor());
    let origin = vertices[0];
    let twice_area: f64 = vertices[1..]
        .windows(2)
        .map(|edge| (edge[0] - origin).cross(edge[1] - origin))
        .sum();
    let (affine, mut translation) = if bounds.x * bounds.y <= 2. * twice_area {
        (
            [bounds.x as f32, 0., 0., bounds.y as f32],
            [left as f32, lo.y.floor() as f32, 0., 0.],
        )
    } else {
        // A window-sized box around a thin diagonal would spend almost
        // all its shading work rejecting empty pixels. Use a conservative
        // oriented quad only when it satisfies the same overdraw limit.
        oriented_convex_cover(vertices, twice_area, phase_margin)?
    };
    let xy = |a: usize, b: usize| {
        [
            polygon[a].x as f32,
            polygon[a].y as f32,
            polygon[b].x as f32,
            polygon[b].y as f32,
        ]
    };
    // Convex coverage uses only the first two position and surface words.
    // Carry the four prepared slopes in the otherwise unused lanes.
    translation[2..].copy_from_slice(&slopes[..2]);
    Some(GpuPathInstance {
        slot: 0,
        affine,
        translation,
        extent: target_extent(surface[0], surface[1]),
        edge: [slopes[2], slopes[3], 0.],
        color: [color.red, color.green, color.blue, color.alpha],
        gradient: xy(0, 1),
        options: [0., 0., scan_shape as f32, phase_margin as f32],
        gradient_ext: xy(2, 3),
    })
}

/// Flutter clips the contour to the hard scissor before quantizing the
/// crossing of a long edge. This can change edge alpha well inside the
/// scissor. Soft and stencil clips have only conservative rectangular
/// bounds here; clipping to those would change the scene incorrectly.
fn scissored_convex_solid_instance(
    polygon: [kurbo::Point; 4],
    count: usize,
    color: Color,
    surface: [f32; 2],
    clip: ClipState,
    scale: f32,
) -> Option<GpuPathInstance> {
    let original = convex_solid_instance(polygon, count, color, surface)?;
    let ClipState::Rect(ClipRect { rect, soft: 0 }) = clip else {
        return Some(original);
    };
    let bounds = [
        rect.origin.x * scale,
        rect.origin.y * scale,
        (rect.origin.x + rect.size.width) * scale,
        (rect.origin.y + rect.size.height) * scale,
    ];
    if bounds
        .iter()
        .any(|edge| !edge.is_finite() || edge.fract() != 0.)
    {
        return Some(original);
    }
    let [left, top, right, bottom] = bounds.map(f64::from);
    if polygon[..count]
        .iter()
        .all(|p| p.x >= left && p.x <= right && p.y >= top && p.y <= bottom)
    {
        return Some(original);
    }
    let mut input = [kurbo::Point::ZERO; 8];
    input[..count].copy_from_slice(&polygon[..count]);
    let Some((trimmed, len @ 3..=4)) =
        clip_convex_to_rectangle(input, count, bounds.map(f64::from))
    else {
        return Some(original);
    };
    let trimmed = [trimmed[0], trimmed[1], trimmed[2], trimmed[3]];
    // The compact path instance holds up to four vertices. Keep the
    // established scan and hardware scissor for a wider clipped contour.
    convex_solid_instance(trimmed, len, color, surface).or(Some(original))
}

/// Intersect a convex contour with an axis-aligned device rectangle.
/// A clipped quadrilateral can grow to eight vertices.
pub(crate) fn clip_convex_to_rectangle(
    mut polygon: [kurbo::Point; 8],
    mut count: usize,
    [left, top, right, bottom]: [f64; 4],
) -> Option<([kurbo::Point; 8], usize)> {
    for (x_axis, boundary, lower) in [
        (true, left, true),
        (true, right, false),
        (false, top, true),
        (false, bottom, false),
    ] {
        if count < 3 {
            return None;
        }
        let coordinate = |p: kurbo::Point| if x_axis { p.x } else { p.y };
        let inside = |value: f64| {
            if lower {
                value >= boundary
            } else {
                value <= boundary
            }
        };
        let previous = polygon;
        let mut a = previous[count - 1];
        let mut next = 0;
        let mut push = |point: kurbo::Point| -> Option<()> {
            if next == 0 || polygon[next - 1] != point {
                *polygon.get_mut(next)? = point;
                next += 1;
            }
            Some(())
        };
        for &b in &previous[..count] {
            let (a_pos, b_pos) = (coordinate(a), coordinate(b));
            if inside(a_pos) != inside(b_pos) {
                let cross = a.lerp(b, (boundary - a_pos) / (b_pos - a_pos));
                push(if x_axis {
                    kurbo::Point::new(boundary, cross.y)
                } else {
                    kurbo::Point::new(cross.x, boundary)
                })?;
            }
            if inside(b_pos) {
                push(b)?;
            }
            a = b;
        }
        count = next;
        if count > 1 && polygon[0] == polygon[count - 1] {
            count -= 1;
        }
    }
    (count >= 3).then_some((polygon, count))
}

/// Subpixel coverage of a prepared convex contour; independent of its
/// texture, material, or conservative cover.
pub(crate) struct ConvexScan<const N: usize> {
    pub(crate) vertices: [kurbo::Point; N],
    pub(crate) slopes: [f32; N],
    pub(crate) shape: u32,
    pub(crate) edge_drift: f64,
}

pub(crate) fn prepare_convex_scan<const N: usize>(
    mut polygon: [kurbo::Point; N],
    count: usize,
) -> Option<ConvexScan<N>> {
    if !(3..=N.min(8)).contains(&count)
        || polygon[..count]
            .iter()
            .any(|p| !p.is_finite() || p.x.abs() > 65536. || p.y.abs() > 65536.)
    {
        return None;
    }

    let vertices = &mut polygon[..count];
    let mut raw_lo = vertices[0];
    let mut raw_hi = vertices[0];
    for point in &vertices[1..] {
        raw_lo.x = raw_lo.x.min(point.x);
        raw_lo.y = raw_lo.y.min(point.y);
        raw_hi.x = raw_hi.x.max(point.x);
        raw_hi.y = raw_hi.y.max(point.y);
    }
    let pixel_width = (raw_hi.x.ceil() - raw_lo.x.floor()) as i64;
    let pixel_height = (raw_hi.y.ceil() - raw_lo.y.floor()) as i64;
    let wide_scanlines = pixel_width > 32 || ((pixel_width + 3) & !3) * pixel_height > 1024;
    // Count (zero encodes eight), partial-row mode and the reciprocal
    // corrections fit in the existing metadata word.
    let mut scan_shape = (count as u32 & 7) | (u32::from(wide_scanlines) << 3);
    // Retain the edge anchors at fixed subpixel precision. The coarser
    // horizontal phase still belongs to scanline crossings, not vertices.
    for point in &mut *vertices {
        point.x = (point.x * 256.).floor() / 256.;
        point.y = (point.y * 4. + 0.5).floor() * 0.25;
    }
    let mut winding: f64 = 0.;
    let mut has_diagonal = false;
    for i in 0..count {
        let a = vertices[(i + 1) % count] - vertices[i];
        let b = vertices[(i + 2) % count] - vertices[(i + 1) % count];
        let cross = a.cross(b);
        if cross.abs() < 1. || (winding != 0. && cross.signum() != winding.signum()) {
            return None;
        }
        winding = cross;
        has_diagonal |= a.x.abs() >= 0.25 && a.y.abs() >= 0.25;
    }
    if !has_diagonal {
        return None;
    }
    if winding < 0. {
        vertices.reverse();
    }
    let mut slopes = [0.; N];
    let mut edge_drift: f64 = 0.;
    for index in 0..count {
        let (mut from, mut to) = (vertices[index], vertices[(index + 1) % count]);
        if from.y > to.y {
            std::mem::swap(&mut from, &mut to);
        }
        let delta = to - from;
        if delta.y == 0. {
            continue;
        }
        let dx = (delta.x * 64.).floor() as i64;
        let dy = (delta.y * 64.) as i64;
        let slope = convex_edge_ratio(dx, dy) as f32 / 65536.;
        slopes[index] = slope;
        if slope.abs() >= 1. / 16. {
            // Only two-column edges use this correction. The inverse is
            // independently rounded from the edge deltas, not the stored slope.
            let inverse = convex_edge_ratio(dy, dx.abs()) >> 11;
            let shader_inverse = (32. / slope.abs()).floor() as i64;
            let correction = match inverse - shader_inverse {
                -1 => 1,
                0 => 0,
                1 => 2,
                _ => return None,
            };
            scan_shape |= correction << (4 + 2 * index);
        }
        edge_drift = edge_drift.max((delta.x - f64::from(slope) * delta.y).abs());
    }
    // Highly shifted fixed edges are not suitable for this bounded quad.
    if edge_drift > 1. / 16. {
        return None;
    }
    Some(ConvexScan {
        vertices: polygon,
        slopes,
        shape: scan_shape,
        edge_drift,
    })
}

/// A constant-hue linear ramp on a convex triangle needs only one
/// interpolated component. Keep it on the analytic path without using
/// a separate gradient texture or increasing the retained instance.
pub(crate) fn convex_gradient_triangle_instance(
    path: &Path,
    gradient: &incular_painting::LinearGradient,
    placement: PathPlacement,
    surface: [f32; 2],
) -> Option<GpuPathInstance> {
    if path.bez_path().elements().len() != 4 {
        return None;
    }
    let [start, end] = gradient.stops.as_slice() else {
        return None;
    };
    let a = start.color;
    let b = end.color;
    if start.offset != 0.
        || end.offset != 1.
        || gradient.tile_mode != incular_painting::TileMode::Clamp
        || (a.red, a.green, a.blue) != (b.red, b.green, b.blue)
    {
        return None;
    }
    let mut instance =
        convex_path_instance(path, Color::WHITE, placement, surface, ClipState::Unbounded)?;
    if (instance.options[2] as u32 & 7) != 3 {
        return None;
    }

    let direction = gradient.end - gradient.start;
    let norm = f64::from(direction.x).mul_add(
        f64::from(direction.x),
        f64::from(direction.y) * f64::from(direction.y),
    );
    if norm < 0.0001 || placement.scale <= 0. {
        return None;
    }
    let [xx, yx, xy, yy, tx, ty] = placement.transform.to_kurbo().inverse().as_coeffs();
    let along = kurbo::Vec2::new(f64::from(direction.x), f64::from(direction.y)) / norm;
    let scale = f64::from(placement.scale);
    let origin = kurbo::Point::new(
        f64::from(instance.gradient[0]) / scale,
        f64::from(instance.gradient[1]) / scale,
    );
    let local = kurbo::Point::new(
        xx * origin.x + xy * origin.y + tx,
        yx * origin.x + yy * origin.y + ty,
    );
    let start = kurbo::Point::new(f64::from(gradient.start.x), f64::from(gradient.start.y));
    let basis = [
        along.dot(kurbo::Vec2::new(xx, yx)) / scale,
        along.dot(kurbo::Vec2::new(xy, yy)) / scale,
        along.dot(local - start),
    ]
    .map(|x| x as f32);
    if !basis.iter().all(|x| x.is_finite()) {
        return None;
    }
    // Triangles leave their fourth vertex and slope unused. The first
    // position is also the gradient anchor, avoiding large-coordinate
    // cancellation when reconstructing its parameter at a fragment.
    instance.color = [a.red, a.green, a.blue, a.alpha];
    instance.options[..2].copy_from_slice(&basis[..2]);
    instance.edge[1] = basis[2];
    instance.gradient_ext[2] = incular_painting::working_rgba(b)[3];
    instance.gradient_ext[3] = 1.;
    Some(instance)
}

/// Device-space conservative draw geometry. Each basis axis gets the
/// projection of a half-pixel square and the maximum horizontal scanline
/// rounding displacement. Coverage still comes from the original polygon.
fn oriented_convex_cover(
    vertices: &[kurbo::Point],
    twice_area: f64,
    phase_margin: f64,
) -> Option<([f32; 4], [f32; 4])> {
    if vertices.len() != 4 {
        return None;
    }
    let edge = (0..vertices.len())
        .map(|index| vertices[(index + 1) % vertices.len()] - vertices[index])
        .max_by(|a, b| a.dot(*a).total_cmp(&b.dot(*b)))?;
    let along = edge / edge.hypot();
    let across = kurbo::Vec2::new(-along.y, along.x);
    let span = |axis: kurbo::Vec2| {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for point in vertices {
            let projection = point.x * axis.x + point.y * axis.y;
            min = min.min(projection);
            max = max.max(projection);
        }
        // Keep the box strictly conservative through f32 vertex conversion.
        let margin = 0.5 * (axis.x.abs() + axis.y.abs()) + axis.x.abs() * phase_margin + 1. / 64.;
        (min - margin, max + margin)
    };
    let (left, right) = span(along);
    let (top, bottom) = span(across);
    let width = right - left;
    let height = bottom - top;
    if width * height > 2. * twice_area {
        return None;
    }
    let u = along * width;
    let v = across * height;
    let base = along * left + across * top;
    Some((
        [u.x as f32, u.y as f32, v.x as f32, v.y as f32],
        [base.x as f32, base.y as f32, 0., 0.],
    ))
}

pub(crate) fn preserves_device_axes(transform: Transform) -> bool {
    let [a, b, c, d, ..] = transform.coefficients();
    (b == 0. && c == 0.) || (a == 0. && d == 0.)
}

/// The hard rasterizer rounds from pixel centers toward the higher coordinate.
pub(crate) fn snap_hard_rect(rect: Rect, scale: f32) -> Option<Rect> {
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    let snap = |value: f32| {
        let scale = f64::from(scale);
        ((f64::from(value) * scale + 0.5).floor() / scale) as f32
    };
    let left = snap(rect.origin.x);
    let top = snap(rect.origin.y);
    let right = snap(rect.origin.x + rect.size.width);
    let bottom = snap(rect.origin.y + rect.size.height);
    let size = Size::maybe_new(right - left, bottom - top)?;
    (size.width > 0. && size.height > 0.)
        .then(|| Rect::from_origin_size(Offset::new(left, top), size))
}

pub(crate) fn snap_hard_path(path: &Path, kind: PathMeshKind, placement: PathPlacement) -> bool {
    if !preserves_device_axes(placement.transform) {
        return false;
    }
    match kind {
        PathMeshKind::Fill(_) | PathMeshKind::DetailedFill(_) => path.is_rectilinear_fill(),
        PathMeshKind::Stroke {
            cap: incular_painting::LineCap::Butt | incular_painting::LineCap::Square,
            ..
        } => matches!(
            path.bez_path().elements(),
            [kurbo::PathEl::MoveTo(a), kurbo::PathEl::LineTo(b)] if a.x == b.x || a.y == b.y
        ),
        _ => false,
    }
}

pub(crate) fn path_instance(
    brush: &Brush,
    kind: PathMeshKind,
    placement: PathPlacement,
    surface: [f32; 2],
) -> GpuPathInstance {
    let (color, gradient, mut options, gradient_ext) = path_paint(brush);
    if matches!(
        kind,
        PathMeshKind::Stroke {
            device_linear: Some(_),
            ..
        }
    ) {
        // The cached hairline extrusion already maps to physical pixels.
        options[1] = 1.;
    }
    let (affine, translation) = physical_affine(placement.transform, placement.scale);
    GpuPathInstance {
        slot: 0,
        affine,
        translation,
        extent: target_extent(surface[0], surface[1]),
        edge: [
            0.,
            if (options[0] == 5. || brush_has_repeated_offsets(brush))
                && placement.transform.is_translation()
            {
                placement.scale
            } else {
                0.
            },
            0.,
        ],
        color: [color.red, color.green, color.blue, color.alpha],
        gradient,
        options,
        gradient_ext,
    }
}

/// A single butt-capped line can keep its original tessellation and be
/// projected without first rasterizing its edges. Compound outlines keep
/// the offscreen path: their resolved triangle boundaries are not a
/// rectangle and need different antialiasing data.
#[cfg(not(incular_d3d11))]
pub(crate) fn projective_solid_stroke_instance(
    path: &Path,
    stroke: Stroke,
    color: Color,
    matrix: incular_core::Matrix4,
    scale: f32,
    surface: [f32; 2],
) -> Option<GpuPathInstance> {
    use kurbo::PathEl;

    if !stroke.width.is_finite()
        || stroke.width <= 0.
        || !scale.is_finite()
        || scale <= 0.
        || stroke.cap != incular_painting::LineCap::Butt
    {
        return None;
    }
    let [PathEl::MoveTo(start), PathEl::LineTo(end)] = path.bez_path().elements() else {
        return None;
    };
    let delta = *end - *start;
    let length = delta.hypot();
    if !length.is_finite() || length <= 0. {
        return None;
    }
    let (ux, uy) = (delta.x / length, delta.y / length);
    let [a, b, _, wx, c, d, _, wy, _, _, _, _, tx, ty, _, w0] = *matrix.columns();
    let coeffs = [a, b, c, d, tx, ty, wx, wy, w0];
    if !coeffs
        .into_iter()
        .all(|n| n.is_finite() && (n as f32).is_finite())
    {
        return None;
    }
    let w_at = |x: f64, y: f64| wx * x + wy * y + w0;
    let bounds = path.bounds()?;
    let outset = f64::from(stroke.width) / 2.;
    for x in [
        f64::from(bounds.origin.x) - outset,
        f64::from(bounds.origin.x + bounds.size.width) + outset,
    ] {
        for y in [
            f64::from(bounds.origin.y) - outset,
            f64::from(bounds.origin.y + bounds.size.height) + outset,
        ] {
            let w = w_at(x, y);
            if !w.is_finite() || w <= 0.125 {
                return None;
            }
            // Keep subpixel coverage representable after conversion to f32.
            let limit = 1_000_000. * w / f64::from(scale);
            if (a * x + c * y + tx).abs() > limit || (b * x + d * y + ty).abs() > limit {
                return None;
            }
        }
    }
    let mut ends = [[0.; 2]; 2];
    for (index, point) in [start, end].into_iter().enumerate() {
        let w = w_at(point.x, point.y);
        let px = (a * point.x + c * point.y + tx) / w;
        let py = (b * point.x + d * point.y + ty) / w;
        ends[index] = [px, py];
        let (ja, jb, jc, jd) = (
            (a - wx * px) / w,
            (b - wx * py) / w,
            (c - wy * px) / w,
            (d - wy * py) / w,
        );
        let tangent = (ja * ux + jc * uy).hypot(jb * ux + jd * uy);
        let normal = (-ja * uy + jc * ux).hypot(-jb * uy + jd * ux);
        let determinant = (ja * jd - jb * jc).abs();
        let width = f64::from(stroke.width) * f64::from(scale) * determinant / tangent;
        // Thin or near-singular projections preserve the existing raster path.
        if !width.is_finite() || width < 1. || determinant < 0.125 * tangent * normal {
            return None;
        }
    }
    let projected_length =
        (ends[1][0] - ends[0][0]).hypot(ends[1][1] - ends[0][1]) * f64::from(scale);
    if !projected_length.is_finite() || projected_length < 1. {
        return None;
    }
    // Both long edges must be horizontal, not just the centerline.
    // Perspective can fan either edge out even when the center is flat.
    let normal = kurbo::Vec2::new(-uy, ux);
    let device_y = |p: kurbo::Point| (b * p.x + d * p.y + ty) / w_at(p.x, p.y);
    let horizontal_edges = [-outset, outset].into_iter().all(|side| {
        let offset = normal * side;
        let y0 = device_y(*start + offset);
        let y1 = device_y(*end + offset);
        (y0 - y1).abs() <= 8. * f64::EPSILON * y0.abs().max(y1.abs()).max(1.)
    });

    let scaled = |n: f64| (n * f64::from(scale)) as f32;
    let affine = [a, b, c, d].map(scaled);
    let translation = [scaled(tx), scaled(ty), wx as f32, wy as f32];
    if !affine.into_iter().chain(translation).all(f32::is_finite) {
        return None;
    }
    Some(GpuPathInstance {
        slot: 0,
        affine,
        translation,
        extent: target_extent(surface[0], surface[1]),
        edge: [w0 as f32, 0., 0.],
        color: [color.red, color.green, color.blue, color.alpha],
        gradient: [ux as f32, uy as f32, 0., 0.],
        options: [0., -1., 0., if horizontal_edges { 1. } else { 0. }],
        gradient_ext: [0.; 4],
    })
}

pub(crate) fn physical_affine(transform: Transform, scale: f32) -> ([f32; 4], [f32; 4]) {
    let [a, b, c, d, e, f] = transform.to_kurbo().as_coeffs();
    (
        [
            a as f32 * scale,
            b as f32 * scale,
            c as f32 * scale,
            d as f32 * scale,
        ],
        [e as f32 * scale, f as f32 * scale, 0., 0.],
    )
}
pub(crate) fn rrect_instance(
    rrect: RRect,
    brush: &Brush,
    transform: Transform,
    scale: f32,
    width: f32,
    height: f32,
) -> GpuRRectInstance {
    let rect = rrect.rect;
    // Gradients sample their ramp texture and never read the solid color.
    let (color, gradient) = match brush {
        Brush::Solid(color) => (*color, [0.; 4]),
        Brush::LinearGradient(g) => (
            Color::TRANSPARENT,
            [
                g.start.x * scale,
                g.start.y * scale,
                g.end.x * scale,
                g.end.y * scale,
            ],
        ),
        Brush::RadialGradient(g) => (
            Color::TRANSPARENT,
            [
                g.center.x * scale,
                g.center.y * scale,
                g.radius.max(0.) * scale,
                0.,
            ],
        ),
        Brush::SweepGradient(g) => (
            Color::TRANSPARENT,
            [
                g.center.x * scale,
                g.center.y * scale,
                g.start_angle,
                g.end_angle.unwrap_or(0.),
            ],
        ),
    };
    let (kind, gradient_ext) = gradient_kind_and_ext(brush, scale);
    let (affine, translation) = physical_affine(transform, scale);

    GpuRRectInstance {
        slot: 0,
        rect: [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ],
        affine,
        translation: [translation[0], translation[1]],
        // Mode 2 uses exact fragment coordinates for a sweep's start ray
        // when only placement translation (and device scale) is applied.
        extent: target_extent(width, height),
        flags: if (kind == 5. || brush_has_repeated_offsets(brush)) && transform.is_translation() {
            2
        } else {
            0
        },
        radii: [
            rrect.radii.top_left * scale,
            rrect.radii.top_right * scale,
            rrect.radii.bottom_right * scale,
            rrect.radii.bottom_left * scale,
        ],
        color: [color.red, color.green, color.blue, color.alpha],
        gradient,
        options: [kind, 0., rect.size.width * scale, rect.size.height * scale],
        gradient_ext,
    }
}
pub(crate) fn border_instance(
    rrect: RRect,
    border: incular_painting::Border,
    transform: Transform,
    scale: f32,
    width: f32,
    height: f32,
) -> GpuRRectInstance {
    let mut result = rrect_instance(
        rrect,
        &Brush::Solid(border.color),
        transform,
        scale,
        width,
        height,
    );
    result.options[1] = border
        .width
        .min(rrect.rect.size.width * 0.5)
        .min(rrect.rect.size.height * 0.5)
        * scale;
    result
}
/// Device-space origin for untransformed text. Quantize before flooring so a
/// phase near the next pixel carries into that pixel, including negative origins.
pub(crate) fn glyph_device_origin(
    run: &GlyphRun,
    offset: Offset,
    surface: GlyphSurface,
) -> Option<Offset> {
    crate::glyph_position::device_origin(
        Offset::new(run.origin.x + offset.x, run.origin.y - offset.y),
        surface.transform,
        surface.scale,
    )
}

pub(crate) use crate::glyph_position::phase as glyph_phase;

/// Whether `run` lies wholly outside the render target or the scissor
/// rectangle of `clip`, so drawing it could not change a pixel. `target` is
/// the target in logical units, so an unclipped scene still skips the text
/// below the fold. Pen positions are padded by twice the font size plus a
/// logical pixel, covering tall ascenders, deep descenders, overhang and
/// scissor rounding. Non-finite geometry never culls.
pub(crate) fn glyph_run_outside_clip(
    run: &GlyphRun,
    transform: Transform,
    clip: ClipState,
    target: Rect,
) -> bool {
    glyph_run_beyond(run, transform, clip, target, 0.)
}

/// Whether `run` lies more than `margin` logical pixels outside the clip or
/// the target; see [`glyph_run_outside_clip`].
pub(crate) fn glyph_run_beyond(
    run: &GlyphRun,
    transform: Transform,
    clip: ClipState,
    target: Rect,
    margin: f32,
) -> bool {
    let clip = match clip {
        ClipState::Rect(clip)
        | ClipState::Stencil {
            rect: Some(clip), ..
        } => Some(clip.rect),
        ClipState::Unbounded | ClipState::Stencil { rect: None, .. } => None,
        ClipState::Empty => return false,
    };
    let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
    let (mut right, mut bottom) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for glyph in run.glyphs.iter() {
        let x = run.origin.x + glyph.offset.x;
        let y = run.origin.y - glyph.offset.y;
        left = left.min(x).min(x + glyph.advance);
        right = right.max(x).max(x + glyph.advance);
        top = top.min(y);
        bottom = bottom.max(y);
    }
    let pad = run.font_size.abs() * 2. + 1.;
    let bounds = Rect::from_origin_size(
        Offset::new(left - pad, top - pad),
        Size::new(right - left + pad * 2., bottom - top + pad * 2.),
    );
    let world = transform.transform_rect_bbox(bounds);
    let world = Rect::from_origin_size(
        Offset::new(world.origin.x - margin, world.origin.y - margin),
        Size::new(
            world.size.width + margin * 2.,
            world.size.height + margin * 2.,
        ),
    );
    let finite = [
        world.origin.x,
        world.origin.y,
        world.size.width,
        world.size.height,
    ]
    .iter()
    .all(|value| value.is_finite());
    finite && (!world.intersects(target) || clip.is_some_and(|clip| !world.intersects(clip)))
}

/// What every glyph of a run shares: its color and, for text that is not
/// axis-aligned, the transform its quads are drawn through.
pub(crate) struct GlyphRunPaint {
    color: [u8; 4],
    affine: [f32; 4],
    translation: [f32; 2],
}

impl GlyphRunPaint {
    pub(crate) fn new(color: Color, surface: GlyphSurface) -> Self {
        let (affine, [x, y, ..]) = physical_affine(surface.transform, surface.scale);
        Self {
            color: [color.red, color.green, color.blue, color.alpha],
            affine,
            translation: [x, y],
        }
    }
}

/// The quad of one glyph. `origin` is its [`glyph_device_origin`], which the
/// caller already resolved to choose the mask's phase.
pub(crate) fn glyph_instance(
    run: &GlyphRun,
    offset: Offset,
    entry: AtlasEntry,
    uv: [f32; 4],
    paint: &GlyphRunPaint,
    surface: GlyphSurface,
    origin: Option<Offset>,
) -> GpuGlyphInstance {
    if let Some(origin) = origin {
        // The phase was rasterized into the mask. Integer quad coordinates
        // sample texel centers exactly instead of blurring the mask a second time.
        return GpuGlyphInstance {
            slot: 0,
            rect: [
                crate::glyph_position::floor(origin.x) + f32::from(entry.bearing_x),
                // Already a whole pixel (see `glyph_position::device_origin`).
                origin.y - f32::from(entry.bearing_y) - f32::from(entry.height),
                f32::from(entry.width),
                f32::from(entry.height),
            ],
            affine: [1., 0., 0., 1.],
            translation: [0.; 2],
            extent: target_extent(surface.width, surface.height),
            flags: 1,
            // The unrounded baseline lets a slot round a vertical move again.
            baseline: (run.origin.y - offset.y + surface.transform.translation_offset().y)
                * surface.scale,
            uv,
            color: paint.color,
        };
    }
    // The atlas bearing is the bitmap's bottom relative to the baseline; the
    // Parley-to-Incular bridge preserves the renderer's Y-down glyph-offset
    // convention.
    let x = run.origin.x + offset.x + f32::from(entry.bearing_x) / surface.scale;
    let y = run.origin.y
        - offset.y
        - (f32::from(entry.bearing_y) + f32::from(entry.height)) / surface.scale;
    GpuGlyphInstance {
        slot: 0,
        rect: [
            x,
            y,
            f32::from(entry.width) / surface.scale,
            f32::from(entry.height) / surface.scale,
        ],
        affine: paint.affine,
        translation: paint.translation,
        extent: target_extent(surface.width, surface.height),
        flags: 0,
        baseline: 0.,
        uv,
        color: paint.color,
    }
}
impl GpuImageInstance {
    pub(crate) fn with_image_sampling(mut self, sampling: ImageSampling, mip_lod: f32) -> Self {
        self.translation[2] = match sampling {
            ImageSampling::Nearest => -1.,
            ImageSampling::MatrixCubic => 1.,
            ImageSampling::LinearMipmap => 2.,
            ImageSampling::LinearPrecise => 3.,
            _ => 0.,
        };
        self.translation[3] = mip_lod;
        self
    }

    #[cfg(not(incular_d3d11))]
    pub(crate) fn image_mip_lod(&self, source_size: Size) -> f32 {
        let [a, b, c, d] = self.affine;
        let from_local = [
            source_size.width / self.rect[2],
            source_size.height / self.rect[3],
        ];
        let determinant = a * d - b * c;
        if !determinant.is_finite() || determinant == 0. {
            return 0.;
        }
        let [s, t] = from_local;
        let (dux, duy) = (s * d / determinant, -s * c / determinant);
        let (dvx, dvy) = (-t * b / determinant, t * a / determinant);
        let dx = dux * dux + dvx * dvx;
        let dy = duy * duy + dvy * dvy;
        let cross = dux * duy + dvx * dvy;
        let largest_eigenvalue = (dx + dy + ((dx - dy).powi(2) + 4. * cross * cross).sqrt()) * 0.5;
        // Flutter sharpens by half a mip level. Until the first nonzero
        // mip contributes, keep the normal texture and one linear sample.
        if largest_eigenvalue > 2. && largest_eigenvalue.is_finite() {
            0.5 * largest_eigenvalue.log2() - 0.5
        } else {
            0.
        }
    }

    /// What the texels' alpha means to the single-image shaders. Mips and
    /// table indices use the same field, so this is for draws without either.
    /// What the texture's shader needs to know of its texels.
    pub(crate) fn with_texture_code(mut self, code: f32) -> Self {
        self.translation[3] = code;
        self
    }

    /// Width and height of the quad in device pixels.
    pub(crate) fn device_size(&self) -> [f32; 2] {
        let [a, b, c, d] = self.affine;
        [a.hypot(b) * self.rect[2], c.hypot(d) * self.rect[3]]
    }

    pub(crate) fn with_source_clamp(mut self, clamp: bool) -> Self {
        self.flags = (self.flags & !1) | u16::from(clamp);
        self
    }

    pub(crate) fn with_antialiased_edge(mut self, enabled: bool) -> Self {
        if enabled {
            let [a, b, c, d] = self.affine;
            let determinant = a * d - b * c;
            let x = determinant * self.rect[2];
            let y = determinant * self.rect[3];
            if x.is_finite()
                && y.is_finite()
                && x != 0.
                && y != 0.
                && [d / x, -c / x, -b / y, a / y]
                    .into_iter()
                    .all(f32::is_finite)
            {
                self.flags |= 2;
            }
        }
        self
    }

    /// This draw faded by an opacity layer folded into it.
    pub(crate) fn with_opacity(mut self, opacity: f32) -> Self {
        self.fade = 1. - opacity;
        self
    }
}

pub(crate) fn image_instance(
    destination: Rect,
    uv: [f32; 4],
    width: f32,
    height: f32,
    scale: f32,
    transform: Transform,
) -> GpuImageInstance {
    let (affine, translation) = physical_affine(transform, scale);
    GpuImageInstance {
        slot: 0,
        rect: [
            destination.origin.x,
            destination.origin.y,
            destination.size.width,
            destination.size.height,
        ],
        affine,
        translation,
        extent: target_extent(width, height),
        flags: 0,
        fade: 0.,
        uv,
    }
}

/// Left, top, right and bottom of `source` in texture coordinates.
pub(crate) fn image_uv(source: Rect, image: &ImageHandle) -> [f32; 4] {
    let width = image.decoded().width() as f32;
    let height = image.decoded().height() as f32;
    // Decoders and wgpu texture uploads both use top-to-bottom rows, while
    // the quad is Y-down in NDC, so UV Y is intentionally not flipped.
    [
        source.origin.x / width,
        source.origin.y / height,
        (source.origin.x + source.size.width) / width,
        (source.origin.y + source.size.height) / height,
    ]
}
pub(crate) fn logical_instance(
    instance: RectangleInstance,
    width: f32,
    height: f32,
    scale: f32,
) -> GpuInstance {
    GpuInstance {
        rect: ndc_rect(
            instance.rect.origin.x * scale,
            instance.rect.origin.y * scale,
            instance.rect.size.width * scale,
            instance.rect.size.height * scale,
            width,
            height,
        ),
        color: [
            instance.color.red,
            instance.color.green,
            instance.color.blue,
            instance.color.alpha,
        ],
    }
}
pub(crate) fn ndc_rect(x: f32, y: f32, w: f32, h: f32, width: f32, height: f32) -> [f32; 4] {
    [
        2. * x / width - 1.,
        1. - 2. * y / height,
        2. * w / width,
        -2. * h / height,
    ]
}
/// A texture of `width` x `height` physical pixels placed at a logical origin.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    origin: Offset,
    width: u32,
    height: u32,
}

impl Placed {
    pub(crate) const fn new(origin: Offset, width: u32, height: u32) -> Self {
        Self {
            origin,
            width,
            height,
        }
    }
}

/// Normalized-device rectangle of `target` drawn into `parent`.
fn ndc_placement(target: Placed, parent: Placed, scale: f32) -> [f32; 4] {
    ndc_rect(
        (target.origin.x - parent.origin.x) * scale,
        (target.origin.y - parent.origin.y) * scale,
        target.width as f32,
        target.height as f32,
        parent.width as f32,
        parent.height as f32,
    )
}

pub(crate) fn composite_instance(
    target: Placed,
    parent: Placed,
    scale: f32,
    alpha: f32,
) -> GpuCompositeInstance {
    composite_instance_with_color(target, parent, scale, alpha, Color::WHITE, false)
}

/// A z=0 source entirely on or behind the horizon cannot draw. Reject it
/// before allocating a source texture. The depth-only third column is unused.
pub(crate) fn projective_source_is_visible(matrix: incular_core::Matrix4, bounds: Rect) -> bool {
    let [a, b, _, wx, c, d, _, wy, _, _, _, _, tx, ty, _, w] = *matrix.columns();
    if ![a, b, wx, c, d, wy, tx, ty, w]
        .into_iter()
        .all(f64::is_finite)
    {
        return false;
    }
    let x = f64::from(bounds.origin.x);
    let y = f64::from(bounds.origin.y);
    let max_w = wx * x
        + wy * y
        + w
        + (wx * f64::from(bounds.size.width)).max(0.)
        + (wy * f64::from(bounds.size.height)).max(0.);
    max_w.is_finite() && max_w > 0.
}

/// Projects source UV through a 3x3 homogeneous map. The composite
/// shader consumes clip-space numerators and W, not divided screen
/// vertices: interpolating UV linearly in screen space distorts the row.
pub(crate) fn projective_composite_instance(
    source: Placed,
    parent: Placed,
    scale: f32,
    matrix: incular_core::Matrix4,
    transparent_edge: bool,
) -> Option<GpuCompositeInstance> {
    let [a, b, _, wx, c, d, _, wy, _, _, _, _, tx, ty, _, w] = *matrix.columns();
    let scale = f64::from(scale);
    let project = |x: f64, y: f64, w: f64| {
        [
            ((x - f64::from(parent.origin.x) * w) * scale * 2. / f64::from(parent.width) - w)
                as f32,
            (w - (y - f64::from(parent.origin.y) * w) * scale * 2. / f64::from(parent.height))
                as f32,
            w as f32,
        ]
    };
    // A bilinear sample has a half-texel footprint past the source.
    // Extend the quad, not the texture; the shader accounts for the
    // transparent neighbors instead of duplicating the edge texels.
    let border = if transparent_edge { 0.5 } else { 0. };
    let width = (f64::from(source.width) + 2. * border) / scale;
    let height = (f64::from(source.height) + 2. * border) / scale;
    let x = f64::from(source.origin.x) - border / scale;
    let y = f64::from(source.origin.y) - border / scale;
    let u = project(a * width, b * width, wx * width);
    let v = project(c * height, d * height, wy * height);
    let base = project(a * x + c * y + tx, b * x + d * y + ty, wx * x + wy * y + w);
    if !u.into_iter().chain(v).chain(base).all(f32::is_finite)
        || base[2] + u[2].max(0.) + v[2].max(0.) <= 0.
    {
        return None;
    }
    Some(GpuCompositeInstance {
        slot: 0,
        // Negative mode has no analytic clip: rect, clip_radii and color carry U, V and the origin.
        rect: [u[0], u[1], u[2], 0.],
        uv: [
            -(border / f64::from(source.width)) as f32,
            -(border / f64::from(source.height)) as f32,
            (1. + border / f64::from(source.width)) as f32,
            (1. + border / f64::from(source.height)) as f32,
        ],
        alpha: 1.,
        color: [base[0], base[1], base[2], 0.],
        options: [
            if transparent_edge { -2. } else { -1. },
            0.,
            2. / parent.width as f32,
            2. / parent.height as f32,
        ],
        clip_rect: [0.; 4],
        clip_radii: [v[0], v[1], v[2], 0.],
    })
}

pub(crate) fn composite_instance_with_color(
    target: Placed,
    parent: Placed,
    scale: f32,
    alpha: f32,
    color: Color,
    shadow: bool,
) -> GpuCompositeInstance {
    GpuCompositeInstance {
        slot: 0,
        rect: ndc_placement(target, parent, scale),
        uv: [0., 0., 1., 1.],
        alpha: normalize_opacity(alpha),
        color: incular_painting::working_rgba(color),
        options: [f32::from(shadow as u8), 0., 0., 0.],
        clip_rect: [0.; 4],
        clip_radii: [0.; 4],
    }
}

pub(crate) fn blend_instance(
    target: Placed,
    parent: Placed,
    scale: f32,
    mode: BlendMode,
) -> GpuCompositeInstance {
    GpuCompositeInstance {
        slot: 0,
        rect: ndc_placement(target, parent, scale),
        uv: [0., 0., 1., 1.],
        alpha: 1.,
        color: incular_painting::working_rgba(Color::WHITE),
        options: [
            mode.code() as f32,
            parent.width as f32,
            parent.height as f32,
            0.,
        ],
        clip_rect: [0.; 4],
        clip_radii: [0.; 4],
    }
}

/// Device bounds of one glyph quad; NaN geometry covers everything.
fn glyph_bounds(instance: &GpuGlyphInstance) -> [f32; 4] {
    covered(quad_bounds(
        instance.rect,
        instance.affine,
        &instance.translation,
    ))
}

/// `bounds`, or everything when any edge is NaN.
fn covered(bounds: [f32; 4]) -> [f32; 4] {
    if bounds.iter().any(|edge| edge.is_nan()) {
        [
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::INFINITY,
        ]
    } else {
        bounds
    }
}

fn union_bounds(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Device pixels covered by a text batch: the union of its glyph quads,
/// plus one box per line of text. Labels spread over a screen (a sidebar,
/// a header, a footer) have a union that covers almost everything; their
/// lines do not, so a background between them can still move ahead.
#[derive(Clone, Debug)]
pub(crate) struct GlyphCoverage {
    union: [f32; 4],
    /// The first line box, inline: most text batches are one line, and a
    /// frame builds coverage for every text batch it lowers.
    first: [f32; 4],
    /// The line boxes after the first.
    more: Vec<[f32; 4]>,
}

impl GlyphCoverage {
    /// Past this many lines, glyphs widen the last box: still conservative,
    /// and an overlap test never scans more than this many boxes.
    const MAX_LINES: usize = 64;

    pub(crate) fn new(glyph: [f32; 4]) -> Self {
        Self {
            union: glyph,
            first: glyph,
            more: Vec::new(),
        }
    }

    /// Whether no glyph reaches outside `area`, in device pixels.
    pub(crate) fn within(&self, area: [f32; 4]) -> bool {
        let [left, top, right, bottom] = self.union;
        left >= area[0] && top >= area[1] && right <= area[2] && bottom <= area[3]
    }

    pub(crate) fn add(&mut self, glyph: [f32; 4]) {
        self.union = union_bounds(self.union, glyph);
        let full = 1 + self.more.len() == Self::MAX_LINES;
        let last = self.more.last_mut().unwrap_or(&mut self.first);
        // Glyphs arrive in run order. One that shares the last box's rows
        // and starts within a glyph height of it (a word space) continues
        // that line; anything else starts a new box.
        let height = glyph[3] - glyph[1];
        let same_line = glyph[1] < last[3]
            && glyph[3] > last[1]
            && glyph[0] <= last[2] + height
            && glyph[2] >= last[0] - height;
        if same_line || full {
            *last = union_bounds(*last, glyph);
        } else {
            if self.more.capacity() == 0 {
                self.more = crate::batch_vecs::lines();
            }
            self.more.push(glyph);
        }
    }

    /// The line boxes after the first, for a later batch to reuse.
    pub(crate) fn into_lines(self) -> Vec<[f32; 4]> {
        self.more
    }

    /// Adds the coverage of another batch, line by line: as conservative
    /// as adding its glyphs, without measuring each one again.
    pub(crate) fn extend(&mut self, other: &Self) {
        for line in other.lines() {
            self.add(line);
        }
    }

    fn lines(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        std::iter::once(self.first).chain(self.more.iter().copied())
    }

    /// Whether device bounds `other` come within `pad` pixels of any glyph.
    pub(crate) fn touches(&self, other: [f32; 4], pad: f32) -> bool {
        bounds_within(other, self.union, pad)
            && self.lines().any(|line| bounds_within(other, line, pad))
    }
}

/// Logical `rect` in device pixels. Glyph masks can spill a pixel past their
/// bearing box through filtering, so callers test it with a two-pixel pad.
fn rect_device_bounds(rect: Rect, scale: f32) -> [f32; 4] {
    [
        rect.origin.x * scale,
        rect.origin.y * scale,
        (rect.origin.x + rect.size.width) * scale,
        (rect.origin.y + rect.size.height) * scale,
    ]
}

/// Whether device bounds `a` and `b` come within `pad` pixels of each other.
/// Any NaN answers `true`, so unknown geometry is never reordered.
pub(crate) fn bounds_within(a: [f32; 4], b: [f32; 4], pad: f32) -> bool {
    !(a[2] + pad < b[0] || a[0] - pad > b[2] || a[3] + pad < b[1] || a[1] - pad > b[3])
}

/// Device bounds of the quad the rounded-rectangle, image and text shaders
/// place: local `rect` through the physical `affine` and `translation`.
/// Device bounds of `rect` placed by `affine` and a translation whose
/// first two lanes are x and y.
pub(crate) fn quad_bounds(rect: [f32; 4], affine: [f32; 4], translation: &[f32]) -> [f32; 4] {
    let [x, y, width, height] = rect;
    let [a, b, c, d] = affine;
    if b == 0. && c == 0. {
        // Axis-aligned, as almost every quad is: two corners decide it.
        let (x0, x1) = (a * x + translation[0], a * (x + width) + translation[0]);
        let (y0, y1) = (d * y + translation[1], d * (y + height) + translation[1]);
        let bounds = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
        // `min`/`max` drop NaN; any NaN edge leaves the quad unordered.
        return if [x0, x1, y0, y1].iter().any(|edge| edge.is_nan()) {
            [f32::NAN; 4]
        } else {
            bounds
        };
    }
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let mut unordered = false;
    for (local_x, local_y) in [
        (x, y),
        (x + width, y),
        (x, y + height),
        (x + width, y + height),
    ] {
        let device_x = a * local_x + c * local_y + translation[0];
        let device_y = b * local_x + d * local_y + translation[1];
        unordered |= device_x.is_nan() || device_y.is_nan();
        bounds[0] = bounds[0].min(device_x);
        bounds[1] = bounds[1].min(device_y);
        bounds[2] = bounds[2].max(device_x);
        bounds[3] = bounds[3].max(device_y);
    }
    if unordered { [f32::NAN; 4] } else { bounds }
}

#[cfg(test)]
#[path = "../tests/unit/render_plan.rs"]
mod tests;
