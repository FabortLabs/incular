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
    /// Soft clips exist only on wgpu backends; D3D11 clips by stencil.
    #[cfg(not(incular_d3d11))]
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
/// The retained texture a `DrawBatch::Blend` reads as its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlendSource {
    /// The layer's isolated group (`offscreen_cache`): a blend group.
    Group,
    /// The layer's effect texture (`effect_cache`): a shader-mask fill,
    /// blended over the group being painted.
    Effect,
}
#[derive(Debug)]
pub(crate) struct ImagePaintFilter {
    pub(crate) params: GpuColorMatrixParams,
    pub(crate) binding: wgpu::BindGroup,
}
#[derive(Clone, Debug)]
pub(crate) enum DrawBatch {
    Rectangles {
        clip: ClipState,
        instances: Vec<RectangleInstance>,
    },
    Glyphs {
        clear: bool,
        page: u16,
        clip: ClipState,
        instances: Vec<GpuGlyphInstance>,
        /// Device coverage of every quad in `instances`, so later batches
        /// can test overlap without walking the glyphs.
        bounds: GlyphCoverage,
    },
    Images {
        image: ImageId,
        sampling: ImageSampling,
        clip: ClipState,
        instances: Vec<GpuImageInstance>,
        filter: Option<std::sync::Arc<ImagePaintFilter>>,
    },
    RoundedRects {
        clip: ClipState,
        gradient: Option<GradientId>,
        instances: Vec<GpuRRectInstance>,
    },
    /// Kept as individual commands so cached geometry can interleave with all
    /// other painter operations without global pipeline reordering.
    Path {
        clip: ClipState,
        key: PathMeshKey,
        gradient: Option<GradientId>,
        instance: GpuPathInstance,
    },
    StencilRRect {
        clip: ClipState,
        instance: GpuRRectInstance,
        increment: bool,
    },
    StencilPath {
        clip: ClipState,
        key: PathMeshKey,
        instance: GpuPathInstance,
        increment: bool,
    },
    Offscreen {
        clip: ClipState,
        layer: incular_painting::LayerId,
        instance: GpuCompositeInstance,
    },
    RetainedLayerImage {
        clip: ClipState,
        key: usize,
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
    /// filters it into the effect cache entry of `layer`. The `Filtered`
    /// batch that follows composites the result.
    Backdrop {
        layer: incular_painting::LayerId,
        sample: incular_painting::BackdropSample,
        op: BackdropOp,
        region: BackdropRegion,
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
    Blur(GaussianBlur),
    /// `ImageFilter.matrix`: each output device pixel shows the backdrop at
    /// this transform of its position.
    Matrix(Transform, ImageSampling),
    /// A general filter (Flutter `ImageFilter.compose`, or a colour filter
    /// used as an image filter): its stages in application order, each over
    /// the whole target.
    Chain(std::sync::Arc<[BackdropStage]>),
}

/// One stage of a [`BackdropOp::Chain`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum BackdropStage {
    /// A Gaussian blur, sigma in logical pixels.
    Blur {
        blur: GaussianBlur,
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
    })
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
        PathMeshKind::Fill(_) | PathMeshKind::HardEdgeRect => 0.,
        PathMeshKind::Stroke {
            width,
            cap,
            join,
            miter_limit,
            device_linear,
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
        DrawBatch::Rectangles { clip, instances } if *clip != ClipState::Empty => {
            !instances.is_empty()
        }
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
            DrawBatch::Rectangles { clip, instances } if *clip != ClipState::Empty => {
                instances.len()
            }
            _ => 0,
        })
        .sum()
}
pub(crate) fn count_glyphs(batches: &[DrawBatch]) -> usize {
    batches
        .iter()
        .map(|batch| match batch {
            DrawBatch::Glyphs {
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
        .filter(|batch| {
            matches!(
                batch,
                DrawBatch::Path { clip, .. } | DrawBatch::StencilPath { clip, .. }
                    if *clip != ClipState::Empty
            )
        })
        .count()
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
        .count()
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

/// Appends a pixel-aligned rectangle (logical `instance.rect`, `scale`
/// physical pixels per logical pixel).
///
/// Rows of a list paint background, text, background, text. A rectangle
/// that no glyph of the text batch just before it touches is drawn before
/// that text instead, in the rectangle batch preceding it: the pixels are
/// identical because the two never overlap, and the row's draws collapse
/// from two per row to two in total.
pub(crate) fn append_rectangle(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    instance: RectangleInstance,
    scale: f32,
) {
    if let Some(DrawBatch::Rectangles {
        clip: old,
        instances,
    }) = batches.last_mut()
        && *old == clip
    {
        instances.push(instance);
    } else if let [
        ..,
        DrawBatch::Rectangles {
            clip: old,
            instances,
        },
        DrawBatch::Glyphs {
            bounds,
            instances: glyphs,
            ..
        },
    ] = batches.as_mut_slice()
        && *old == clip
        // Hard rectangles never sit in a slot; text that does may move.
        && same_slot(glyphs, 0)
        && !bounds.touches(rect_device_bounds(instance.rect, scale), 2.)
    {
        instances.push(instance);
    } else {
        batches.push(DrawBatch::Rectangles {
            clip,
            instances: vec![instance],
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
    if let Some(DrawBatch::Glyphs {
        clear: old_clear,
        page: old_page,
        clip: old_clip,
        instances,
        bounds,
    }) = batches.last_mut()
        && *old_page == page
        && *old_clip == clip
        && *old_clear == clear
        // Each text batch moves with one slot.
        && same_slot(instances, instance.slot)
    {
        bounds.add(glyph_bounds(&instance));
        instances.push(instance);
    } else {
        batches.push(DrawBatch::Glyphs {
            clear,
            page,
            clip,
            bounds: GlyphCoverage::new(glyph_bounds(&instance)),
            instances: vec![instance],
        });
    }
}
pub(crate) fn append_image(
    batches: &mut Vec<DrawBatch>,
    clip: ClipState,
    image: ImageId,
    sampling: ImageSampling,
    instance: GpuImageInstance,
    filter_params: Option<GpuColorMatrixParams>,
    make_binding: impl FnOnce(GpuColorMatrixParams) -> Option<wgpu::BindGroup>,
) {
    if let Some(DrawBatch::Images {
        image: old_image,
        sampling: old_sampling,
        clip: old_clip,
        instances,
        filter,
    }) = batches.last_mut()
        && *old_image == image
        && *old_sampling == sampling
        && *old_clip == clip
        && filter.as_ref().map(|filter| filter.params) == filter_params
    {
        instances.push(instance);
    } else if let [
        ..,
        DrawBatch::Images {
            image: old_image,
            sampling: old_sampling,
            clip: old_clip,
            instances,
            filter,
        },
        DrawBatch::Glyphs {
            bounds,
            instances: glyphs,
            ..
        },
    ] = batches.as_mut_slice()
        && *old_image == image
        && *old_sampling == sampling
        && *old_clip == clip
        && filter.as_ref().map(|filter| filter.params) == filter_params
        && same_slot(glyphs, instance.slot)
        // A row's icon (one shared image) followed by its label: as for
        // `append_rectangle`, an icon no earlier label touches joins the
        // icon batch ahead of that label. Antialiased image edges reach a
        // pixel past the quad; the pad clears that and glyph filtering.
        && !bounds.touches(
            quad_bounds(instance.rect, instance.affine, &instance.translation),
            3.,
        )
    {
        instances.push(instance);
    } else {
        let filter = if let Some(params) = filter_params {
            let Some(binding) = make_binding(params) else {
                return;
            };
            Some(std::sync::Arc::new(ImagePaintFilter { params, binding }))
        } else {
            None
        };
        batches.push(DrawBatch::Images {
            image,
            sampling,
            clip,
            instances: vec![instance],
            filter,
        });
    }
}
/// Whether the rounded-rectangle shader would take its square path for
/// `instance`: no corner has a radius.
pub(crate) fn is_square_rect(instance: &GpuRRectInstance) -> bool {
    instance.radii == [0.; 4]
}

/// Whether the glyphs of a text batch move with `slot`. A draw only moves
/// past text that stays where it is relative to the draw.
pub(crate) fn same_slot(glyphs: &[GpuGlyphInstance], slot: u32) -> bool {
    glyphs.first().is_some_and(|glyph| glyph.slot == slot)
}

/// Whether `instance` leaves its target unchanged: a solid fill whose colour
/// is fully transparent, drawn source-over.
pub(crate) fn rrect_is_invisible(instance: &GpuRRectInstance) -> bool {
    instance.options[0] == 0. && instance.color_a[3] == 0.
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
    if let Some(DrawBatch::RoundedRects {
        clip: old,
        gradient: old_gradient,
        instances,
    }) = batches.last_mut()
        && *old == clip
        && *old_gradient == gradient
    {
        instances.push(instance);
    } else if let [
        ..,
        DrawBatch::RoundedRects {
            clip: old,
            gradient: old_gradient,
            instances,
        },
        DrawBatch::Glyphs {
            bounds,
            instances: glyphs,
            ..
        },
    ] = batches.as_mut_slice()
        && *old == clip
        && *old_gradient == gradient
        && same_slot(glyphs, instance.slot)
        // The analytic quad's fringe reaches two device pixels past its
        // rectangle; one more stays clear of glyph filtering. As for
        // `append_rectangle`, a card or button background that no label
        // before it touches joins the background batch ahead of that label.
        && !bounds.touches(
            quad_bounds(instance.rect, instance.affine, &instance.translation),
            3.,
        )
    {
        instances.push(instance);
    } else {
        batches.push(DrawBatch::RoundedRects {
            clip,
            gradient,
            instances: vec![instance],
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
fn brush_has_repeated_offsets(brush: &Brush) -> bool {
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
        surface: [width, height, 0., 0.],
        color: incular_painting::working_rgba(Color::TRANSPARENT),
        gradient: [0.; 4],
        options: [0.; 4],
        gradient_ext: [0.; 4],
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
        surface: [
            surface[0],
            surface[1],
            0.,
            if (options[0] == 5. || brush_has_repeated_offsets(brush))
                && placement.transform.is_translation()
            {
                placement.scale
            } else {
                0.
            },
        ],
        color: incular_painting::working_rgba(color),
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
        surface: [surface[0], surface[1], w0 as f32, 0.],
        color: incular_painting::working_rgba(color),
        gradient: [ux as f32, uy as f32, 0., 0.],
        options: [0., -1., 0., 0.],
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
    let (color_a, color_b, gradient) = match brush {
        Brush::Solid(color) => (*color, *color, [0.; 4]),
        Brush::LinearGradient(g) => {
            let stops = g.stops.as_slice();
            let end = stops.last().expect("normalized stops").color;
            (
                stops[0].color,
                end,
                [
                    g.start.x * scale,
                    g.start.y * scale,
                    g.end.x * scale,
                    g.end.y * scale,
                ],
            )
        }
        Brush::RadialGradient(g) => {
            let stops = g.stops.as_slice();
            (
                stops[0].color,
                stops.last().expect("normalized stops").color,
                [
                    g.center.x * scale,
                    g.center.y * scale,
                    g.radius.max(0.) * scale,
                    0.,
                ],
            )
        }
        Brush::SweepGradient(g) => {
            let stops = g.stops.as_slice();
            (
                stops[0].color,
                stops.last().expect("normalized stops").color,
                [
                    g.center.x * scale,
                    g.center.y * scale,
                    g.start_angle,
                    g.end_angle.unwrap_or(0.),
                ],
            )
        }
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
        translation,
        // Mode 2 uses exact fragment coordinates for a sweep's start ray
        // when only placement translation (and device scale) is applied.
        surface: [
            width,
            height,
            0.,
            if (kind == 5. || brush_has_repeated_offsets(brush)) && transform.is_translation() {
                2.
            } else {
                0.
            },
        ],
        radii: [
            rrect.radii.top_left * scale,
            rrect.radii.top_right * scale,
            rrect.radii.bottom_right * scale,
            rrect.radii.bottom_left * scale,
        ],
        color_a: incular_painting::working_rgba(color_a),
        color_b: incular_painting::working_rgba(color_b),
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
                origin.x.floor() + f32::from(entry.bearing_x),
                origin.y.floor() - f32::from(entry.bearing_y) - f32::from(entry.height),
                f32::from(entry.width),
                f32::from(entry.height),
            ],
            affine: [1., 0., 0., 1.],
            translation: [0.; 2],
            // The unrounded baseline lets a slot round a vertical move again.
            surface: [
                surface.width,
                surface.height,
                (run.origin.y - offset.y + surface.transform.translation_offset().y)
                    * surface.scale,
                1.,
            ],
            uv: entry.uv_rect(),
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
        surface: [surface.width, surface.height, 0., 0.],
        uv: entry.uv_rect(),
        color: paint.color,
    }
}
impl GpuImageInstance {
    pub(crate) fn with_image_sampling(mut self, sampling: ImageSampling, mip_lod: f32) -> Self {
        self.translation[2] = match sampling {
            ImageSampling::Nearest => -1.,
            ImageSampling::MatrixCubic => 1.,
            ImageSampling::LinearMipmap => 2.,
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

    pub(crate) fn with_source_clamp(mut self, clamp: bool) -> Self {
        let flags = self.surface[3] as u32;
        self.surface[3] = ((flags & !1) | u32::from(clamp)) as f32;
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
                self.surface[3] = ((self.surface[3] as u32) | 2) as f32;
            }
        }
        self
    }

    /// This draw faded by an opacity layer folded into it. The third
    /// surface component carries the fade: zero for an opaque draw.
    pub(crate) fn with_opacity(mut self, opacity: f32) -> Self {
        self.surface[2] = 1. - opacity;
        self
    }
}

pub(crate) fn image_instance(
    destination: Rect,
    source: Rect,
    image: &ImageHandle,
    width: f32,
    height: f32,
    scale: f32,
    transform: Transform,
) -> GpuImageInstance {
    let image_width = image.decoded().width() as f32;
    let image_height = image.decoded().height() as f32;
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
        surface: [width, height, 0., 0.],
        // Decoders and wgpu texture uploads both use top-to-bottom rows, while
        // the quad is Y-down in NDC, so UV Y is intentionally not flipped.
        uv: [
            source.origin.x / image_width,
            source.origin.y / image_height,
            (source.origin.x + source.size.width) / image_width,
            (source.origin.y + source.size.height) / image_height,
        ],
    }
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
        // Negative mode uses the three available vec4 payloads as columns;
        // the shared affine upload layout and clip fields remain unchanged.
        rect: [u[0], u[1], u[2], 0.],
        uv: [
            -(border / f64::from(source.width)) as f32,
            -(border / f64::from(source.height)) as f32,
            (1. + border / f64::from(source.width)) as f32,
            (1. + border / f64::from(source.height)) as f32,
        ],
        alpha: [1., v[0], v[1], v[2]],
        color: [base[0], base[1], base[2], 0.],
        options: [
            if transparent_edge { -2. } else { -1. },
            0.,
            2. / parent.width as f32,
            2. / parent.height as f32,
        ],
        clip_rect: [0.; 4],
        clip_radii: [0.; 4],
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
        alpha: [normalize_opacity(alpha), 0., 0., 0.],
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
        alpha: [1., 0., 0., 0.],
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

#[cfg(test)]
#[path = "sweep_sector_test.rs"]
mod sweep_sector_test;

#[cfg(test)]
mod hairline_tests {
    use super::*;

    #[test]
    fn hairline_cache_keys_include_device_scaling_but_not_translation() {
        let kind = |width, transform, scale| {
            stroke_mesh_kind(
                Stroke {
                    width,
                    ..Stroke::default()
                },
                PathPlacement { transform, scale },
            )
        };
        let translated = Transform::translation(Offset::new(213., -17.));
        let stretched = Transform::scale_non_uniform(2., 3.);
        assert_eq!(kind(0., Transform::IDENTITY, 1.), kind(0., translated, 1.));
        assert_eq!(
            kind(-0., Transform::IDENTITY, 1.),
            kind(0., Transform::IDENTITY, 1.)
        );
        assert_ne!(
            kind(0., Transform::IDENTITY, 1.),
            kind(0., Transform::IDENTITY, 2.)
        );
        assert_ne!(kind(0., Transform::IDENTITY, 1.), kind(0., stretched, 1.));
        assert_eq!(kind(2., Transform::IDENTITY, 1.), kind(2., stretched, 2.));
        assert!(kind(0., Transform::scale(0.), 1.).is_none());
        assert!(kind(-1., Transform::IDENTITY, 1.).is_none());
    }
}

#[cfg(all(test, not(incular_d3d11)))]
#[path = "hairline_readback_test.rs"]
mod hairline_readback_test;

/// Device bounds of one glyph quad; NaN geometry covers everything.
fn glyph_bounds(instance: &GpuGlyphInstance) -> [f32; 4] {
    let bounds = quad_bounds(instance.rect, instance.affine, &instance.translation);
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
    lines: Vec<[f32; 4]>,
}

impl GlyphCoverage {
    /// Past this many lines, glyphs widen the last box: still conservative,
    /// and an overlap test never scans more than this many boxes.
    const MAX_LINES: usize = 64;

    pub(crate) fn new(glyph: [f32; 4]) -> Self {
        Self {
            union: glyph,
            lines: vec![glyph],
        }
    }

    pub(crate) fn add(&mut self, glyph: [f32; 4]) {
        self.union = union_bounds(self.union, glyph);
        let full = self.lines.len() == Self::MAX_LINES;
        let last = self.lines.last_mut().expect("coverage has a line");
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
            self.lines.push(glyph);
        }
    }

    /// Adds the coverage of another batch, line by line: as conservative
    /// as adding its glyphs, without measuring each one again.
    pub(crate) fn extend(&mut self, other: &Self) {
        for line in &other.lines {
            self.add(*line);
        }
    }

    /// Whether device bounds `other` come within `pad` pixels of any glyph.
    pub(crate) fn touches(&self, other: [f32; 4], pad: f32) -> bool {
        bounds_within(other, self.union, pad)
            && self
                .lines
                .iter()
                .any(|line| bounds_within(other, *line, pad))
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
