use super::*;

#[derive(Clone, Copy)]
enum OffscreenPurpose {
    FilterSource,
    Group(&'static str),
}

#[cfg(not(incular_d3d11))]
use crate::affine_oval::AffineOvalClip;
#[cfg(not(incular_d3d11))]
use crate::convex_clip::{ConvexClip, LinearClip, hard_rectangle_edges};
#[cfg(not(incular_d3d11))]
use incular_painting::EllipticalRRectClip;

#[cfg(not(incular_d3d11))]
#[expect(
    clippy::large_enum_variant,
    reason = "short retained clip nodes stay on the stack"
)]
pub(super) enum AnalyticPathClip {
    Convex(ConvexClip),
    Linear(LinearClip),
}

#[cfg(not(incular_d3d11))]
impl AnalyticPathClip {
    pub(super) fn new(
        path: &Path,
        rule: FillRule,
        transform: Transform,
        scale: f32,
    ) -> Option<Self> {
        ConvexClip::new(path, transform, scale)
            .map(Self::Convex)
            .or_else(|| LinearClip::new(path, rule, transform, scale).map(Self::Linear))
    }

    fn bounds(&self) -> Rect {
        match self {
            Self::Convex(clip) => clip.bounds,
            Self::Linear(clip) => clip.bounds,
        }
    }
}

fn placed_clip_children(
    commands: &[PaintCommand],
    transform: Transform,
) -> (std::borrow::Cow<'_, [PaintCommand]>, Offset) {
    if transform.is_translation() {
        return (commands.into(), transform.translation_offset());
    }
    (
        [
            &[PaintCommand::PushTransform { transform }][..],
            commands,
            &[PaintCommand::PopTransform][..],
        ]
        .concat()
        .into(),
        Offset::ZERO,
    )
}

fn clip_raster_generation<const N: usize>(generation: u64, transforms: [Transform; N]) -> u64 {
    // Offscreen child pictures are rasterized in device space. A change
    // such as an opposite rotation can keep both backing dimensions.
    if transforms
        .iter()
        .all(|transform| transform.is_translation())
    {
        return generation;
    }
    transforms
        .into_iter()
        .flat_map(Transform::coefficients)
        .fold(generation, |key, component| {
            key.rotate_left(13).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ component.to_bits()
        })
}

const AXIS_AA_RECT_SHADER_KIND: u32 = 2;

#[cfg(not(incular_d3d11))]
type DestinationClipScopes = incular_core::fast_hash::FastHashSet<*const PaintCommand>;

/// Mark clips enclosing a destination replacement that cannot use a soft
/// mask. Propagate once at each clip close rather than rescanning ranges.
/// The commands of shared pictures count where the picture stands. A clip is
/// named by its push command, which stays in place while the scene is lowered.
#[cfg(not(incular_d3d11))]
fn clips_with_unmasked_destinations(commands: &[PaintCommand]) -> DestinationClipScopes {
    let mut affected = DestinationClipScopes::default();
    let mut clips = Vec::<(*const PaintCommand, bool)>::new();
    for command in incular_rendering::expand_pictures(commands) {
        match command {
            PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. } => clips.push((std::ptr::from_ref(command), false)),
            PaintCommand::PopClip => {
                if let Some((start, true)) = clips.pop() {
                    affected.insert(start);
                    if let Some((_, marked)) = clips.last_mut() {
                        *marked = true;
                    }
                }
            }
            command
                if matches!(
                    command,
                    PaintCommand::PushBlend { mode, .. }
                        if !matches!(mode, BlendMode::Src | BlendMode::Clear | BlendMode::SrcOver)
                ) || matches!(
                    command,
                    PaintCommand::PushBackdropFilter { blend_mode, enabled: true, .. }
                        if !crate::diagnostics::supports_backdrop_blend(*blend_mode)
                ) =>
            {
                if let Some((_, marked)) = clips.last_mut() {
                    *marked = true;
                }
            }
            _ => {}
        }
    }
    affected
}

/// Whether the clip that `push` opens must keep binary coverage because a
/// destination pass inside it cannot apply a soft mask.
#[cfg(not(incular_d3d11))]
fn clip_scope_requires_binary_coverage(
    scene: &[PaintCommand],
    push: &PaintCommand,
    has_destination_effect: &mut Option<bool>,
    scopes: &mut Option<DestinationClipScopes>,
) -> bool {
    *has_destination_effect.get_or_insert_with(|| reads_destination(scene))
        && scopes
            .get_or_insert_with(|| clips_with_unmasked_destinations(scene))
            .contains(&std::ptr::from_ref(push))
}

enum AnalyticClip {
    Rounded([f32; 4]),
    Oval,
    #[cfg(not(incular_d3d11))]
    AffineOval(AffineOvalClip),
}

impl AnalyticClip {
    fn shader_parts(self) -> ([f32; 4], u32) {
        match self {
            Self::Rounded(radii) if radii == [0.; 4] => (radii, AXIS_AA_RECT_SHADER_KIND),
            Self::Rounded(radii) => (radii, 0),
            Self::Oval => ([0.; 4], 1),
            #[cfg(not(incular_d3d11))]
            Self::AffineOval(oval) => (oval.normalized_inverse, 3),
        }
    }

    fn shader_rect(&self, rect: Rect, scale: f32) -> [f32; 4] {
        match self {
            #[cfg(not(incular_d3d11))]
            Self::AffineOval(oval) => oval.shader_rect(scale),
            _ => [
                rect.origin.x * scale,
                rect.origin.y * scale,
                rect.size.width * scale,
                rect.size.height * scale,
            ],
        }
    }
}

#[cfg(not(incular_d3d11))]
fn scissor_matches_analytic_rect(rect: Rect, scale: f32) -> bool {
    let x = rect.origin.x * scale;
    let y = rect.origin.y * scale;
    let right = (rect.origin.x + rect.size.width) * scale;
    let bottom = (rect.origin.y + rect.size.height) * scale;
    // The shader scales origin and size separately. Only fold when its
    // reconstructed edges also match the exact scissor edges.
    right > x
        && bottom > y
        && [x, y, right, bottom].into_iter().all(|n| n.fract() == 0.)
        && right == x + rect.size.width * scale
        && bottom == y + rect.size.height * scale
}

#[cfg(not(incular_d3d11))]
fn near_integral_clip_scissor(rect: Rect, scale: f32, parent: ClipState) -> Option<Rect> {
    let hard_parent = match parent {
        ClipState::Unbounded => true,
        ClipState::Rect(clip) => clip.soft == 0 && device_pixel_aligned(clip.rect, scale),
        _ => false,
    };
    if !hard_parent {
        return None;
    }
    let edges = [
        rect.origin.x,
        rect.origin.y,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ]
    .map(|edge| edge * scale);
    // Skia folds a nominally antialiased rect into its binary clip when
    // all four edges land in this half-open quarter-pixel interval.
    if !edges.iter().all(|edge| {
        let biased = edge + 0.125;
        biased - biased.floor() < 0.25
    }) {
        return None;
    }
    let [left, top, right, bottom] = edges.map(|edge| (edge.round()) / scale);
    let snapped = Rect::from_origin_size(
        Offset::new(left, top),
        Size::new((right - left).max(0.), (bottom - top).max(0.)),
    );
    (snapped.size.width == 0.
        || snapped.size.height == 0.
        || scissor_matches_analytic_rect(snapped, scale))
    .then_some(snapped)
}

fn affine_rect_has_finite_inverse(transform: Transform) -> bool {
    let [a, b, c, d, e, f] = transform.to_kurbo().as_coeffs();
    let determinant = a * d - b * c;
    let products = ((a * d).abs() + (b * c).abs()).max(1.);
    // Keep a margin for converting the matrix to shader precision. Nearly
    // singular placements retain the existing path instead of padding a
    // quad by the inverse of a determinant that rounds to zero on the GPU.
    determinant.abs() >= 1e-6 * products
        && [a, b, c, d].into_iter().all(|value| value.abs() <= 10_000.)
        && e.is_finite()
        && f.is_finite()
}

/// Whether any command of the scene, including shared pictures, reads the
/// destination. Anti-aliased clips stay hard-edged in such scenes.
#[cfg(not(incular_d3d11))]
fn reads_destination(scene: &[PaintCommand]) -> bool {
    incular_rendering::expand_pictures(scene).any(|command| {
        matches!(
            command,
            PaintCommand::PushBlend { .. } | PaintCommand::PushBackdropFilter { .. }
        )
    })
}

pub(super) fn shader_mask_needs_stencil(bounds: Rect, placement: Transform, scale: f32) -> bool {
    let [_, b, c, _, _, _] = placement.to_kurbo().as_coeffs();
    b != 0. || c != 0. || !device_pixel_aligned(bounds, scale)
}

pub(super) fn shader_mask_fill_instance(
    square: RRect,
    shader: &Brush,
    placement: Transform,
    scale: f32,
    target: Size,
) -> GpuRRectInstance {
    let mut instance = rrect_instance(
        square,
        shader,
        placement,
        scale,
        target.width,
        target.height,
    );
    // Mask rectangles use hard coverage. Gradient colors additionally
    // dither into the isolated mask texture, without moving the edge.
    let gradient = !matches!(shader, Brush::Solid(_));
    instance.set_coverage(if gradient { 2 } else { 1 });
    if gradient && placement.is_translation() {
        instance.set_mode(2);
    }
    instance
}

impl WgpuRenderer {
    fn push_hard_round_rect_mask(
        &mut self,
        parent: ClipState,
        rrect: RRect,
        transform: Transform,
        scale: f32,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(ClipState, Option<ClipMask>), RendererError> {
        if rrect.rect.size.width <= 0. || rrect.rect.size.height <= 0. {
            return Ok((ClipState::Empty, None));
        }
        // The stencil uses the full affine, so its scissor only bounds it.
        let scissor = intersect_clip_with_rect(
            parent,
            ClipRect::hard(transform.transform_rect_bbox(rrect.rect)),
        );
        if scissor == ClipState::Empty {
            return Ok((ClipState::Empty, None));
        }
        let depth = stencil_depth(parent);
        if depth == MAX_STENCIL_CLIP_DEPTH {
            return Err(RendererError::StencilDepthOverflow);
        }
        let instance = rrect_instance(
            rrect,
            &Brush::Solid(Color::TRANSPARENT),
            transform,
            scale,
            self.target_width as f32,
            self.target_height as f32,
        );
        batches.push(DrawBatch::StencilRRect {
            clip: parent,
            instance,
            increment: true,
        });
        self.counters.stencil_depth_max = self.counters.stencil_depth_max.max(u64::from(depth + 1));
        Ok((
            with_stencil_depth(scissor, depth + 1),
            Some(ClipMask::RRect(instance)),
        ))
    }

    /// A convex path writes a descriptor plus its scan edges or planes into
    /// the already bound clip buffer; unrelated analytic shapes keep the
    /// same per-node stride and do not allocate a mask texture.
    #[cfg(not(incular_d3d11))]
    pub(super) fn push_convex_clip(
        &mut self,
        parent: ClipState,
        shape: ConvexClip,
        scale: f32,
    ) -> ClipState {
        let guard = 1. / scale;
        let bounds = Rect::from_origin_size(
            shape.bounds.origin - Offset::new(guard, guard),
            Size::new(
                shape.bounds.size.width + 2. * guard,
                shape.bounds.size.height + 2. * guard,
            ),
        );
        if intersect_clip_with_rect(parent, ClipRect::hard(bounds)) == ClipState::Empty {
            return ClipState::Empty;
        }
        // Index zero in the GPU table is reserved for the empty stack.
        let first = self.soft_clips.len() as u32 + 1;
        if let Some(scan) = shape.scan {
            let count = match scan.shape & 7 {
                0 => 8,
                count => count as usize,
            };
            for i in 0..count {
                let vertex = scan.vertices[i];
                self.soft_clips.push(GpuSoftClip {
                    rect: [vertex.x as f32, vertex.y as f32, scan.slopes[i], 0.],
                    radii: [0.; 4],
                    link: [0; 4],
                });
            }
            // Keep the cheaply accepted interior strictly away from the
            // quantized edges, not just from the true geometric planes.
            self.soft_clips.push(GpuSoftClip {
                rect: [
                    shape.inner[0],
                    shape.inner[1],
                    shape.inner[2] - 1.,
                    shape.inner[3] - 1.,
                ],
                radii: [scan.edge_drift as f32 + 1. / 32., 0., 0., 0.],
                link: [parent.soft_index(), 6, first, scan.shape],
            });
        } else {
            let planes = shape.planes();
            self.soft_clips
                .extend(planes.iter().map(|plane| GpuSoftClip {
                    rect: [plane.anchor[0], plane.anchor[1], 0., 0.],
                    radii: [plane.normal[0], plane.normal[1], 0., 0.],
                    link: [0; 4],
                }));
            self.soft_clips.push(GpuSoftClip {
                rect: shape.inner,
                radii: [0.; 4],
                link: [parent.soft_index(), 4, first, planes.len() as u32],
            });
        }
        intersect_clip_with_rect(
            parent,
            ClipRect {
                rect: bounds,
                soft: self.soft_clips.len() as u32,
            },
        )
    }

    #[cfg(not(incular_d3d11))]
    fn can_scan_path_clip(&self, bounds: Rect, parent: ClipState, scale: f32) -> bool {
        // The fixed scan establishes edge slopes from the original
        // endpoints. Do not use it when an ancestor or target might
        // crop those endpoints before quantization.
        let contains = |rect: Rect| {
            bounds.origin.x >= rect.origin.x
                && bounds.origin.y >= rect.origin.y
                && bounds.origin.x + bounds.size.width <= rect.origin.x + rect.size.width
                && bounds.origin.y + bounds.size.height <= rect.origin.y + rect.size.height
        };
        let target = Rect::from_origin_size(
            Offset::ZERO,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        self.target_width <= 16_384
            && self.target_height <= 16_384
            && contains(target)
            && match parent {
                ClipState::Unbounded => true,
                ClipState::Rect(ClipRect { rect, soft: 0 }) => contains(rect),
                _ => false,
            }
    }

    #[cfg(not(incular_d3d11))]
    fn plan_analytic_path_clip(
        &self,
        path: &Path,
        rule: FillRule,
        transform: Transform,
        parent: ClipState,
        scale: f32,
    ) -> Option<(AnalyticPathClip, bool)> {
        let shape = AnalyticPathClip::new(path, rule, transform, scale)?;
        let fixed_scan = if let AnalyticPathClip::Linear(linear) = &shape {
            let fixed = linear.quantized.is_some()
                && self.can_scan_path_clip(
                    crate::compositor::uniform_outset(linear.bounds, 1. / scale),
                    parent,
                    scale,
                );
            if !fixed && linear.rectangles.is_none() && linear.edges().is_empty() {
                // Crossing shapes have no geometric soft-clip representation.
                return None;
            }
            fixed
        } else {
            false
        };
        Some((shape, fixed_scan))
    }

    #[cfg(not(incular_d3d11))]
    fn push_analytic_path_clip(
        &mut self,
        parent: ClipState,
        shape: AnalyticPathClip,
        fixed_scan: bool,
        scale: f32,
    ) -> ClipState {
        let shape = match shape {
            AnalyticPathClip::Convex(convex) => {
                return self.push_convex_clip(parent, convex, scale);
            }
            AnalyticPathClip::Linear(linear) => linear,
        };
        let bounds = crate::compositor::uniform_outset(shape.bounds, 1. / scale);
        if intersect_clip_with_rect(parent, ClipRect::hard(bounds)) == ClipState::Empty {
            return ClipState::Empty;
        }
        if let Some(pair) = shape.rectangles {
            self.soft_clips.push(GpuSoftClip {
                rect: pair.first,
                radii: pair.second,
                link: [parent.soft_index(), 8, u32::from(pair.overlap_cancels), 0],
            });
        } else if fixed_scan && let Some(scan) = shape.quantized {
            let first = self.soft_clips.len() as u32 + 1;
            self.soft_clips
                .extend(scan.edges[..scan.len].iter().map(|edge| GpuSoftClip {
                    rect: edge.points,
                    radii: [
                        edge.phase_start[0] as f32,
                        edge.phase_start[1] as f32,
                        0.,
                        0.,
                    ],
                    link: [edge.slope as u32, edge.reciprocal, edge.winding as u32, 0],
                }));
            let (first_row_y, row_count) =
                if let Some(rows) = scan.crossing_rows {
                    let row_count = rows.phases.len() as f32;
                    self.soft_clips.extend(rows.phases.into_iter().map(
                        |[quarters, halves, cuts]| GpuSoftClip {
                            rect: [0.; 4],
                            radii: [0.; 4],
                            link: [quarters, halves, cuts, 0],
                        },
                    ));
                    (rows.first_row as f32, row_count)
                } else {
                    (0., 0.)
                };
            // Crossing row records start immediately after the edge table.
            self.soft_clips.push(GpuSoftClip {
                rect: [first_row_y, row_count, 0., 0.],
                radii: [f32::from(u8::from(scan.even_odd)), 0., 0., 0.],
                link: [parent.soft_index(), 9, first, scan.len as u32],
            });
        } else {
            let first = self.soft_clips.len() as u32 + 1;
            self.soft_clips
                .extend(shape.edges().iter().map(|edge| GpuSoftClip {
                    rect: *edge,
                    radii: [0.; 4],
                    link: [0; 4],
                }));
            self.soft_clips.push(GpuSoftClip {
                rect: [0.; 4],
                radii: [0.; 4],
                link: [parent.soft_index(), 7, first, shape.edges().len() as u32],
            });
        }
        intersect_clip_with_rect(
            parent,
            ClipRect {
                rect: bounds,
                soft: self.soft_clips.len() as u32,
            },
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "clip lowering shares the frame's placement and batch state"
    )]
    fn subtract_rect_clip(
        &mut self,
        parent: ClipState,
        rect: Rect,
        transform: Transform,
        scale: f32,
        is_anti_alias: bool,
        reads_destination: bool,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(ClipState, Option<ClipMask>), RendererError> {
        if parent == ClipState::Empty
            || rect.size.width <= 0.
            || rect.size.height <= 0.
            || !scale.is_finite()
            || scale <= 0.
            || !transform.has_drawable_area()
        {
            return Ok((parent, None));
        }
        let Some(bounds) = transform.try_transform_rect_bbox(rect) else {
            return Ok((parent, None));
        };
        let target = Rect::from_origin_size(
            Offset::ZERO,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        let target_parent = intersect_clip_with_rect(parent, ClipRect::hard(target));
        if intersect_clip_with_rect(
            target_parent,
            ClipRect::hard(crate::compositor::uniform_outset(bounds, 1. / scale)),
        ) == ClipState::Empty
        {
            return Ok((parent, None));
        }

        #[cfg(not(incular_d3d11))]
        if !reads_destination {
            let [_, b, c, _, _, _] = transform.coefficients();
            let mut soft = false;
            if b == 0. && c == 0. {
                let edges = [
                    bounds.origin.x * scale,
                    bounds.origin.y * scale,
                    (bounds.origin.x + bounds.size.width) * scale,
                    (bounds.origin.y + bounds.size.height) * scale,
                ];
                // A fractional edge within one eighth of an integer
                // does not promote an otherwise hard clip to an AA clip.
                let is_anti_alias = is_anti_alias
                    && !(parent.soft_index() == 0
                        && edges.iter().all(|&edge| {
                            let phase = edge + 0.125;
                            phase - phase.floor() < 0.25
                        }));
                let edges = if is_anti_alias {
                    let x = |v: f32| (v * 256.).trunc() / 256.;
                    let y = |v: f32| ((v * 256.).trunc() / 64. + 0.5).floor() / 4.;
                    [x(edges[0]), y(edges[1]), x(edges[2]), y(edges[3])]
                } else {
                    edges.map(|edge| (edge + 0.5).floor())
                };
                self.soft_clips.push(GpuSoftClip {
                    rect: edges,
                    radii: [0.; 4],
                    link: [parent.soft_index(), 10, u32::from(is_anti_alias), 0],
                });
                soft = true;
            } else if is_anti_alias
                && let Some(scan) = ConvexClip::rectangle_scan(rect, transform, scale)
            {
                let first = self.soft_clips.len() as u32 + 1;
                self.soft_clips
                    .extend(
                        scan.vertices
                            .into_iter()
                            .zip(scan.slopes)
                            .map(|(vertex, slope)| GpuSoftClip {
                                rect: [vertex.x as f32, vertex.y as f32, slope, 0.],
                                radii: [0.; 4],
                                link: [0; 4],
                            }),
                    );
                self.soft_clips.push(GpuSoftClip {
                    rect: [0., 0., -1., -1.],
                    radii: [scan.edge_drift as f32 + 1. / 32., 0., 0., 0.],
                    link: [parent.soft_index(), 11, first, scan.shape],
                });
                soft = true;
            } else if !is_anti_alias
                && let Some(edges) = hard_rectangle_edges(rect, transform, scale)
            {
                let first = self.soft_clips.len() as u32 + 1;
                self.soft_clips
                    .extend(edges.into_iter().map(|edge| GpuSoftClip {
                        rect: [edge.rows[0] as f32, edge.rows[1] as f32, 0., 0.],
                        radii: [0.; 4],
                        link: [edge.x as u32, edge.slope as u32, 0, 0],
                    }));
                self.soft_clips.push(GpuSoftClip {
                    rect: [0.; 4],
                    radii: [0.; 4],
                    link: [parent.soft_index(), 12, first, 0],
                });
                soft = true;
            }
            if soft {
                // A subtraction must retain the parent's scissor. The
                // hole's own bounds cannot bound the visible contents.
                let state = intersect_clip_with_rect(
                    target_parent,
                    ClipRect {
                        rect: target,
                        soft: self.soft_clips.len() as u32,
                    },
                );
                return Ok((state, None));
            }
        }
        #[cfg(incular_d3d11)]
        let _ = (is_anti_alias, reads_destination);

        // Destination-reading effects cannot use a fractional source clip.
        // Draw the complement into the ordinary nested winding stencil.
        let depth = stencil_depth(target_parent);
        if depth == MAX_STENCIL_CLIP_DEPTH {
            return Err(RendererError::StencilDepthOverflow);
        }
        let mut hole = Path::builder();
        hole.add_rect(rect);
        let mut inverse = Path::builder();
        inverse.add_rect(target);
        inverse.add_path(&hole.build(), Offset::ZERO, Some(transform));
        let inverse = inverse.build();
        let key = PathMeshKey {
            path: inverse.id(),
            kind: PathMeshKind::Fill(FillRule::EvenOdd),
        };
        if !self.ensure_path_mesh(key, &inverse) {
            return Ok((ClipState::Empty, None));
        }
        let instance = clip_path_instance(
            Transform::IDENTITY,
            scale,
            self.target_width as f32,
            self.target_height as f32,
        );
        batches.push(DrawBatch::StencilPath {
            clip: target_parent,
            key,
            instance,
            more: Vec::new(),
            increment: true,
        });
        self.counters.stencil_depth_max = self.counters.stencil_depth_max.max(u64::from(depth + 1));
        Ok((
            with_stencil_depth(target_parent, depth + 1),
            Some(ClipMask::Path { key, instance }),
        ))
    }

    /// Two entries in the shared analytic clip buffer: one for four radii
    /// pairs, one for the inverse affine, extent, origin, and parent.
    #[cfg(not(incular_d3d11))]
    fn push_elliptical_rrect_clip(
        &mut self,
        parent: ClipState,
        shape: &EllipticalRRectClip,
        transform: Transform,
        scale: f32,
    ) -> Option<ClipState> {
        let transform = transform.then(shape.transform);
        if !affine_rect_has_finite_inverse(transform) || !scale.is_finite() || scale <= 0. {
            return None;
        }
        let [a, b, c, d, _, _] = transform.inverse()?.coefficients();
        let inverse = [a, c, b, d].map(|value| (value / f64::from(scale)) as f32);
        let origin = transform.transform_point(shape.rect.origin);
        let origin = Offset::new(origin.x * scale, origin.y * scale);
        if !inverse.iter().all(|value| value.is_finite())
            || !origin.x.is_finite()
            || !origin.y.is_finite()
        {
            return None;
        }
        let rect = transform.try_transform_rect_bbox(shape.rect)?;
        let guard = 1. / scale;
        let bounds = Rect::from_origin_size(
            rect.origin - Offset::new(guard, guard),
            Size::new(rect.size.width + 2. * guard, rect.size.height + 2. * guard),
        );
        if intersect_clip_with_rect(parent, ClipRect::hard(bounds)) == ClipState::Empty {
            return Some(ClipState::Empty);
        }
        let corner_index = self.soft_clips.len() as u32 + 1;
        let [tl, tr, br, bl] = shape.radii;
        self.soft_clips.push(GpuSoftClip {
            rect: [tl[0], tr[0], br[0], bl[0]],
            radii: [tl[1], tr[1], br[1], bl[1]],
            link: [0; 4],
        });
        self.soft_clips.push(GpuSoftClip {
            rect: [
                origin.x,
                origin.y,
                shape.rect.size.width,
                shape.rect.size.height,
            ],
            radii: inverse,
            link: [parent.soft_index(), 5, corner_index, 0],
        });
        Some(intersect_clip_with_rect(
            parent,
            ClipRect {
                rect: bounds,
                soft: self.soft_clips.len() as u32,
            },
        ))
    }

    #[cfg(not(incular_d3d11))]
    fn push_analytic_clip(
        &mut self,
        parent: ClipState,
        rect: Rect,
        scale: f32,
        shape: AnalyticClip,
    ) -> ClipState {
        if !(rect.size.width > 0.
            && rect.size.height > 0.
            && rect.size.width.is_finite()
            && rect.size.height.is_finite()
            && rect.origin.x.is_finite()
            && rect.origin.y.is_finite())
        {
            return ClipState::Empty;
        }
        let guard = 1. / scale;
        let bounds = Rect::from_origin_size(
            rect.origin - Offset::new(guard, guard),
            Size::new(rect.size.width + 2. * guard, rect.size.height + 2. * guard),
        );
        if intersect_clip_with_rect(parent, ClipRect::hard(bounds)) == ClipState::Empty {
            return ClipState::Empty;
        }
        let shader_rect = shape.shader_rect(rect, scale);
        let (radii, shape) = shape.shader_parts();
        self.soft_clips.push(GpuSoftClip {
            rect: shader_rect,
            radii,
            link: [parent.soft_index(), shape, 0, 0],
        });
        intersect_clip_with_rect(
            parent,
            ClipRect {
                rect: bounds,
                soft: self.soft_clips.len() as u32,
            },
        )
    }

    #[cfg(not(incular_d3d11))]
    pub(super) fn push_hard_oval_clip(
        &mut self,
        parent: ClipState,
        local: Rect,
        transform: Transform,
        scale: f32,
    ) -> Option<ClipState> {
        let [_, b, c, _, _, _] = transform.coefficients();
        if !scale.is_finite() || scale <= 0. || !transform.has_drawable_area() {
            return None;
        }
        let rect = transform.try_transform_rect_bbox(local)?;
        let Some(visible) =
            clip_device_region(parent, scale, self.target_width, self.target_height)
        else {
            return Some(ClipState::Empty);
        };
        // Use an exact integer raster bound where it is known. A single
        // axis AA rectangle on the quarter-pixel grid has a known nonempty
        // mask bound, independent of the one-pixel shader scissor guard.
        let soft_rect_bounds = if let ClipState::Rect(rect) = parent
            && let Some(index) = rect.soft.checked_sub(1)
            && let Some(node) = self.soft_clips.get(index as usize)
            && node.link[0] == 0
            && node.link[1] == AXIS_AA_RECT_SHADER_KIND
        {
            let [x, y, w, h] = node.rect;
            let edges = [x, y, x + w, y + h];
            let [l, t, r, b] = [x.floor(), y.floor(), (x + w).ceil(), (y + h).ceil()];
            let state = rect.rect;
            let [sl, st, sr, sb] = [
                state.origin.x,
                state.origin.y,
                state.origin.x + state.size.width,
                state.origin.y + state.size.height,
            ]
            .map(|edge| edge * scale);
            // The accumulated scissor may also contain a hard ancestor.
            // If it cuts into these pixels, its edge must be integral.
            (edges.iter().all(|edge| (*edge * 4.).fract() == 0.)
                && (sl <= l || sl.fract() == 0.)
                && (st <= t || st.fract() == 0.)
                && (sr >= r || sr.fract() == 0.)
                && (sb >= b || sb.fract() == 0.))
                .then_some([l, t, r, b])
        } else {
            None
        };
        let integer_crop = self.offscreen_nesting_depth == 0
            && self.target_origin == self.scene_origin
            && (soft_rect_bounds.is_some()
                || match parent {
                    ClipState::Unbounded => true,
                    ClipState::Rect(parent) if parent.soft == 0 => {
                        device_pixel_aligned(parent.rect, scale)
                    }
                    _ => false,
                });
        let mut device_clip = [
            visible.x as f32,
            visible.y as f32,
            (visible.x + visible.width) as f32,
            (visible.y + visible.height) as f32,
        ];
        if integer_crop && let Some([l, t, r, b]) = soft_rect_bounds {
            // The original soft node remains linked to the oval below.
            device_clip = [
                device_clip[0].max(l),
                device_clip[1].max(t),
                device_clip[2].min(r),
                device_clip[3].min(b),
            ];
            if device_clip[0] >= device_clip[2] || device_clip[1] >= device_clip[3] {
                return Some(ClipState::Empty);
            }
        }
        let oval = if b == 0. && c == 0. {
            // The canonical device rect already absorbs an axis reflection.
            crate::hard_curve::HardCurveScan::new(rect, scale, device_clip, integer_crop)
        } else {
            crate::hard_curve::HardCurveScan::from_affine(
                local,
                transform,
                scale,
                device_clip,
                integer_crop,
            )
        }?;
        Some(self.push_hard_curve_scan(parent, rect, scale, oval))
    }

    #[cfg(not(incular_d3d11))]
    pub(super) fn push_hard_rounded_rect_fill_clip(
        &mut self,
        parent: ClipState,
        shape: &EllipticalRRectClip,
        transform: Transform,
        scale: f32,
    ) -> Option<(ClipState, Rect)> {
        let transform = transform.then(shape.transform);
        let [a, b, c, d, ..] = transform.coefficients();
        if !scale.is_finite() || scale <= 0. || !transform.has_drawable_area() {
            return None;
        }
        let rect = transform.try_transform_rect_bbox(shape.rect)?;
        let visible = clip_device_region(parent, scale, self.target_width, self.target_height)?;
        let device_clip = [
            visible.x as f32,
            visible.y as f32,
            (visible.x + visible.width) as f32,
            (visible.y + visible.height) as f32,
        ];
        let scan = if b == 0. && c == 0. && a > 0. && d > 0. {
            let radii = shape.radii.map(|[x, y]| [x * a as f32, y * d as f32]);
            crate::hard_curve::HardCurveScan::rounded_rect(rect, radii, scale, device_clip)
        } else {
            crate::hard_curve::HardCurveScan::rounded_rect_from_affine(
                shape.rect,
                shape.radii,
                transform,
                scale,
                device_clip,
            )
        }?;
        Some((self.push_hard_curve_scan(parent, rect, scale, scan), rect))
    }

    #[cfg(not(incular_d3d11))]
    fn push_hard_curve_scan(
        &mut self,
        parent: ClipState,
        rect: Rect,
        scale: f32,
        scan: crate::hard_curve::HardCurveScan,
    ) -> ClipState {
        if scan.left.is_empty() || scan.right.is_empty() {
            return ClipState::Empty;
        }
        let first = self.soft_clips.len() as u32 + 1;
        let left = scan.left.len() as u32;
        let right = scan.right.len() as f32;
        self.soft_clips.extend(
            scan.left
                .into_iter()
                .chain(scan.right)
                .map(|edge| GpuSoftClip {
                    rect: [edge.first_row as f32, edge.end_row as f32, 0., 0.],
                    radii: [0.; 4],
                    link: [edge.first_x as u32, edge.step_x as u32, 0, 0],
                }),
        );
        self.soft_clips.push(GpuSoftClip {
            rect: [right, 0., 0., 0.],
            radii: [0.; 4],
            link: [parent.soft_index(), 13, first, left],
        });
        // Integer edge ties can cover a neighboring column outside the
        // mathematical bounds. Keep one pixel of scissor safety.
        let bounds = crate::compositor::uniform_outset(rect, 1. / scale);
        intersect_clip_with_rect(
            parent,
            ClipRect {
                rect: bounds,
                soft: self.soft_clips.len() as u32,
            },
        )
    }

    pub(super) fn lower_commands(
        &mut self,
        commands: &[PaintCommand],
        scale: f32,
        initial_transform: Transform,
        initial_clip: ClipState,
    ) -> Result<Vec<DrawBatch>, RendererError> {
        let mut batches = crate::batch_vecs::batch_list();
        self.lower_commands_into(
            commands,
            scale,
            initial_transform,
            initial_clip,
            &mut batches,
        )?;
        super::stencil_merge::merge_sibling_path_clips(
            &mut batches,
            self.target_width,
            self.target_height,
            scale,
        );
        Ok(batches)
    }

    /// Appends the batches of `commands` to `batches`, so nested groups lower
    /// straight into their parent's list instead of a temporary per group.
    /// Credits `picture` with the batches lowering it added, `start..end`,
    /// while draw attribution is on.
    fn note_draw_source(&mut self, picture: incular_painting::LayerId, start: usize, end: usize) {
        if let Some(sources) = &mut self.draw_sources
            && end > start
        {
            sources.push(crate::DrawSource {
                picture,
                batches: u32::try_from(end - start).unwrap_or(u32::MAX),
            });
        }
    }

    pub(super) fn lower_commands_into(
        &mut self,
        commands: &[PaintCommand],
        scale: f32,
        initial_transform: Transform,
        initial_clip: ClipState,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(), RendererError> {
        // Nested groups lower recursively, each with stacks of its own.
        let mut stacks = self.lowering_stacks.pop().unwrap_or_default();
        stacks.transforms.push(initial_transform);
        stacks.clips.push(initial_clip);
        stacks.clip_masks.push(None);
        let lowered = self.lower_commands_with(commands, scale, &mut stacks, batches);
        stacks.clear();
        self.lowering_stacks.push(stacks);
        lowered
    }

    fn lower_commands_with(
        &mut self,
        commands: &[PaintCommand],
        scale: f32,
        stacks: &mut LoweringStacks,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(), RendererError> {
        let LoweringStacks {
            transforms,
            clips,
            clip_masks,
        } = stacks;
        // Slots enclosing the current one; allocated only by scenes with slots.
        // An entry includes all enclosing placements. Remove their
        // contribution before applying the inner world-space change.
        let mut slot_stack: Vec<(u32, Transform)> = Vec::new();
        let mut applied_slot = Transform::IDENTITY;
        #[cfg(not(incular_d3d11))]
        let mut has_destination_effect = None;
        #[cfg(not(incular_d3d11))]
        let scene = commands;
        #[cfg(not(incular_d3d11))]
        let mut destination_clip_scopes = None;
        // A shared picture ([`PaintCommand::Picture`]) is walked in place:
        // the loop steps into its commands and resumes after it, sharing
        // the transform and clip stacks, exactly as if the commands were
        // inline. Pictures are balanced and never nest, so one resume
        // point suffices and nothing is allocated per picture.
        let mut commands = commands;
        let mut resume: Option<(&[PaintCommand], usize)> = None;
        // The picture being walked and the batch count when it started.
        let mut picture_start: Option<(incular_painting::LayerId, usize)> = None;
        let mut image_run = crate::image_pages::ImageRun::default();
        // Outer commands and a nested picture have distinct index spaces.
        #[cfg(not(target_arch = "wasm32"))]
        let mut outer_clips = super::path_run::ClipRun::default();
        #[cfg(not(target_arch = "wasm32"))]
        let mut picture_clips = super::path_run::ClipRun::default();
        let mut command_index = 0_usize;
        loop {
            if command_index >= commands.len() {
                let Some((outer, next)) = resume.take() else {
                    break;
                };
                if let Some((picture, start)) = picture_start.take() {
                    self.note_draw_source(picture, start, batches.len());
                }
                commands = outer;
                command_index = next;
                continue;
            }
            let command = &commands[command_index];
            let transform = *transforms.last().expect("transform stack");
            // Only the push and pop arms change the clip stack, and they read
            // it before they change it.
            let clip = *clips.last().expect("clip stack");
            let translation = transform.translation_offset();
            if self.lowering_slot != 0 && slot_holds_still(command) {
                self.note_slot(SlotReach::FIXED);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.lowering_slot == 0
                && matches!(
                    command,
                    PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. }
                )
                && let Some(count) = self.lower_mesh_run(
                    &commands[command_index..],
                    PathPlacement { transform, scale },
                    clip,
                    batches,
                )
            {
                command_index += count;
                continue;
            }
            match command {
                PaintCommand::Picture { picture } => {
                    let start = batches.len();
                    if resume.is_none()
                        && self.lower_kept_picture(picture, transform, clip, scale, batches)?
                    {
                        self.note_draw_source(picture.layer(), start, batches.len());
                        command_index += 1;
                        continue;
                    }
                    debug_assert!(resume.is_none(), "picture references do not nest");
                    resume = Some((commands, command_index + 1));
                    picture_start = Some((picture.layer(), start));
                    #[cfg(not(target_arch = "wasm32"))]
                    picture_clips.reset();
                    commands = picture.commands();
                    command_index = 0;
                    continue;
                }
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
                PaintCommand::PushSlot { slot, kind } => {
                    let entry = self.slots.entry(*slot);
                    slot_stack.push((self.lowering_slot, applied_slot));
                    // Draws of a slot past the table are placed by lowering
                    // alone, like those of the enclosing one.
                    if self.slots.is_tabled(*slot) {
                        self.lowering_slot = *slot;
                    }
                    match kind {
                        // The target origin must stay outside the slot:
                        // destination passes can use a cropped surface.
                        incular_painting::SlotKind::Translation => {
                            let placement = self.slots.placement(*slot);
                            let moved = applied_slot.inverse_translation().then(placement);
                            applied_slot = placement;
                            transforms.push(transform.then(moved));
                        }
                        // The group that follows fades with the slot's alpha.
                        incular_painting::SlotKind::Opacity => {
                            transforms.push(transform);
                            self.slot_opacity = Some(entry.opacity);
                        }
                    }
                }
                PaintCommand::PopSlot => {
                    if transforms.len() > 1 {
                        transforms.pop();
                    }
                    (self.lowering_slot, applied_slot) =
                        slot_stack.pop().unwrap_or((0, Transform::IDENTITY));
                }
                PaintCommand::CanvasColor { color, blend_mode } => {
                    if clip != ClipState::Empty && *blend_mode != BlendMode::Dst {
                        // The current clip is already in target coordinates.
                        // No arbitrary local rectangle or transform is involved.
                        let rect = Rect::from_origin_size(
                            Offset::ZERO,
                            Size::new(
                                self.target_width as f32 / scale,
                                self.target_height as f32 / scale,
                            ),
                        );
                        if crate::compositor::canvas_color_needs_layer(*color, *blend_mode) {
                            if let Some(batch) = self.lower_canvas_layer(
                                &[PaintCommand::HardEdgeRect {
                                    rect,
                                    color: *color,
                                }],
                                Transform::IDENTITY,
                                clip,
                                scale,
                                None,
                                incular_painting::CanvasLayerPaint {
                                    blend_mode: *blend_mode,
                                    ..Default::default()
                                },
                            )? {
                                batches.push(batch);
                            }
                        } else if color.alpha != 0 {
                            append_rectangle(
                                batches,
                                clip,
                                RectangleInstance {
                                    rect,
                                    color: *color,
                                },
                                scale,
                            );
                        }
                    }
                }
                PaintCommand::CanvasShader {
                    brush,
                    filter,
                    blend_mode,
                } => {
                    if let Some(rrect) = self.canvas_shader_coverage(clip, transform, scale) {
                        let brush = brush.clone().relative_to(rrect.rect.origin);
                        if *blend_mode == BlendMode::SrcOver && filter.is_none() {
                            append_rrect(
                                batches,
                                clip,
                                self.ensure_gradient(&brush),
                                rrect_instance(
                                    rrect,
                                    &brush,
                                    transform,
                                    scale,
                                    self.target_width as f32,
                                    self.target_height as f32,
                                ),
                            );
                        } else if let Some(batch) = self.lower_canvas_layer(
                            &[PaintCommand::RRect { rrect, brush }],
                            transform,
                            clip,
                            scale,
                            None,
                            incular_painting::CanvasLayerPaint {
                                color_filter: filter.as_deref().copied(),
                                blend_mode: *blend_mode,
                                ..Default::default()
                            },
                        )? {
                            batches.push(batch);
                        }
                    }
                }
                PaintCommand::Rect { rect, color } | PaintCommand::CanvasRect { rect, color } => {
                    // Slot content can move to fractional pixels: it always
                    // takes the exact-coverage path, which matches the hard
                    // one wherever the edges are aligned.
                    if transform.is_translation()
                        && (self.lowering_slot != 0
                            || !device_pixel_aligned(translated_rect(*rect, translation), scale))
                    {
                        // Fractional device edges are antialiased analytically,
                        // as Skia does, instead of snapping to pixel centres.
                        let mut instance = rrect_instance(
                            RRect {
                                rect: *rect,
                                radii: incular_rendering::CornerRadii::ZERO,
                            },
                            &Brush::Solid(*color),
                            transform,
                            scale,
                            self.target_width as f32,
                            self.target_height as f32,
                        );
                        // A translated fill has exact physical edges. The
                        // square pipeline can calculate their coverage from
                        // fragment coordinates instead of interpolated UVs.
                        instance.set_mode(1);
                        instance.set_slot(self.placed_draw(
                            SlotReach::MOVES,
                            transform,
                            slots::Guards::default(),
                        ));
                        append_rrect(batches, clip, None, instance);
                    } else if transform.is_translation() {
                        append_rectangle(
                            batches,
                            clip,
                            RectangleInstance {
                                rect: translated_rect(*rect, translation),
                                color: *color,
                            },
                            scale,
                        );
                    } else if matches!(command, PaintCommand::CanvasRect { .. })
                        && clip != ClipState::Empty
                        && let Some(instance) = convex_rectangle_instance(
                            *rect,
                            *color,
                            PathPlacement { transform, scale },
                            [self.target_width as f32, self.target_height as f32],
                            clip,
                        )
                        && self.append_convex_path(batches, clip, instance)
                    {
                        // The equivalent opaque path and rectangle use
                        // the same fixed device scan coverage.
                    } else if rect.size.width > 0.
                        && rect.size.height > 0.
                        && affine_rect_has_finite_inverse(transform)
                    {
                        // Integrate the fill through the full affine without
                        // a path mesh or separate fringe. A hard stencil
                        // still accepts or rejects the pixel independently;
                        // it must not change the fill coverage of survivors.
                        let mut instance = rrect_instance(
                            RRect {
                                rect: *rect,
                                radii: incular_rendering::CornerRadii::ZERO,
                            },
                            &Brush::Solid(*color),
                            transform,
                            scale,
                            self.target_width as f32,
                            self.target_height as f32,
                        );
                        instance.set_mode(3);
                        instance.set_slot(self.placed_draw(
                            SlotReach::MOVES,
                            transform,
                            slots::Guards::default(),
                        ));
                        append_rrect(batches, clip, None, instance);
                    } else {
                        // The fast rectangle instance shader is axis-aligned.
                        // Preserve arbitrary retained affine geometry by
                        // routing it through the already-cached Lyon path
                        // pipeline instead of expanding to a bounding box.
                        // The path is the rectangle at the origin, placed by
                        // the transform, so its mesh is reused every frame
                        // and by every rectangle of that size.
                        let path = self.shape_path(false, rect.size);
                        self.append_path(
                            batches,
                            clip,
                            &path,
                            PathMeshKind::Fill(FillRule::NonZero),
                            &Brush::Solid(*color),
                            PathPlacement {
                                transform: transform.then(Transform::translation(rect.origin)),
                                scale,
                            },
                        );
                    }
                }
                PaintCommand::ClipBacking { bounds, color } => {
                    if color.alpha != 0
                        && bounds.size.width > 0.
                        && bounds.size.height > 0.
                        && let Some(world) = transform.try_transform_rect_bbox(*bounds)
                    {
                        // drawPaint supplies color to the clip's entire
                        // fringe. Use a device-aligned cover, never sample
                        // the transformed local bounds as a second edge.
                        let area = intersect_clip_with_rect(
                            clip,
                            ClipRect::hard(crate::compositor::uniform_outset(world, 1. / scale)),
                        );
                        if let Some(pixels) =
                            clip_device_region(area, scale, self.target_width, self.target_height)
                        {
                            append_rectangle(
                                batches,
                                clip,
                                RectangleInstance {
                                    rect: Rect::from_origin_size(
                                        Offset::new(
                                            pixels.x as f32 / scale,
                                            pixels.y as f32 / scale,
                                        ),
                                        Size::new(
                                            pixels.width as f32 / scale,
                                            pixels.height as f32 / scale,
                                        ),
                                    ),
                                    color: *color,
                                },
                                scale,
                            );
                        }
                    }
                }
                PaintCommand::HardEdgeRect { rect, color } => {
                    if crate::render_plan::preserves_device_axes(transform) {
                        let world = if transform.is_translation() {
                            Some(translated_rect(*rect, translation))
                        } else {
                            transform.try_transform_rect_bbox(*rect)
                        };
                        if let Some(rect) =
                            world.and_then(|rect| crate::render_plan::snap_hard_rect(rect, scale))
                        {
                            append_rectangle(
                                batches,
                                clip,
                                RectangleInstance {
                                    rect,
                                    color: *color,
                                },
                                scale,
                            );
                        }
                    } else {
                        let placement = PathPlacement { transform, scale };
                        let scanned = crate::render_plan::hard_convex_rectangle_instance(
                            *rect,
                            *color,
                            placement,
                            [self.target_width as f32, self.target_height as f32],
                            clip,
                        )
                        .is_some_and(|instance| self.append_convex_path(batches, clip, instance));
                        if !scanned {
                            let path = self.shape_path(false, rect.size);
                            self.append_path(
                                batches,
                                clip,
                                &path,
                                PathMeshKind::HardEdgeRect,
                                &Brush::Solid(*color),
                                PathPlacement {
                                    transform: transform.then(Transform::translation(rect.origin)),
                                    scale,
                                },
                            );
                        }
                    }
                }
                // Common solid rounded primitives retain painter order even on
                // renderers that do not yet select the analytic pipeline.
                PaintCommand::RRect { rrect, brush } => {
                    let gradient = self.ensure_gradient(brush);
                    let mut instance = rrect_instance(
                        *rrect,
                        brush,
                        transform,
                        scale,
                        self.target_width as f32,
                        self.target_height as f32,
                    );
                    instance.set_slot(self.placed_draw(
                        SlotReach::MOVES,
                        transform,
                        slots::Guards {
                            pixel_phase: self.slots.affine(self.lowering_slot)
                                && (instance.options[0] == 5. || brush_has_repeated_offsets(brush)),
                            ..Default::default()
                        },
                    ));
                    append_rrect(batches, clip, gradient, instance);
                }
                PaintCommand::Border { rrect, border } if border.width > 0. => {
                    // Inside-aligned border: analytical shader discards the inset.
                    let mut instance = border_instance(
                        *rrect,
                        *border,
                        transform,
                        scale,
                        self.target_width as f32,
                        self.target_height as f32,
                    );
                    instance.set_slot(self.placed_draw(
                        SlotReach::MOVES,
                        transform,
                        slots::Guards::default(),
                    ));
                    append_rrect(batches, clip, None, instance);
                }
                // The analytic shader reserves zero width for filled primitives.
                // A width-zero analytic Border has no paint; a Flutter hairline
                // is represented by StrokePath instead.
                PaintCommand::Border { .. } => {}
                command @ (PaintCommand::SolidVertices { vertices, .. }
                | PaintCommand::ColoredVertices { vertices, .. }
                | PaintCommand::GradientVertices { vertices, .. }) => {
                    let (color, colored, shader) = match command {
                        PaintCommand::SolidVertices { color, .. } => (*color, false, None),
                        PaintCommand::ColoredVertices { opacity, .. } => {
                            (Color::rgba(255, 255, 255, *opacity), true, None)
                        }
                        // A raw display list can bypass the Canvas validation.
                        PaintCommand::GradientVertices {
                            shader: Brush::Solid(_),
                            ..
                        } => continue,
                        PaintCommand::GradientVertices {
                            shader,
                            color_blend,
                            opacity,
                            ..
                        } => (
                            Color::rgba(255, 255, 255, *opacity),
                            vertices.colors().is_some(),
                            Some((shader, *color_blend)),
                        ),
                        _ => unreachable!(),
                    };
                    if clip != ClipState::Empty
                        && color.alpha != 0
                        && transform.has_drawable_area()
                        && !vertices.triangle_indices().is_empty()
                    {
                        let key = PathMeshKey {
                            path: vertices.mesh_id(),
                            kind: PathMeshKind::VertexList,
                        };
                        if self.ensure_vertex_mesh(key, vertices) {
                            let solid = Brush::Solid(color);
                            let brush = shader.map_or(&solid, |(shader, _)| shader);
                            let mut instance = path_instance(
                                brush,
                                key.kind,
                                PathPlacement { transform, scale },
                                [self.target_width as f32, self.target_height as f32],
                            );
                            instance.edge[0] = f32::from(u8::from(colored));
                            let mut inline_stops = false;
                            if let Some((shader, mode)) = shader {
                                instance.options[3] = mode.code() as f32;
                                instance.edge[2] = f32::from(color.alpha) / 255.;
                                let stops = match shader {
                                    Brush::LinearGradient(shader) => &shader.stops,
                                    Brush::RadialGradient(shader) => &shader.stops,
                                    Brush::SweepGradient(shader) => &shader.stops,
                                    Brush::Solid(_) => continue,
                                };
                                if let [a, b] = stops.as_slice()
                                    && a.offset == 0.
                                    && b.offset == 1.
                                {
                                    // Four packed byte pairs are exactly representable
                                    // as f32. Evaluate two-stop ramps directly instead
                                    // of quantizing an intermediate texture ramp.
                                    let pair = |x: u8, y: u8| f32::from(u16::from_le_bytes([x, y]));
                                    instance.translation[2] = pair(a.color.red, a.color.green);
                                    instance.translation[3] = pair(a.color.blue, a.color.alpha);
                                    instance.color =
                                        [b.color.red, b.color.green, b.color.blue, b.color.alpha];
                                    instance.edge[1] = 1.;
                                    inline_stops = true;
                                }
                            }
                            batches.push(DrawBatch::Path {
                                clip,
                                key,
                                gradient: if inline_stops {
                                    None
                                } else {
                                    self.ensure_gradient(brush)
                                },
                                filter: None,
                                more: Vec::new(),
                                instance,
                                bounds: BatchBounds::UNKNOWN,
                            });
                        }
                    }
                }
                PaintCommand::FillPath {
                    path,
                    brush,
                    fill_rule,
                } => self.append_path(
                    batches,
                    clip,
                    path,
                    PathMeshKind::Fill(*fill_rule),
                    brush,
                    PathPlacement { transform, scale },
                ),
                PaintCommand::StrokePath {
                    path,
                    brush,
                    stroke,
                } => {
                    let placement = PathPlacement { transform, scale };
                    if stroke.width == 0.
                        && stroke.cap == incular_painting::LineCap::Square
                        && scale.is_finite()
                        && scale > 0.
                        && let Brush::Solid(_) = brush
                        && let [kurbo::PathEl::MoveTo(a), kurbo::PathEl::LineTo(b)] =
                            path.bez_path().elements()
                        && a == b
                        && let Some(size) = Size::maybe_new(scale.recip(), scale.recip())
                    {
                        self.note_slot(SlotReach::FIXED);
                        // A square point hairline covers one physical pixel's
                        // area. A mesh's linear fringe overcounts all four
                        // corner samples when the point straddles pixel edges.
                        let center = transform.transform_point(Offset::new(a.x as f32, a.y as f32));
                        let origin = center - Offset::new(size.width * 0.5, size.height * 0.5);
                        let rect = RRect::new(
                            Rect::from_origin_size(origin, size),
                            incular_rendering::CornerRadii::ZERO,
                        );
                        if center.x.is_finite() && center.y.is_finite() {
                            let mut instance = rrect_instance(
                                rect,
                                brush,
                                Transform::IDENTITY,
                                scale,
                                self.target_width as f32,
                                self.target_height as f32,
                            );
                            instance.set_mode(1);
                            append_rrect(batches, clip, None, instance);
                        }
                    } else if let Some(kind) = stroke_mesh_kind(*stroke, placement) {
                        self.append_path(batches, clip, path, kind, brush, placement);
                    }
                }
                PaintCommand::HardEdgePath {
                    path,
                    brush,
                    fill_rule,
                    stroke,
                } => {
                    let placement = PathPlacement { transform, scale };
                    let kind = match stroke {
                        None => Some(PathMeshKind::Fill(*fill_rule)),
                        Some(stroke) => stroke_mesh_kind(*stroke, placement),
                    };
                    if let Some(kind) = kind {
                        self.append_mesh_path(batches, clip, path, kind, brush, placement, false);
                    }
                }
                PaintCommand::FilteredPath {
                    path,
                    brush,
                    filter,
                    fill_rule,
                    stroke,
                    blend,
                    is_anti_alias,
                } => {
                    let placement = PathPlacement { transform, scale };
                    let kind = match stroke {
                        None => Some(PathMeshKind::Fill(*fill_rule)),
                        Some(stroke) => stroke_mesh_kind(*stroke, placement),
                    };
                    if let Some(kind) = kind {
                        self.append_filtered_path(
                            batches,
                            clip,
                            path,
                            kind,
                            brush,
                            placement,
                            **filter,
                            *blend,
                            *is_anti_alias,
                        );
                    }
                }
                PaintCommand::GlyphRun { run, .. } | PaintCommand::ClearGlyphRun { run } => {
                    let (color, clear) = match command {
                        PaintCommand::GlyphRun { color, .. } => (*color, false),
                        _ => (Color::WHITE, true),
                    };
                    // Encoding discards a batch with an empty device scissor.
                    // Skip it before rasterizing glyphs or sizing instance buffers.
                    if scissor_rect(clip, self.target_width, self.target_height, scale).is_none() {
                        if let Some(capture) = &mut self.picture_batches.capture {
                            capture.culled = true;
                        }
                        command_index += 1;
                        continue;
                    }
                    // Long scrolled documents paint every line; without this
                    // each off-screen glyph still took an atlas lookup and an
                    // instance the scissor then discarded.
                    let target = Rect::from_origin_size(
                        Offset::ZERO,
                        Size::new(
                            self.target_width as f32 / scale,
                            self.target_height as f32 / scale,
                        ),
                    );
                    // Slot content may move into the clip: the scene culled it.
                    if self.lowering_slot == 0
                        && glyph_run_outside_clip(run, transform, clip, target)
                    {
                        self.counters.glyph_runs_culled += 1;
                        if let Some(capture) = &mut self.picture_batches.capture {
                            capture.culled = true;
                        }
                        self.glyph_prefetch
                            .note_culled(run, transform, clip, target);
                        command_index += 1;
                        continue;
                    }
                    let glyph_surface = GlyphSurface {
                        transform,
                        width: self.target_width as f32,
                        height: self.target_height as f32,
                        scale,
                    };
                    // Erasing needs only the shape of a colour glyph.
                    let color_run = if !clear && run.font.has_color_glyphs() {
                        Some(self.lower_color_glyphs(run, color, glyph_surface, clip, batches)?)
                    } else {
                        None
                    };
                    let paint = GlyphRunPaint::new(color, glyph_surface);
                    // Pixel-snapped text keeps its horizontal mask phase.
                    let glyph_slot = self.placed_draw(
                        if transform.is_translation() {
                            SlotReach::SNAPPED
                        } else {
                            SlotReach::MOVES
                        },
                        transform,
                        slots::Guards {
                            pixel_phase: true,
                            ..Default::default()
                        },
                    );
                    // Bindings to build once the run is resolved: the
                    // resolver holds the shared lock that building one takes.
                    let mut stale_pages: Vec<(u16, u64)> = Vec::new();
                    let mut checked_page = None;
                    let mut resolver = self.shared.resolve_glyph_run(run, f64::from(scale));
                    for (index, glyph) in run.glyphs.iter().enumerate() {
                        if color_run.as_ref().is_some_and(|run| run.drew(index)) {
                            continue;
                        }
                        let origin = glyph_device_origin(run, glyph.offset, glyph_surface);
                        let Some((entry, uv, fresh)) = resolver.resolve(
                            glyph.id,
                            glyph_phase(origin),
                            &mut self.frame_pinned_glyph_pages,
                        ) else {
                            self.counters.glyphs_skipped += 1;
                            continue;
                        };
                        // Spaces have a placement but no mask and no quad.
                        if entry.width == 0 || entry.height == 0 {
                            continue;
                        }
                        if fresh {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                self.counters.glyph_worker_rasters +=
                                    resolver.prepare_visible(glyph_surface, index + 1);
                            }
                            // The shared atlas staged the fresh mask with its
                            // cache admission; `encode_batches` flushes it.
                            self.counters.texture_upload_bytes +=
                                u64::from(entry.width + ATLAS_PADDING * 2)
                                    * u64::from(entry.height + ATLAS_PADDING * 2);
                        }
                        // The texture is device-shared, while this window
                        // still needs its own pipeline-compatible bind group
                        // for each atlas page it draws from.
                        let page = (entry.page, entry.generation);
                        if checked_page != Some(page) {
                            checked_page = Some(page);
                            if self.atlas_pages.generation(entry.page) != Some(entry.generation)
                                && !stale_pages.contains(&page)
                            {
                                stale_pages.push(page);
                            }
                        }
                        let mut instance = glyph_instance(
                            run,
                            glyph.offset,
                            entry,
                            uv,
                            &paint,
                            glyph_surface,
                            origin,
                        );
                        instance.set_slot(glyph_slot);
                        append_glyph(batches, clip, clear, entry.page, instance);
                    }
                    drop(resolver);
                    // The run pinned these pages as it resolved them, so their
                    // generations are still the ones recorded.
                    for (page, generation) in stale_pages {
                        self.ensure_atlas_page(page, generation);
                    }
                    if let Some(color_run) = color_run {
                        self.color_glyph_run = color_run;
                    }
                }
                PaintCommand::LayerImage { image, destination } => {
                    if let Some(batch) =
                        self.lower_retained_layer_image(image, *destination, transform, scale, clip)
                    {
                        batches.push(batch);
                    }
                }
                PaintCommand::Image {
                    image,
                    source,
                    destination,
                    sampling,
                    opacity,
                    ..
                }
                | PaintCommand::TintedAtlasSprite {
                    image,
                    source,
                    destination,
                    sampling,
                    opacity,
                    ..
                } => {
                    if clip == ClipState::Empty {
                        command_index += 1;
                        continue;
                    }
                    let tint = match command {
                        PaintCommand::TintedAtlasSprite { color, mode, .. } => Some((
                            mode.code() + 1,
                            incular_painting::premultiplied_working_rgba(*color),
                        )),
                        _ => None,
                    };
                    let is_anti_alias = matches!(
                        command,
                        PaintCommand::Image {
                            is_anti_alias: true,
                            ..
                        }
                    );
                    let page = if *sampling == ImageSampling::Nearest
                        && tint.is_none()
                        && self.image_paint_filter.is_none()
                        && self.picture_batches.capture.is_none()
                    {
                        image_run.next(&self.shared, &commands[command_index..])
                    } else {
                        None
                    };
                    let texture = page.map_or(image, |(page, _)| page);
                    self.ensure_gpu_image(texture)?;
                    if let Some(capture) = &mut self.picture_batches.capture {
                        capture.note_image(image);
                    }
                    let clamp_to_source = *sampling == ImageSampling::LinearClamped;
                    let paint_opacity = normalize_opacity(*opacity) * self.image_paint_opacity;
                    let opacity = if tint.is_some() || self.image_paint_filter.is_some() {
                        paint_opacity
                    } else {
                        self.content_opacity * paint_opacity
                    };
                    let instance = image_instance(
                        *destination,
                        image_uv(*source, image),
                        self.target_width as f32,
                        self.target_height as f32,
                        scale,
                        transform,
                    )
                    .with_opacity(opacity)
                    .with_source_clamp(clamp_to_source)
                    .with_antialiased_edge(is_anti_alias);
                    #[cfg(not(incular_d3d11))]
                    let mip_lod = if *sampling == ImageSampling::LinearMipmap {
                        let lod = instance.image_mip_lod(source.size);
                        if lod > 0.
                            && let Some(top) = self.ensure_raw_image_mips(image.id())
                        {
                            lod.min(top as f32)
                        } else {
                            0.
                        }
                    } else {
                        0.
                    };
                    #[cfg(incular_d3d11)]
                    let mip_lod = 0.;
                    let precise = *sampling == ImageSampling::LinearPrecise;
                    let sampler = if clamp_to_source
                        || precise
                        || (*sampling == ImageSampling::LinearMipmap && mip_lod == 0.)
                    {
                        ImageSampling::Linear
                    } else {
                        *sampling
                    };
                    let filter_params = self.image_filter_params(tint);
                    let mut instance = instance
                        .with_image_sampling(if precise { *sampling } else { sampler }, mip_lod);
                    if let Some((_, row)) = page {
                        // Negative values below -1 encode the original icon height.
                        instance.translation[2] = -(image.decoded().height() as f32) - 1.;
                        instance.translation[3] = row as f32;
                    }
                    // A filter carries the enclosing opacity in its parameters.
                    instance.set_slot(self.placed_draw(
                        if filter_params.is_some()
                            || (self.slots.affine(self.lowering_slot)
                                && *sampling == ImageSampling::LinearMipmap)
                        {
                            SlotReach::FIXED
                        } else {
                            SlotReach::ANY
                        },
                        transform,
                        slots::Guards::default(),
                    ));
                    if !(self.table_pipeline.is_some()
                        && self.picture_batches.capture.is_none()
                        && filter_params.is_none()
                        && crate::image_tables::extend(batches, clip, texture.id(), instance))
                    {
                        append_image(
                            batches,
                            clip,
                            texture.id(),
                            sampler,
                            instance,
                            filter_params,
                            || {
                                let Some(params) = filter_params else {
                                    return Some(ImageBinding::Cached);
                                };
                                let binding =
                                    self.filtered_image_bind_group(image.id(), sampler, params)?;
                                Some(ImageBinding::Filtered(Arc::new(ImagePaintFilter {
                                    yuv: false,
                                    params,
                                    binding,
                                })))
                            },
                        );
                    }
                }
                PaintCommand::ExternalTexture {
                    frame,
                    destination,
                    sampling,
                } => {
                    if clip != ClipState::Empty {
                        self.lower_external_texture(
                            frame,
                            *destination,
                            *sampling,
                            Placement {
                                transform,
                                scale,
                                clip,
                            },
                            batches,
                        )?;
                    }
                }
                PaintCommand::PushOpacity {
                    layer,
                    alpha,
                    generation,
                    bounds,
                } => {
                    let (end, needs_target_bounds) = find_opacity_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    let slot_alpha = self.slot_opacity.take();
                    let normalized = normalize_opacity(slot_alpha.unwrap_or(*alpha));
                    command_index = end.saturating_add(1);
                    if normalized <= 0. {
                        self.counters.opacity_zero_fast_paths += 1;
                        continue;
                    }
                    if normalized >= 1. {
                        self.counters.opacity_one_fast_paths += 1;
                        self.lower_commands_into(
                            &commands[start..end],
                            scale,
                            transform,
                            parent_clip,
                            batches,
                        )?;
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    if !needs_target_bounds
                        && slot_alpha.is_none()
                        && transform.is_translation()
                        && let Some(batch) = self.fold_opacity(
                            LayerGroup {
                                commands: &commands[start..end],
                                scale,
                                layer: *layer,
                                generation: *generation,
                                bounds: *bounds,
                                parent_clip,
                                translation,
                            },
                            normalized,
                        )?
                    {
                        batches.push(batch);
                        continue;
                    }
                    if opacity_folds_into_content(&commands[start..end]) {
                        // A lone source fades in its own draw: no layer texture.
                        self.counters.opacity_content_folds += 1;
                        let inherited = self.content_opacity;
                        self.content_opacity = inherited * normalized;
                        let result = self.lower_commands_into(
                            &commands[start..end],
                            scale,
                            transform,
                            parent_clip,
                            batches,
                        );
                        self.content_opacity = inherited;
                        result?;
                        continue;
                    }
                    let bounds = if needs_target_bounds {
                        // Opacity isolates the destination, not the backdrop's
                        // receiving extent. A child need not paint every pixel
                        // the filter can write.
                        let Some(region) = clip_device_region(
                            parent_clip,
                            scale,
                            self.target_width,
                            self.target_height,
                        ) else {
                            continue;
                        };
                        let receiving = Rect::from_origin_size(
                            self.target_origin
                                + Offset::new(region.x as f32 / scale, region.y as f32 / scale),
                            Size::new(region.width as f32 / scale, region.height as f32 / scale),
                        );
                        let mut expanded = None;
                        add_composition_bounds(&mut expanded, *bounds);
                        add_composition_bounds(&mut expanded, receiving);
                        expanded.unwrap_or(receiving)
                    } else {
                        *bounds
                    };
                    if let Some(batch) = self.lower_opacity_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds,
                            parent_clip,
                            translation,
                        },
                        normalized,
                    )? {
                        #[cfg(not(incular_d3d11))]
                        let batch = if opacity_needs_a_layer(&commands[start..end]) {
                            self.precise_opacity_restore(batch)
                        } else {
                            batch
                        };
                        batches.push(self.slot_composite(batch));
                    }
                    continue;
                }
                PaintCommand::PopOpacity => {
                    return Err(RendererError::UnbalancedClipStack);
                }
                PaintCommand::PushBlur {
                    layer,
                    blur,
                    profile,
                    tile_mode,
                    sample_bounds,
                    placement,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    let blur = GaussianBlur::new(blur.sigma_x, blur.sigma_y);
                    if blur.sigma_x <= f32::EPSILON && blur.sigma_y <= f32::EPSILON {
                        self.lower_commands_into(
                            &commands[start..end],
                            scale,
                            transform,
                            parent_clip,
                            batches,
                        )?;
                    } else if let Some(batch) = self.lower_blur_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip,
                            translation,
                        },
                        blur,
                        *profile,
                        *tile_mode,
                        sample_bounds.as_deref(),
                        placement.as_deref().copied(),
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushViewportStretch {
                    layer,
                    axis,
                    strength,
                    projection,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    command_index = end.saturating_add(1);
                    if let Some(batch) = self.lower_viewport_stretch(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip: clip,
                            translation,
                        },
                        **projection,
                        *axis,
                        *strength,
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushMorphology {
                    layer,
                    filter,
                    stage,
                    projection,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    command_index = end.saturating_add(1);
                    let radii = filter.mapped_radii(**stage);
                    let radii = [
                        (radii.x * scale).round() as u32,
                        (radii.y * scale).round() as u32,
                    ];
                    if radii == [0, 0] && projection.is_none() {
                        self.lower_commands_into(
                            &commands[start..end],
                            scale,
                            transform,
                            clip,
                            batches,
                        )?;
                    } else if let Some(batch) = self.lower_morphology_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip: clip,
                            translation,
                        },
                        filter.op,
                        radii,
                        projection.as_deref().copied(),
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushDropShadow {
                    layer,
                    shadow,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    let shadow = DropShadowEffect::asymmetric(
                        shadow.offset,
                        shadow.sigma_x,
                        shadow.sigma_y,
                        shadow.color,
                    )
                    .glyph_clear_mask(shadow.glyph_clear_mask)
                    .shadow_only(shadow.shadow_only);
                    let child = self.lower_drop_shadow_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip,
                            translation,
                        },
                        shadow,
                        transform,
                    )?;
                    batches.extend(child);
                    continue;
                }
                PaintCommand::PushCanvasLayer { bounds, paint } => {
                    let end = find_effect_end(commands, command_index)?;
                    if let Some(batch) = self.lower_canvas_layer(
                        &commands[command_index + 1..end],
                        transform,
                        clip,
                        scale,
                        *bounds,
                        **paint,
                    )? {
                        batches.push(batch);
                    }
                    command_index = end.saturating_add(1);
                    continue;
                }
                PaintCommand::PushCanvasFilterLayer {
                    bounds,
                    paint,
                    filter,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    if let Some(batch) = self.lower_canvas_filter_layer(
                        &commands[command_index + 1..end],
                        Placement {
                            transform,
                            scale,
                            clip,
                        },
                        *bounds,
                        **paint,
                        filter,
                    )? {
                        batches.push(batch);
                    }
                    command_index = end.saturating_add(1);
                    continue;
                }
                PaintCommand::PushImageOpacity { alpha } => {
                    let end = find_effect_end(commands, command_index)?;
                    let previous = self.image_paint_opacity;
                    self.image_paint_opacity *= normalize_opacity(*alpha);
                    let result = self.lower_commands_into(
                        &commands[command_index + 1..end],
                        scale,
                        transform,
                        clip,
                        batches,
                    );
                    self.image_paint_opacity = previous;
                    result?;
                    command_index = end.saturating_add(1);
                    continue;
                }
                PaintCommand::PushImageColorFilter { filter } => {
                    let end = find_effect_end(commands, command_index)?;
                    let filter = self
                        .image_paint_filter
                        .map_or(**filter, |outer| filter.then(outer));
                    let previous = self.image_paint_filter.replace(filter);
                    let result = self.lower_commands_into(
                        &commands[command_index + 1..end],
                        scale,
                        transform,
                        clip,
                        batches,
                    );
                    self.image_paint_filter = previous;
                    result?;
                    command_index = end.saturating_add(1);
                    continue;
                }
                PaintCommand::PushColorFilter {
                    layer,
                    filter,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    if filter.is_identity() {
                        self.lower_commands_into(
                            &commands[start..end],
                            scale,
                            transform,
                            parent_clip,
                            batches,
                        )?;
                    } else if let Some(inner_commands) =
                        commands.get(start..end).filter(|child| !child.is_empty())
                        && let Some(PaintCommand::PushColorFilter {
                            filter: inner_filter,
                            generation: inner_generation,
                            ..
                        }) = inner_commands.first()
                        && let Ok(inner_end) = find_effect_end(inner_commands, 0)
                        && inner_end + 1 == inner_commands.len()
                        && let Some(combined) = inner_filter.try_then(**filter)
                    {
                        // Nested color matrices are adjacent single-input
                        // stages.  Remove the inner boundary and compose
                        // `inner` followed by `outer`; no blur or shadow is
                        // crossed, so painter order remains exact. A stage
                        // on the outer filter cannot fuse after the inner
                        // matrix, so that pair keeps both passes.
                        if let Some(batch) = self.lower_color_filter_group(
                            LayerGroup {
                                commands: &inner_commands[1..inner_end],
                                scale,
                                layer: *layer,
                                // The fused pass's source is the inner
                                // filter's input. Its generation deliberately
                                // excludes the inner matrix itself, so changing
                                // either adjacent matrix rerenders only this
                                // fused stage rather than its source texture.
                                generation: *inner_generation,
                                bounds: *bounds,
                                parent_clip,
                                translation,
                            },
                            combined,
                        )? {
                            batches.push(batch);
                        }
                        self.counters.effect_stage_fusions += 1;
                    } else if let Some(batch) = self.lower_color_filter_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip,
                            translation,
                        },
                        **filter,
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushBlend {
                    layer,
                    mode,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    let group = LayerGroup {
                        commands: &commands[start..end],
                        scale,
                        layer: *layer,
                        generation: *generation,
                        bounds: *bounds,
                        parent_clip,
                        translation,
                    };
                    if *mode == BlendMode::SrcOver {
                        // Only flatten a source-over group when its children
                        // do not read the destination. In a decoration image
                        // crossfade, for example, Plus must read the first
                        // image over transparency, not the outer background.
                        let needs_isolation =
                            crate::compositor::commands_have_destination_blend(group.commands)
                                || incular_rendering::expand_pictures(group.commands).any(|command| {
                                    matches!(command, PaintCommand::PushBlend { mode, .. } if *mode != BlendMode::SrcOver)
                                        || matches!(command, PaintCommand::FilteredPath { blend, .. } if *blend != incular_painting::PathCoverageBlend::SourceOver)
                                        || matches!(command, PaintCommand::PushCanvasLayer { paint, .. } | PaintCommand::PushCanvasFilterLayer { paint, .. } if paint.blend_mode != BlendMode::SrcOver)
                                });
                        if needs_isolation {
                            if let Some(batch) = self.lower_opacity_group(group, 1.)? {
                                batches.push(batch);
                            }
                        } else {
                            self.lower_commands_into(
                                group.commands,
                                scale,
                                transform,
                                parent_clip,
                                batches,
                            )?;
                        }
                    } else if let Some(batch) = self.lower_blend_group(group, *mode)? {
                        batches.push(batch);
                    }
                    continue;
                }
                command @ PaintCommand::PushBackdropFilter {
                    layer,
                    effect,
                    blend_mode,
                    enabled,
                    stage,
                    backdrop_key,
                    ..
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    if parent_clip == ClipState::Empty {
                        continue;
                    }
                    // Reject unsupported restore modes explicitly.
                    if let Some(error) = crate::diagnostics::unsupported_effect(command) {
                        return Err(error);
                    }
                    if effect.is_active(*enabled) {
                        let mut stage = self.lower_backdrop(
                            *layer,
                            effect.blur,
                            effect.matrix,
                            effect.image_filter.as_deref(),
                            *backdrop_key,
                            stage
                                .as_deref()
                                .map_or(transform, |stage| transform.then(*stage)),
                            scale,
                            parent_clip,
                        )?;
                        if *blend_mode != BlendMode::SrcOver {
                            if stage.is_empty() {
                                batches.extend(self.lower_transparent_backdrop_restore(
                                    *layer,
                                    &commands[start..end],
                                    transform,
                                    scale,
                                    parent_clip,
                                    *blend_mode,
                                )?);
                            } else {
                                self.lower_backdrop_restore_group(
                                    &mut stage,
                                    &commands[start..end],
                                    transform,
                                    scale,
                                    parent_clip,
                                    *blend_mode,
                                )?;
                                batches.extend(stage);
                            }
                            continue;
                        }
                        batches.extend(stage);
                    }
                    // A live update to SourceOver or a disabled filter
                    // no longer needs this layer's old Source backing.
                    self.release_opacity_sources(&[*layer]);
                    self.lower_commands_into(
                        &commands[start..end],
                        scale,
                        transform,
                        parent_clip,
                        batches,
                    )?;
                    continue;
                }
                command @ PaintCommand::PushShaderMask {
                    layer,
                    shader,
                    blend_mode,
                    mask_size,
                    mask_transform,
                    generation,
                    bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    if parent_clip == ClipState::Empty {
                        continue;
                    }
                    if let Some(error) = crate::diagnostics::unsupported_effect(command) {
                        return Err(error);
                    }
                    if let Some(batch) = self.lower_shader_mask_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip,
                            translation,
                        },
                        &ShaderMaskStage {
                            shader,
                            blend_mode: *blend_mode,
                            mask_size: *mask_size,
                            mask_transform: **mask_transform,
                        },
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushMatrixFilter {
                    layer,
                    matrix,
                    stage,
                    sampling,
                    generation,
                    bounds,
                    filtered_bounds,
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    let parent_clip = clip;
                    command_index = end.saturating_add(1);
                    if parent_clip == ClipState::Empty {
                        continue;
                    }
                    if let Some(batch) = self.lower_matrix_filter_group(
                        LayerGroup {
                            commands: &commands[start..end],
                            scale,
                            layer: *layer,
                            generation: *generation,
                            bounds: *bounds,
                            parent_clip,
                            translation,
                        },
                        MatrixFilterStage {
                            matrix: **matrix,
                            stage: **stage,
                            sampling: *sampling,
                            filtered_bounds: **filtered_bounds,
                        },
                    )? {
                        batches.push(batch);
                    }
                    continue;
                }
                PaintCommand::PushProjectiveTransform {
                    layer,
                    matrix,
                    generation,
                    bounds,
                    draw_affine_direct,
                    ..
                } => {
                    let end = find_effect_end(commands, command_index)?;
                    let start = command_index + 1;
                    command_index = end + 1;
                    if clip == ClipState::Empty || !projective_source_is_visible(**matrix, *bounds)
                    {
                        continue;
                    }
                    let source_commands = &commands[start..end];
                    if *draw_affine_direct
                        && let Some(affine) = matrix.affine_xy_plane()
                        && !commands_have_effects(source_commands)
                    {
                        // A flat magnifier is a paint transform, not an image
                        // filter. Rasterizing before the scale broadens vector
                        // edges and does unnecessary texture work.
                        self.lower_commands_into(
                            source_commands,
                            scale,
                            transform.then(affine),
                            clip,
                            batches,
                        )?;
                        self.counters.projective_affine_direct_passes += 1;
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    if matrix.affine_xy_plane().is_none()
                        && self.lower_projective_stroke(
                            source_commands,
                            **matrix,
                            scale,
                            translation,
                            clip,
                            batches,
                        )
                    {
                        self.counters.projective_stroke_direct_passes += 1;
                        continue;
                    }
                    let Some(source) = self.lower_source_group(LayerGroup {
                        commands: source_commands,
                        scale,
                        layer: *layer,
                        generation: *generation,
                        bounds: *bounds,
                        parent_clip: clip,
                        translation,
                    })?
                    else {
                        continue;
                    };
                    if let Some(instance) = projective_composite_instance(
                        Placed::new(source.origin, source.width, source.height),
                        Placed::new(self.target_origin, self.target_width, self.target_height),
                        scale,
                        **matrix,
                        true,
                    ) {
                        batches.push(DrawBatch::Offscreen {
                            clip,
                            layer: *layer,
                            instance,
                        });
                    }
                    continue;
                }
                PaintCommand::PopEffect => {
                    return Err(RendererError::UnbalancedClipStack);
                }
                PaintCommand::PushTransform {
                    transform: local_transform,
                } => transforms.push(transform.then(*local_transform)),
                PaintCommand::PopTransform => {
                    if transforms.len() > 1 {
                        transforms.pop();
                    }
                }
                PaintCommand::PushClip { rect } => {
                    let [_, b, c, _, _, _] = transform.to_kurbo().as_coeffs();
                    let (combined, mask) = if b == 0. && c == 0. {
                        let next = ClipRect::hard(transform.transform_rect_bbox(*rect));
                        (intersect_clip_with_rect(clip, next), None)
                    } else {
                        // Rotation and shear turn the rectangle into a
                        // parallelogram, not its axis-aligned bounding box.
                        self.push_hard_round_rect_mask(
                            clip,
                            RRect::new(*rect, incular_rendering::CornerRadii::ZERO),
                            transform,
                            scale,
                            batches,
                        )?
                    };
                    clips.push(combined);
                    clip_masks.push(mask);
                    self.counters.clip_rect_pushes += 1;
                }
                PaintCommand::PushClipRectDifference {
                    rect,
                    is_anti_alias,
                } => {
                    #[cfg(incular_d3d11)]
                    let reads_destination = true;
                    #[cfg(not(incular_d3d11))]
                    let reads_destination = if *is_anti_alias {
                        clip_scope_requires_binary_coverage(
                            scene,
                            command,
                            &mut has_destination_effect,
                            &mut destination_clip_scopes,
                        )
                    } else {
                        // Keep the established binary path for hard cutouts.
                        *has_destination_effect.get_or_insert_with(|| reads_destination(scene))
                    };
                    let (combined, mask) = self.subtract_rect_clip(
                        clip,
                        *rect,
                        transform,
                        scale,
                        *is_anti_alias,
                        reads_destination,
                        batches,
                    )?;
                    clips.push(combined);
                    clip_masks.push(mask);
                    self.counters.clip_rect_pushes += 1;
                }
                PaintCommand::PushClipRRect {
                    rrect,
                    coverage,
                    isolation,
                } => {
                    let [a, b, c, d, _, _] = transform.to_kurbo().as_coeffs();
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::HardEdge
                        && rrect.rect.size.width > 0.
                        && rrect.rect.size.width == rrect.rect.size.height
                        && rrect.radii.normalized(rrect.rect.size)
                            == incular_painting::CornerRadii::uniform(rrect.rect.size.width * 0.5)
                        && !*has_destination_effect.get_or_insert_with(|| reads_destination(scene))
                        && let Some(state) =
                            self.push_hard_oval_clip(clip, rrect.rect, transform, scale)
                    {
                        clips.push(state);
                        clip_masks.push(None);
                        self.counters.clip_rrect_pushes += 1;
                        command_index += 1;
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    let uniform_scale = a as f32;
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::AntiAlias
                        && b == 0. && c == 0. && a == d
                        && uniform_scale.is_finite() && uniform_scale > 0.
                        // Destination-reading effects use a replacement
                        // pass rather than a source color/alpha blend.
                        // Keep hard containment around such a pass. The
                        // supported source-over backdrop uses a composite
                        // pass that applies soft coverage, as do siblings.
                        && !clip_scope_requires_binary_coverage(
                            scene,
                            command,
                            &mut has_destination_effect,
                            &mut destination_clip_scopes,
                        )
                    {
                        let parent = *clips.last().expect("clip stack");
                        let state = if rrect.rect.size.width <= 0. || rrect.rect.size.height <= 0. {
                            ClipState::Empty
                        } else {
                            let radii = rrect.radii.normalized(rrect.rect.size);
                            let physical_scale = uniform_scale * scale;
                            let radii = [
                                radii.top_left,
                                radii.top_right,
                                radii.bottom_right,
                                radii.bottom_left,
                            ]
                            .map(|radius| radius * physical_scale);
                            let rect = transform.transform_rect_bbox(rrect.rect);
                            let scissor = if radii != [0.; 4] {
                                None
                            } else if scissor_matches_analytic_rect(rect, scale) {
                                Some(rect)
                            } else {
                                near_integral_clip_scissor(rect, scale, parent)
                            };
                            if let Some(scissor) = scissor {
                                self.counters.pixel_aligned_clip_elisions += 1;
                                if scissor.size.width == 0. || scissor.size.height == 0. {
                                    ClipState::Empty
                                } else {
                                    intersect_clip_with_rect(parent, ClipRect::hard(scissor))
                                }
                            } else {
                                self.push_analytic_clip(
                                    parent,
                                    rect,
                                    scale,
                                    AnalyticClip::Rounded(radii),
                                )
                            }
                        };
                        clips.push(state);
                        clip_masks.push(None);
                        self.counters.clip_rrect_pushes += 1;
                        command_index += 1;
                        continue;
                    }
                    if *coverage == incular_painting::ClipCoverage::AntiAliasWithSaveLayer
                        && b == 0.
                        && c == 0.
                        && a == d
                        && a > 0.
                        && a.is_finite()
                        && let Some(bounds) = transform.try_transform_rect_bbox(rrect.rect)
                    {
                        let end = crate::compositor::find_clip_end(commands, command_index)?;
                        let (source, translation) =
                            placed_clip_children(&commands[command_index + 1..end], transform);
                        command_index = end + 1;
                        let isolation = self.clip_isolation_or_canvas(*isolation);
                        let bounds =
                            Rect::from_origin_size(self.target_origin + bounds.origin, bounds.size);
                        let radii = rrect.radii.normalized(rrect.rect.size);
                        let physical_scale = (a as f32) * scale;
                        let radii = [
                            radii.top_left,
                            radii.top_right,
                            radii.bottom_right,
                            radii.bottom_left,
                        ]
                        .map(|radius| radius * physical_scale);
                        batches.extend(self.lower_isolated_clip(
                            LayerGroup {
                                commands: &source,
                                scale,
                                layer: isolation.layer,
                                generation: clip_raster_generation(
                                    isolation.generation,
                                    [transform],
                                ),
                                bounds,
                                parent_clip: clip,
                                translation,
                            },
                            AnalyticClip::Rounded(radii),
                        )?);
                        continue;
                    }
                    let (combined, mask) =
                        self.push_hard_round_rect_mask(clip, *rrect, transform, scale, batches)?;
                    clips.push(combined);
                    clip_masks.push(mask);
                    self.counters.clip_rrect_pushes += 1;
                }
                PaintCommand::PushClipOval {
                    rect,
                    coverage,
                    isolation,
                    clip_transform,
                } => {
                    let parent = *clips.last().expect("clip stack");
                    let child_transform = transform;
                    let transform = clip_transform
                        .as_deref()
                        .map_or(transform, |clip| transform.then(*clip));
                    #[cfg(not(incular_d3d11))]
                    let [_, b, c, _, _, _] = transform.to_kurbo().as_coeffs();
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::HardEdge
                        && !*has_destination_effect.get_or_insert_with(|| reads_destination(scene))
                        && let Some(state) =
                            self.push_hard_oval_clip(parent, *rect, transform, scale)
                    {
                        clips.push(state);
                        clip_masks.push(None);
                        self.counters.clip_rrect_pushes += 1;
                        command_index += 1;
                        continue;
                    }
                    if *coverage == incular_painting::ClipCoverage::AntiAliasWithSaveLayer
                        && let Some((bounds, shape)) =
                            Self::oval_isolation_shape(*rect, transform, scale)
                    {
                        let end = crate::compositor::find_clip_end(commands, command_index)?;
                        let start = command_index + 1;
                        command_index = end + 1;
                        let isolation = self.clip_isolation_or_canvas(*isolation);
                        let bounds =
                            Rect::from_origin_size(self.target_origin + bounds.origin, bounds.size);
                        let (source, translation) =
                            placed_clip_children(&commands[start..end], child_transform);
                        let generation = clip_raster_generation(
                            isolation.generation,
                            [transform, child_transform],
                        );
                        batches.extend(self.lower_isolated_clip(
                            LayerGroup {
                                commands: &source,
                                scale,
                                layer: isolation.layer,
                                generation,
                                bounds,
                                parent_clip: parent,
                                translation,
                            },
                            shape,
                        )?);
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    {
                        if *coverage == incular_painting::ClipCoverage::AntiAlias
                            && !clip_scope_requires_binary_coverage(
                                scene,
                                command,
                                &mut has_destination_effect,
                                &mut destination_clip_scopes,
                            )
                        {
                            let geometry = if rect.size.width <= 0. || rect.size.height <= 0. {
                                None
                            } else if b == 0. && c == 0. {
                                transform
                                    .try_transform_rect_bbox(*rect)
                                    .map(|bounds| (bounds, AnalyticClip::Oval))
                            } else {
                                AffineOvalClip::new(*rect, transform, scale)
                                    .map(|oval| (oval.bounds, AnalyticClip::AffineOval(oval)))
                            };
                            let state = geometry.map_or(ClipState::Empty, |(bounds, shape)| {
                                self.push_analytic_clip(parent, bounds, scale, shape)
                            });
                            clips.push(state);
                            clip_masks.push(None);
                            command_index += 1;
                            continue;
                        }
                    }
                    let depth = stencil_depth(parent);
                    if depth == MAX_STENCIL_CLIP_DEPTH {
                        return Err(RendererError::StencilDepthOverflow);
                    }
                    // The oval at the origin, placed by the transform: a
                    // scrolling or repeated oval keeps one retained mesh.
                    let path = self.shape_path(true, rect.size);
                    let transform = transform.then(Transform::translation(rect.origin));
                    let key = PathMeshKey {
                        path: path.id(),
                        kind: PathMeshKind::Fill(FillRule::NonZero),
                    };
                    if self.ensure_path_mesh(key, &path) {
                        let instance = clip_path_instance(
                            transform,
                            scale,
                            self.target_width as f32,
                            self.target_height as f32,
                        );
                        batches.push(DrawBatch::StencilPath {
                            clip: parent,
                            key,
                            instance,
                            more: Vec::new(),
                            increment: true,
                        });
                        clips.push(with_stencil_depth(parent, depth + 1));
                        clip_masks.push(Some(ClipMask::Path { key, instance }));
                    } else {
                        clips.push(ClipState::Empty);
                        clip_masks.push(None);
                    }
                }
                PaintCommand::PushClipPath {
                    path,
                    fill_rule,
                    coverage,
                    isolation,
                } => {
                    let parent = *clips.last().expect("clip stack");
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::HardEdge
                        && let Some(oval) = path.axis_aligned_oval_bounds()
                        && !*has_destination_effect.get_or_insert_with(|| reads_destination(scene))
                        && let Some(state) =
                            self.push_hard_oval_clip(parent, oval, transform, scale)
                    {
                        clips.push(state);
                        clip_masks.push(None);
                        self.counters.clip_path_pushes += 1;
                        command_index += 1;
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::AntiAliasWithSaveLayer
                        && let Some((shape, fixed_scan)) =
                            self.plan_analytic_path_clip(path, *fill_rule, transform, parent, scale)
                    {
                        let end = crate::compositor::find_clip_end(commands, command_index)?;
                        let visible = Rect::from_origin_size(
                            self.target_origin,
                            Size::new(
                                self.target_width as f32 / scale,
                                self.target_height as f32 / scale,
                            ),
                        );
                        // The analytic clip keeps an edge guard outside its
                        // mathematical bounds. Preserve the source there so
                        // the offscreen quad cannot cut off the last sample.
                        let guarded = crate::compositor::uniform_outset(shape.bounds(), 1. / scale);
                        let world_bounds = Rect::from_origin_size(
                            self.target_origin + guarded.origin,
                            guarded.size,
                        );
                        if let Some(bounds) = world_bounds.intersection(visible) {
                            let final_clip =
                                self.push_analytic_path_clip(parent, shape, fixed_scan, scale);
                            // Rasterize the source without the path. The
                            // final compositor samples it exactly once with
                            // the path and its ancestors as the parent clip.
                            let isolation = self.clip_isolation_or_canvas(*isolation);
                            let (source, translation) =
                                placed_clip_children(&commands[command_index + 1..end], transform);
                            let generation =
                                clip_raster_generation(isolation.generation, [transform]);
                            if let Some(batch) = self.lower_opacity_group(
                                LayerGroup {
                                    commands: &source,
                                    scale,
                                    layer: isolation.layer,
                                    generation,
                                    bounds,
                                    parent_clip: final_clip,
                                    translation,
                                },
                                1.,
                            )? {
                                batches.push(batch);
                            }
                        }
                        self.counters.clip_path_pushes += 1;
                        command_index = end + 1;
                        continue;
                    }
                    #[cfg(not(incular_d3d11))]
                    if *coverage == incular_painting::ClipCoverage::AntiAlias
                        && !clip_scope_requires_binary_coverage(
                            scene,
                            command,
                            &mut has_destination_effect,
                            &mut destination_clip_scopes,
                        )
                        && let Some(state) = path
                            .elliptical_rrect_clip()
                            .and_then(|shape| {
                                self.push_elliptical_rrect_clip(parent, shape, transform, scale)
                            })
                            .or_else(|| {
                                self.plan_analytic_path_clip(
                                    path, *fill_rule, transform, parent, scale,
                                )
                                .map(|(shape, fixed_scan)| {
                                    self.push_analytic_path_clip(parent, shape, fixed_scan, scale)
                                })
                            })
                    {
                        clips.push(state);
                        clip_masks.push(None);
                        self.counters.clip_path_pushes += 1;
                        command_index += 1;
                        continue;
                    }
                    #[cfg(incular_d3d11)]
                    let _ = (coverage, isolation);
                    let depth = stencil_depth(parent);
                    if depth == MAX_STENCIL_CLIP_DEPTH {
                        return Err(RendererError::StencilDepthOverflow);
                    }
                    let Some(bounds) = path.tight_bounds() else {
                        clips.push(ClipState::Empty);
                        clip_masks.push(None);
                        self.counters.clip_path_pushes += 1;
                        command_index += 1;
                        continue;
                    };
                    let scissor = intersect_clip_with_rect(
                        parent,
                        ClipRect::hard(transform.transform_rect_bbox(bounds)),
                    );
                    let key = PathMeshKey {
                        path: path.id(),
                        kind: PathMeshKind::Fill(*fill_rule),
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    let ready = scissor != ClipState::Empty && {
                        let run = if resume.is_some() {
                            &mut picture_clips
                        } else {
                            &mut outer_clips
                        };
                        if run.should_scan(command_index, commands.len())
                            && !self.gpu_path_cache.contains_key(&key)
                        {
                            run.scan(self, commands, command_index, transforms, parent, scale);
                        }
                        self.ensure_mesh_with(key, path, || run.mesh(key, path))
                    };
                    #[cfg(target_arch = "wasm32")]
                    let ready = scissor != ClipState::Empty && self.ensure_path_mesh(key, path);
                    if !ready {
                        clips.push(ClipState::Empty);
                        clip_masks.push(None);
                    } else {
                        let instance = clip_path_instance(
                            transform,
                            scale,
                            self.target_width as f32,
                            self.target_height as f32,
                        );
                        batches.push(DrawBatch::StencilPath {
                            clip: parent,
                            key,
                            instance,
                            more: Vec::new(),
                            increment: true,
                        });
                        clips.push(with_stencil_depth(scissor, depth + 1));
                        clip_masks.push(Some(ClipMask::Path { key, instance }));
                        self.counters.stencil_depth_max =
                            self.counters.stencil_depth_max.max(u64::from(depth + 1));
                    }
                    self.counters.clip_path_pushes += 1;
                }
                PaintCommand::PopClip => {
                    if clips.len() > 1 {
                        let child = clips.pop().expect("checked clip stack");
                        let parent = *clips.last().expect("parent clip stack");
                        if let Some(mask) = clip_masks.pop().expect("matching mask stack") {
                            debug_assert_eq!(stencil_depth(child), stencil_depth(parent) + 1);
                            match mask {
                                ClipMask::RRect(instance) => {
                                    batches.push(DrawBatch::StencilRRect {
                                        clip: child,
                                        instance,
                                        increment: false,
                                    })
                                }
                                ClipMask::Path { key, instance } => {
                                    batches.push(DrawBatch::StencilPath {
                                        clip: child,
                                        key,
                                        instance,
                                        more: Vec::new(),
                                        increment: false,
                                    })
                                }
                            }
                        }
                    }
                    self.counters.clip_pops += 1;
                }
            }
            command_index += 1;
        }
        if clips.len() != 1 || clip_masks.len() != 1 {
            return Err(RendererError::UnbalancedClipStack);
        }
        Ok(())
    }

    /// A singular filter contributes no input. Its restore still
    /// paints the child over transparency, and blends transparent pixels
    /// within the receiving clip.
    fn lower_transparent_backdrop_restore(
        &mut self,
        layer: incular_painting::LayerId,
        commands: &[PaintCommand],
        transform: Transform,
        scale: f32,
        parent_clip: ClipState,
        mode: BlendMode,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let Some(receiving) =
            clip_device_region(parent_clip, scale, self.target_width, self.target_height)
        else {
            return Ok(None);
        };
        let bounds = Rect::from_origin_size(
            self.target_origin
                + Offset::new(receiving.x as f32 / scale, receiving.y as f32 / scale),
            Size::new(
                receiving.width as f32 / scale,
                receiving.height as f32 / scale,
            ),
        );
        let (source, translation) = placed_clip_children(commands, transform);
        // A previous non-singular filter may have left a backing with the
        // same dimensions. Recycle its allocation, not its pixels.
        self.release_opacity_sources(&[layer]);
        let opacity = std::mem::replace(&mut self.content_opacity, 1.);
        let rendered = self.render_offscreen_group(
            LayerGroup {
                commands: &source,
                scale,
                layer,
                generation: 0,
                bounds,
                parent_clip,
                translation,
            },
            "incular transparent backdrop restore",
            None,
            true,
        );
        self.content_opacity = opacity;
        let Some((source, _)) = rendered? else {
            return Ok(None);
        };
        let mut instance = blend_instance(
            Placed::new(source.origin, source.width, source.height),
            Placed::new(self.target_origin, self.target_width, self.target_height),
            scale,
            mode,
        );
        instance.alpha = opacity;
        Ok(Some(DrawBatch::Blend {
            clip: parent_clip,
            layer,
            source: BlendSource::Group,
            mode,
            instance,
        }))
    }

    fn oval_isolation_shape(
        rect: Rect,
        transform: Transform,
        scale: f32,
    ) -> Option<(Rect, AnalyticClip)> {
        if !(rect.size.width > 0. && rect.size.height > 0.) || !transform.has_drawable_area() {
            return None;
        }
        #[cfg(incular_d3d11)]
        {
            let _ = scale;
            transform
                .is_translation()
                .then(|| (transform.transform_rect_bbox(rect), AnalyticClip::Oval))
        }
        #[cfg(not(incular_d3d11))]
        {
            let [_, b, c, _, _, _] = transform.coefficients();
            if b == 0. && c == 0. {
                return transform
                    .try_transform_rect_bbox(rect)
                    .map(|bounds| (bounds, AnalyticClip::Oval));
            }
            let oval = AffineOvalClip::new(rect, transform, scale)?;
            Some((oval.bounds, AnalyticClip::AffineOval(oval)))
        }
    }

    fn lower_isolated_clip(
        &mut self,
        group: LayerGroup<'_>,
        shape: AnalyticClip,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let scale = group.scale;
        let rect = group.bounds;
        let visible = Rect::from_origin_size(
            self.target_origin,
            Size::new(
                self.target_width as f32 / scale,
                self.target_height as f32 / scale,
            ),
        );
        let Some(bounds) = rect.intersection(visible) else {
            return Ok(None);
        };
        let Some(DrawBatch::Offscreen {
            clip,
            layer,
            mut instance,
        }) = self.lower_opacity_group(LayerGroup { bounds, ..group }, 1.)?
        else {
            return Ok(None);
        };
        // Mask the composed source once in parent framebuffer pixels. Keep the
        // shape in its original coordinates even if the target was cropped.
        let local = Rect::from_origin_size(rect.origin - self.target_origin, rect.size);
        instance.clip_rect = shape.shader_rect(local, scale);
        let (radii, shape) = shape.shader_parts();
        instance.clip_radii = radii;
        instance.options[1] = shape as f32;
        Ok(Some(DrawBatch::Offscreen {
            clip,
            layer,
            instance,
        }))
    }

    fn clip_isolation_or_canvas(
        &mut self,
        isolation: Option<incular_painting::ClipIsolation>,
    ) -> incular_painting::ClipIsolation {
        // Canvas clips have no stable layer ID. Their source can live for
        // this scene only, just like a Canvas saveLayer occurrence.
        isolation.unwrap_or_else(|| incular_painting::ClipIsolation {
            layer: self.take_canvas_group_layer(),
            generation: 0,
        })
    }

    fn take_canvas_group_layer(&mut self) -> incular_painting::LayerId {
        let index = self.canvas_group_count;
        self.canvas_group_count = index.checked_add(1).expect("Canvas group count exhausted");
        incular_painting::LayerId::canvas_group(index)
    }

    fn canvas_shader_coverage(
        &self,
        clip: ClipState,
        transform: Transform,
        scale: f32,
    ) -> Option<RRect> {
        let visible = clip_device_region(clip, scale, self.target_width, self.target_height)?;
        let inverse = transform.inverse()?;
        // Only the established clip should produce coverage. Enclose it in
        // shader coordinates with a one-device-pixel guard so this quad's
        // antialiasing stays offscreen or outside the clip.
        let coverage = Rect::from_origin_size(
            Offset::new(
                (visible.x as f32 - 1.) / scale,
                (visible.y as f32 - 1.) / scale,
            ),
            Size::new(
                (visible.width as f32 + 2.) / scale,
                (visible.height as f32 + 2.) / scale,
            ),
        );
        inverse
            .try_transform_rect_bbox(coverage)
            .map(|bounds| RRect::new(bounds, incular_painting::CornerRadii::ZERO))
    }

    fn lower_canvas_filter_layer(
        &mut self,
        commands: &[PaintCommand],
        placement: Placement,
        bounds: Option<Rect>,
        paint: incular_painting::CanvasLayerPaint,
        filter: &incular_painting::ImageFilter,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let Placement {
            transform,
            scale,
            clip: parent_clip,
        } = placement;
        let opacity = normalize_opacity(paint.opacity);
        let filters_transparent = paint
            .color_filter
            .is_some_and(|filter| filter.apply([0.; 4])[3] > 0.);
        let transparent_affects_destination = canvas_restore_needs_transparency(paint.blend_mode);
        let needs_prior_clip = filters_transparent || transparent_affects_destination;
        let image_filter_floods = super::canvas_filters::colors_transparent(filter);
        if paint.blend_mode == BlendMode::Dst
            || (!needs_prior_clip && !image_filter_floods && (opacity <= 0. || commands.is_empty()))
            || !transform.has_drawable_area()
        {
            return Ok(None);
        }
        let Some(visible) =
            clip_device_region(parent_clip, scale, self.target_width, self.target_height)
        else {
            return Ok(None);
        };
        let crop = Rect::from_origin_size(
            Offset::new(visible.x as f32 / scale, visible.y as f32 / scale),
            Size::new(visible.width as f32 / scale, visible.height as f32 / scale),
        );
        // The source is computed before cropping the output: a blur/dilate/
        // matrix can bring ink outside the previous clip into visible pixels.
        let Some(local_crop) = transform
            .inverse()
            .and_then(|inverse| inverse.try_transform_rect_bbox(crop))
        else {
            return Ok(None);
        };
        let known_source = super::canvas_filters::source_bounds(commands, scale);
        let source_bounds = if filters_transparent || image_filter_floods {
            // Flooding input coverage is different from destructive restore
            // flooding output coverage. Keep source ink outside the prior
            // clip so it can still filter into the receiving region.
            let mut union = Some(local_crop);
            if let Some(ink) = known_source {
                add_composition_bounds(&mut union, ink);
            }
            union.unwrap_or(local_crop)
        } else if transparent_affects_destination {
            known_source.unwrap_or(local_crop)
        } else if let Some(hint) = bounds {
            hint
        } else {
            known_source.unwrap_or(local_crop)
        };
        if source_bounds.size.width <= 0. || source_bounds.size.height <= 0. {
            return self.lower_canvas_layer(&[], transform, parent_clip, scale, bounds, paint);
        }
        let world = Transform::translation(self.target_origin).then(transform);
        let Some(filtered) =
            super::canvas_filters::compile(commands, filter, source_bounds, world, scale, || {
                self.take_canvas_group_layer()
            })?
        else {
            return self.lower_canvas_layer(&[], transform, parent_clip, scale, bounds, paint);
        };
        let world_to_active = Transform::translation(Offset::ZERO - self.target_origin);
        if filtered.isolates_source
            && opacity == 1.
            && paint.color_filter.is_none()
            && paint.blend_mode == BlendMode::SrcOver
        {
            // The outermost active filter already isolates all the content.
            // A second snapshot would add fractional resampling and another
            // UNorm rounding at a boundary with no paint attributes to apply.
            let mut batches =
                self.lower_commands(&filtered.commands, scale, world_to_active, parent_clip)?;
            let result = if batches.len() <= 1 {
                Ok(batches.pop())
            } else {
                Err(RendererError::InvalidCanvasFilterSource)
            };
            crate::batch_vecs::recycle(batches);
            return result;
        }
        self.lower_canvas_layer(
            &filtered.commands,
            world_to_active,
            parent_clip,
            scale,
            // Stage bounds are logical. Integer morphology radii and raster
            // edge rounding can extend by one device pixel.
            Some(crate::compositor::uniform_outset(
                filtered.bounds,
                scale.recip(),
            )),
            paint,
        )
    }

    fn lower_canvas_layer(
        &mut self,
        commands: &[PaintCommand],
        transform: Transform,
        parent_clip: ClipState,
        scale: f32,
        bounds: Option<Rect>,
        paint: incular_painting::CanvasLayerPaint,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let opacity = normalize_opacity(paint.opacity);
        let filters_transparent = paint
            .color_filter
            .is_some_and(|filter| filter.apply([0.; 4])[3] > 0.);
        // Modes in which a zero-alpha source still changes a live destination.
        let transparent_affects_destination = canvas_restore_needs_transparency(paint.blend_mode);
        let needs_prior_clip = filters_transparent || transparent_affects_destination;
        if paint.blend_mode == BlendMode::Dst
            || (!needs_prior_clip && (opacity <= 0. || commands.is_empty()))
            || !transform.has_drawable_area()
        {
            return Ok(None);
        }
        let Some(visible) =
            clip_device_region(parent_clip, scale, self.target_width, self.target_height)
        else {
            return Ok(None);
        };
        let crop = Rect::from_origin_size(
            Offset::new(visible.x as f32 / scale, visible.y as f32 / scale),
            Size::new(visible.width as f32 / scale, visible.height as f32 / scale),
        );
        let shapes = commands;
        let positioned;
        let (commands, translation) = if transform.is_translation() {
            (commands, transform.translation_offset())
        } else {
            positioned = [
                &[PaintCommand::PushTransform { transform }][..],
                commands,
                &[PaintCommand::PopTransform][..],
            ]
            .concat();
            (positioned.as_slice(), Offset::ZERO)
        };
        let rect = if needs_prior_clip {
            // Destination-changing transparent pixels and filter-generated
            // pixels must both cover the previous clip, not the bounds hint.
            crop
        } else if let Some(bounds) = bounds {
            if bounds.size.width <= 0. || bounds.size.height <= 0. {
                return Ok(None);
            }
            let Some(region) = transform
                .try_transform_rect_bbox(bounds)
                .and_then(|rect| rect.intersection(crop))
            else {
                return Ok(None);
            };
            region
        } else if crate::compositor::commands_are_bounded_shapes(shapes) {
            // Shapes have known paint extents: avoid allocating a
            // window-sized texture for a tiny group, such as the layer that
            // Canvas records around a shape drawn with an artistic mode.
            let Some(region) = crate::compositor::display_list_composition_bounds(commands, scale)
                .and_then(|source| {
                    Transform::translation(translation).try_transform_rect_bbox(source)
                })
                .and_then(|source| {
                    // A fractional placement can introduce a fringe even
                    // when the original canvas coordinates were integral.
                    let margin = if device_pixel_aligned(
                        Rect::from_origin_size(translation, Size::ZERO),
                        scale,
                    ) {
                        0.
                    } else {
                        1. / scale
                    };
                    crate::compositor::uniform_outset(source, margin).intersection(crop)
                })
            else {
                return Ok(None);
            };
            region
        } else {
            crop
        };
        let group = LayerGroup {
            commands,
            scale,
            layer: self.take_canvas_group_layer(),
            generation: 0,
            bounds: Rect::from_origin_size(rect.origin + self.target_origin, rect.size),
            parent_clip,
            translation,
        };
        if paint.blend_mode == BlendMode::SrcOver && paint.color_filter.is_none() {
            return self.lower_opacity_group(group, opacity);
        }
        let Some((source, _)) = self.render_offscreen_group(
            group,
            "incular Canvas layer source",
            None,
            needs_prior_clip,
        )?
        else {
            return Ok(None);
        };
        let (target, blend_source, composite_alpha) = if let Some(filter) = paint.color_filter {
            let Some(effect) =
                self.render_color_filter_from_source(scale, group.layer, filter, source, opacity)?
            else {
                return Ok(None);
            };
            (
                Placed::new(effect.origin, effect.width, effect.height),
                BlendSource::Effect,
                1.,
            )
        } else {
            (
                Placed::new(source.origin, source.width, source.height),
                BlendSource::Group,
                opacity,
            )
        };
        self.counters.effect_chain_compilations += 1;
        let parent = Placed::new(self.target_origin, self.target_width, self.target_height);
        if paint.blend_mode == BlendMode::SrcOver {
            Ok(Some(DrawBatch::Filtered {
                clip: parent_clip,
                layer: group.layer,
                instance: composite_instance(target, parent, scale, composite_alpha),
            }))
        } else {
            let mut instance = blend_instance(target, parent, scale, paint.blend_mode);
            instance.alpha = composite_alpha;
            Ok(Some(DrawBatch::Blend {
                clip: parent_clip,
                layer: group.layer,
                mode: paint.blend_mode,
                source: blend_source,
                instance,
            }))
        }
    }

    #[cfg(not(incular_d3d11))]
    pub(super) fn precise_opacity_restore(&self, batch: DrawBatch) -> DrawBatch {
        if !matches!(
            self.config.format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        ) {
            return batch;
        }
        let DrawBatch::Offscreen {
            clip,
            layer,
            mut instance,
        } = batch
        else {
            return batch;
        };
        // Fractional compositor commands that did not opt into Flutter's
        // byte layer boundary retain the ordinary floating-point blend.
        let alpha = instance.alpha;
        if incular_painting::flutter_layer_opacity(alpha) != alpha {
            return DrawBatch::Offscreen {
                clip,
                layer,
                instance,
            };
        }
        instance.options = [
            BlendMode::SrcOver.code() as f32,
            self.target_width as f32,
            self.target_height as f32,
            PRECISE_OPACITY_RESTORE,
        ];
        instance.color = [0.; 4];
        DrawBatch::Blend {
            clip,
            layer,
            source: BlendSource::Group,
            mode: BlendMode::SrcOver,
            instance,
        }
    }

    pub(super) fn lower_opacity_group(
        &mut self,
        group: LayerGroup<'_>,
        alpha: f32,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let (parent_clip, layer, scale) = (group.parent_clip, group.layer, group.scale);
        let active = Placed::new(self.target_origin, self.target_width, self.target_height);
        let Some((target, hit)) =
            self.render_offscreen_group(group, "incular retained opacity group", None, false)?
        else {
            return Ok(None);
        };
        if hit {
            self.counters.offscreen_group_cache_hits += 1;
        } else {
            self.counters.offscreen_group_cache_misses += 1;
            self.counters.offscreen_group_rerenders += 1;
        }
        Ok(Some(DrawBatch::Offscreen {
            clip: parent_clip,
            layer,
            instance: composite_instance(
                Placed::new(target.origin, target.width, target.height),
                active,
                scale,
                alpha,
            ),
        }))
    }

    /// Lowers a shader mask the way Flutter's `ShaderMaskLayer` paints it:
    /// the child renders into an isolated group, the mask rectangle is then
    /// drawn into that group with the shader as source and the child as
    /// destination under the mask blend mode, and the result composites
    /// into the parent with srcOver.
    pub(super) fn lower_shader_mask_group(
        &mut self,
        group: LayerGroup<'_>,
        mask: &ShaderMaskStage<'_>,
    ) -> Result<Option<DrawBatch>, RendererError> {
        let (parent_clip, layer, scale) = (group.parent_clip, group.layer, group.scale);
        let active = Placed::new(self.target_origin, self.target_width, self.target_height);
        let Some((target, hit)) = self.render_offscreen_group(
            group,
            "incular retained shader mask group",
            Some(mask),
            false,
        )?
        else {
            return Ok(None);
        };
        if hit {
            self.counters.effect_stage_cache_hits += 1;
        } else {
            self.counters.effect_stage_cache_misses += 1;
            self.counters.effect_stage_rerenders += 1;
        }
        self.counters.effect_chain_compilations += 1;
        Ok(Some(DrawBatch::Offscreen {
            clip: parent_clip,
            layer,
            instance: composite_instance(
                Placed::new(target.origin, target.width, target.height),
                active,
                scale,
                1.,
            ),
        }))
    }

    /// Renders the mask rectangle filled with the shader into the effect
    /// texture of `layer`, sized like the group target being lowered, and
    /// adds a hard-covered blend over the group's child. Pixels outside the
    /// transformed quad must never be blended: even a transparent source
    /// changes the destination under modes such as Modulate. Flutter's
    /// ShaderMaskLayer explicitly draws its rectangle without antialiasing.
    fn lower_shader_mask_fill(
        &mut self,
        mask: &ShaderMaskStage<'_>,
        scale: f32,
        placement: Transform,
        layer: incular_painting::LayerId,
        batches: &mut Vec<DrawBatch>,
    ) -> Result<(), RendererError> {
        let size = mask.mask_size;
        if !(size.width.is_finite() && size.height.is_finite())
            || size.width <= 0.
            || size.height <= 0.
            || placement.inverse().is_none()
        {
            return Ok(());
        }
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let square = RRect::new(rect, incular_rendering::CornerRadii::ZERO);
        let mask_rect = placement.transform_rect_bbox(rect);
        let (width, height) = (self.target_width, self.target_height);
        let gradient = self.ensure_gradient(mask.shader);
        let instance = shader_mask_fill_instance(
            square,
            mask.shader,
            placement,
            scale,
            Size::new(width as f32, height as f32),
        );
        let mut fill = Vec::new();
        append_rrect(&mut fill, ClipState::Unbounded, gradient, instance);
        if let Some(previous) = self.effect_cache.remove(&layer) {
            self.remove_effect_cache_bytes(previous.bytes);
            self.offscreen_target_pool.recycle(previous.target);
        }
        let target = if let Some(target) =
            self.offscreen_target_pool
                .take(width, height, self.config.format)
        {
            self.counters.effect_texture_pool_hits += 1;
            target
        } else {
            self.counters.effect_texture_pool_misses += 1;
            self.counters.effect_texture_creations += 1;
            self.create_offscreen_target(width, height, "incular shader mask fill")
        };
        self.render_batches_into(&fill, scale, width, height, &target)?;
        let bind_group =
            self.create_composite_bind_group(&target, "incular shader mask bind group");
        let bytes = target.bytes();
        self.effect_cache.insert(
            layer,
            EffectCacheEntry {
                target,
                bind_group,
                width,
                height,
                scale_factor_bits: scale.to_bits(),
                source_generation: 0,
                sigma_x_bits: 0,
                sigma_y_bits: 0,
                matrix_bits: [0; 20],
                stage_bits: [0; 7],
                device_generation: self.device_generation,
                last_used_frame: self.counters.frames,
                bytes,
                downsample_factor: 1,
                revision: next_texture_revision(),
                backdrop_signature: None,
                footprint: None,
            },
        );
        self.add_effect_cache_bytes(bytes);
        self.counters.shader_mask_passes += 1;
        let placed = Placed::new(self.target_origin, width, height);
        let (clip, stencil) = if shader_mask_needs_stencil(mask_rect, placement, scale) {
            self.push_hard_round_rect_mask(ClipState::Unbounded, square, placement, scale, batches)?
        } else {
            (ClipState::Rect(ClipRect::hard(mask_rect)), None)
        };
        batches.push(DrawBatch::Blend {
            clip,
            layer,
            source: BlendSource::Effect,
            mode: mask.blend_mode,
            instance: blend_instance(placed, placed, scale, mask.blend_mode),
        });
        if let Some(ClipMask::RRect(instance)) = stencil {
            batches.push(DrawBatch::StencilRRect {
                clip,
                instance,
                increment: false,
            });
        }
        Ok(())
    }

    /// Bypass the offscreen texture only for one supported primitive.
    /// A compound paint or nested effect keeps ordinary group semantics.
    #[cfg(not(incular_d3d11))]
    fn lower_projective_stroke(
        &mut self,
        commands: &[PaintCommand],
        projection: incular_core::Matrix4,
        scale: f32,
        translation: Offset,
        clip: ClipState,
        batches: &mut Vec<DrawBatch>,
    ) -> bool {
        use incular_core::Matrix4;

        let origin = self.target_origin;
        let mut transform = Transform::translation(translation + origin);
        let mut transforms = Vec::new();
        let mut path = None;
        for command in incular_rendering::expand_pictures(commands) {
            match command {
                PaintCommand::PushTransform { transform: local } => {
                    transforms.push(transform);
                    transform = transform.then(*local);
                }
                PaintCommand::PopTransform => {
                    let Some(previous) = transforms.pop() else {
                        return false;
                    };
                    transform = previous;
                }
                PaintCommand::StrokePath {
                    path: shape,
                    brush: Brush::Solid(color),
                    stroke,
                } if path.is_none() => {
                    path = Some((shape, *color, *stroke, transform));
                }
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
                _ => return false,
            }
        }
        if !transforms.is_empty() {
            return false;
        }
        let Some((path, color, stroke, transform)) = path else {
            return false;
        };
        let matrix = Matrix4::translation(-f64::from(origin.x), -f64::from(origin.y), 0.)
            .multiply(projection)
            .multiply(Matrix4::from_affine(transform));
        let surface = [self.target_width as f32, self.target_height as f32];
        if color.alpha == 255
            && scale.is_finite()
            && scale > 0.
            && let Some(corners) = diagonal_stroke_corners(path, stroke.width, stroke.cap)
        {
            let [_, _, _, wx, _, _, _, wy, _, _, _, _, _, _, _, w0] = *matrix.columns();
            // Positive and bounded W at every corner keeps the whole
            // convex stroke on the visible side of the projection pole.
            if corners.iter().all(|p| {
                let w = wx * p.x + wy * p.y + w0;
                w.is_finite() && w > 0.125
            }) {
                let polygon = corners.map(|p| {
                    let p = matrix.transform_point(incular_core::Point64::new(p.x, p.y));
                    kurbo::Point::new(p.x * f64::from(scale), p.y * f64::from(scale))
                });
                if let Some(instance) = convex_solid_instance(polygon, 4, color, surface)
                    && self.append_convex_path(batches, clip, instance)
                {
                    return true;
                }
            }
        }
        let Some(instance) =
            projective_solid_stroke_instance(path, stroke, color, matrix, scale, surface)
        else {
            return false;
        };
        let Some(kind) = stroke_mesh_kind(stroke, PathPlacement { transform, scale }) else {
            return false;
        };
        let key = PathMeshKey {
            path: path.id(),
            kind,
        };
        if !self.ensure_path_mesh(key, path) {
            return false;
        }
        batches.push(DrawBatch::Path {
            clip,
            key,
            gradient: None,
            more: Vec::new(),
            instance,
            filter: None,
            bounds: BatchBounds::UNKNOWN,
        });
        true
    }

    pub(super) fn lower_source_group(
        &mut self,
        group: LayerGroup<'_>,
    ) -> Result<Option<CachedSource>, RendererError> {
        self.lower_source_group_with_scan(group, None, false)
    }

    pub(super) fn lower_source_group_with_scan(
        &mut self,
        group: LayerGroup<'_>,
        scan: Option<&crate::compound_aa::CompoundStrokeSource>,
        preserve_snapshot_origin: bool,
    ) -> Result<Option<CachedSource>, RendererError> {
        self.lower_source_group_with_transparency(group, scan, preserve_snapshot_origin, false)
    }

    pub(super) fn lower_source_group_with_transparency(
        &mut self,
        group: LayerGroup<'_>,
        scan: Option<&crate::compound_aa::CompoundStrokeSource>,
        preserve_snapshot_origin: bool,
        keep_transparent: bool,
    ) -> Result<Option<CachedSource>, RendererError> {
        let base_source = !commands_have_effects(group.commands);
        let Some((source, hit)) = self.render_offscreen_group_prepared(
            group,
            OffscreenPurpose::FilterSource,
            None,
            keep_transparent,
            scan,
            preserve_snapshot_origin,
        )?
        else {
            return Ok(None);
        };
        match (base_source, hit) {
            (true, true) => self.counters.effect_source_cache_hits += 1,
            (false, true) => self.counters.effect_stage_cache_hits += 1,
            (true, false) => {
                self.counters.effect_source_cache_misses += 1;
                self.counters.effect_source_rerenders += 1;
            }
            (false, false) => {
                self.counters.effect_stage_cache_misses += 1;
                self.counters.effect_stage_rerenders += 1;
            }
        }
        Ok(Some(source))
    }

    /// Renders a layer group into its retained offscreen target, reusing the
    /// cached target while its generation, size, scale, format and device
    /// still match. Returns the target placement and whether it was a cache
    /// hit, or `None` when the group covers no pixels.
    fn render_offscreen_group(
        &mut self,
        group: LayerGroup<'_>,
        label: &'static str,
        mask: Option<&ShaderMaskStage<'_>>,
        keep_transparent: bool,
    ) -> Result<Option<(CachedSource, bool)>, RendererError> {
        self.render_offscreen_group_prepared(
            group,
            OffscreenPurpose::Group(label),
            mask,
            keep_transparent,
            None,
            false,
        )
    }

    fn render_offscreen_group_prepared(
        &mut self,
        group: LayerGroup<'_>,
        purpose: OffscreenPurpose,
        mask: Option<&ShaderMaskStage<'_>>,
        keep_transparent: bool,
        scan: Option<&crate::compound_aa::CompoundStrokeSource>,
        preserve_snapshot_origin: bool,
    ) -> Result<Option<(CachedSource, bool)>, RendererError> {
        let LayerGroup {
            commands,
            scale,
            layer,
            generation,
            bounds,
            parent_clip,
            translation,
        } = group;
        let active_origin = self.target_origin;
        if parent_clip == ClipState::Empty
            || !bounds.origin.x.is_finite()
            || !bounds.origin.y.is_finite()
            || !bounds.size.width.is_finite()
            || !bounds.size.height.is_finite()
            || bounds.size.width <= 0.
            || bounds.size.height <= 0.
        {
            return Ok(None);
        }
        let left = ((bounds.origin.x - active_origin.x) * scale).floor();
        let top = ((bounds.origin.y - active_origin.y) * scale).floor();
        let right = ((bounds.origin.x + bounds.size.width - active_origin.x) * scale).ceil();
        let bottom = ((bounds.origin.y + bounds.size.height - active_origin.y) * scale).ceil();
        let (origin, width_f, height_f) = if preserve_snapshot_origin {
            (
                bounds.origin,
                (bounds.size.width * scale).ceil(),
                (bounds.size.height * scale).ceil(),
            )
        } else {
            (
                Offset::new(
                    active_origin.x + left / scale,
                    active_origin.y + top / scale,
                ),
                right - left,
                bottom - top,
            )
        };
        let limit = self.device.limits().max_texture_dimension_2d;
        if width_f <= 0. || height_f <= 0. {
            return Ok(None);
        }
        if width_f > limit as f32 || height_f > limit as f32 {
            return Err(RendererError::OffscreenTargetTooLarge {
                width: width_f.min(u32::MAX as f32) as u32,
                height: height_f.min(u32::MAX as f32) as u32,
                limit,
            });
        }
        let width = width_f as u32;
        let height = height_f as u32;
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let target = CachedSource {
            origin,
            width,
            height,
        };
        let local_translation = translation - (target.origin - active_origin);
        let placed_mask = mask.map(|mask| (mask, mask.placement_in_target(local_translation)));
        let frame = self.counters.frames;
        if let Some(entry) = self.offscreen_cache.get_mut(&layer)
            && entry.generation == generation
            && entry.source_translation == Some(local_translation)
            && entry.mask_placement == placed_mask.map(|(_, placement)| placement)
            && entry.width == width
            && entry.height == height
            && entry.scale_factor_bits == scale.to_bits()
            && entry.target.format == self.window_gpu.config.format
            && entry.device_generation == self.device_generation
        {
            entry.last_used_frame = frame;
            self.counters.offscreen_texture_reuses += 1;
            return Ok(Some((target, true)));
        }
        if let Some(previous) = self.offscreen_cache.remove(&layer) {
            self.counters.offscreen_cached_bytes = self
                .counters
                .offscreen_cached_bytes
                .saturating_sub(previous.bytes);
            self.offscreen_target_pool.recycle(previous.target);
        }
        let saved_target = (self.target_width, self.target_height, self.target_origin);
        // The group renders without the table: the composite carries the slot.
        let saved_slot = std::mem::take(&mut self.lowering_slot);
        self.target_width = width;
        self.target_height = height;
        self.target_origin = target.origin;
        self.offscreen_nesting_depth += 1;
        // An isolated group is its own backdrop: its stages never share a
        // capture of another target.
        self.next_backdrop_scope += 1;
        let saved_scope = std::mem::replace(&mut self.backdrop_scope, self.next_backdrop_scope);
        self.counters.max_offscreen_nesting_depth = self
            .counters
            .max_offscreen_nesting_depth
            .max(self.offscreen_nesting_depth);
        let rendered = self.render_offscreen_children(
            commands,
            scale,
            local_translation,
            layer,
            generation,
            purpose,
            placed_mask,
            keep_transparent,
            scan,
        );
        self.target_width = saved_target.0;
        self.target_height = saved_target.1;
        self.target_origin = saved_target.2;
        self.backdrop_scope = saved_scope;
        self.lowering_slot = saved_slot;
        self.offscreen_nesting_depth = self.offscreen_nesting_depth.saturating_sub(1);
        Ok(rendered?.then_some((target, false)))
    }

    /// Lowers a group's commands for the current (offscreen) target and, if
    /// they draw anything, renders them into a newly cached target for
    /// `layer`. Returns whether anything was rendered.
    #[expect(
        clippy::too_many_arguments,
        reason = "the offscreen group parameters are forwarded unchanged to lower_commands and the cache entry; bundling them would add a per-call struct"
    )]
    fn render_offscreen_children(
        &mut self,
        commands: &[PaintCommand],
        scale: f32,
        translation: Offset,
        layer: incular_painting::LayerId,
        generation: u64,
        purpose: OffscreenPurpose,
        mask: Option<(&ShaderMaskStage<'_>, Transform)>,
        keep_transparent: bool,
        scan: Option<&crate::compound_aa::CompoundStrokeSource>,
    ) -> Result<bool, RendererError> {
        let mut batches = match scan.and_then(|scan| {
            scan.instances(
                self.target_origin,
                self.target_width,
                self.target_height,
                scale,
            )
        }) {
            Some(instances) if instances.is_empty() => Vec::new(),
            // Scanned rectangles are only ever followed by more of the
            // scan's own output: nothing needs to move past them.
            Some(instances) => vec![DrawBatch::Rectangles {
                clip: ClipState::Unbounded,
                instances,
                bounds: BatchBounds::UNKNOWN,
            }],
            None => self.lower_commands(
                commands,
                scale,
                Transform::translation(translation),
                ClipState::Unbounded,
            )?,
        };
        // Clip-only command streams (or an effect around no child) have no
        // pixels to isolate: allocate no target and submit no pass for them.
        if !keep_transparent && !batches_have_content(&batches) {
            crate::batch_vecs::recycle(batches);
            return Ok(false);
        }
        if let Some((mask, placement)) = mask {
            self.lower_shader_mask_fill(mask, scale, placement, layer, &mut batches)?;
        }
        let (width, height) = (self.target_width, self.target_height);
        // Only filter inputs need per-draw history, never ordinary opacity layers.
        let (label, footprint) = match purpose {
            OffscreenPurpose::FilterSource => (
                "incular retained effect source",
                self.effect_footprint(&batches, scale, width, height, translation),
            ),
            OffscreenPurpose::Group(label) => (label, None),
        };
        let target = if let Some(target) =
            self.offscreen_target_pool
                .take(width, height, self.config.format)
        {
            self.counters.offscreen_texture_reuses += 1;
            target
        } else {
            self.create_offscreen_target(width, height, label)
        };
        let bind_group = self.create_composite_bind_group(&target, label);
        let bytes = target.bytes();
        self.offscreen_cache.insert(
            layer,
            OffscreenCacheEntry {
                target,
                bind_group,
                width,
                height,
                scale_factor_bits: scale.to_bits(),
                generation,
                source_translation: Some(translation),
                mask_placement: mask.map(|(_, placement)| placement),
                matrix_glyph_ink: None,
                footprint,
                device_generation: self.device_generation,
                last_used_frame: self.counters.frames,
                bytes,
                revision: next_texture_revision(),
            },
        );
        self.counters.offscreen_cached_bytes =
            self.counters.offscreen_cached_bytes.saturating_add(bytes);
        self.counters.offscreen_peak_cached_bytes = self
            .counters
            .offscreen_peak_cached_bytes
            .max(self.counters.offscreen_cached_bytes);
        let rendered = self.render_cached_batches(&batches, scale, width, height, layer);
        crate::batch_vecs::recycle(batches);
        rendered.map(|()| true)
    }
}

fn canvas_restore_needs_transparency(mode: BlendMode) -> bool {
    matches!(
        mode,
        BlendMode::Clear
            | BlendMode::Src
            | BlendMode::SrcIn
            | BlendMode::DstIn
            | BlendMode::SrcOut
            | BlendMode::DstAtop
            | BlendMode::Modulate
    )
}

/// The transform, clip and clip-mask stacks of one `lower_commands_into`
/// call, pooled on the renderer so lowering a frame does not allocate them.
#[derive(Default)]
pub(super) struct LoweringStacks {
    transforms: Vec<Transform>,
    clips: Vec<ClipState>,
    clip_masks: Vec<Option<ClipMask>>,
}

impl LoweringStacks {
    /// Empties the stacks, releasing the masks they hold, and keeps their
    /// capacity.
    fn clear(&mut self) {
        self.transforms.clear();
        self.clips.clear();
        self.clip_masks.clear();
    }
}
