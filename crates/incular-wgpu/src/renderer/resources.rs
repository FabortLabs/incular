use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
fn paint_path_instance(
    path: &Path,
    brush: &Brush,
    kind: PathMeshKind,
    placement: PathPlacement,
    surface: [f32; 2],
    is_anti_alias: bool,
) -> GpuPathInstance {
    let instance = path_instance(brush, kind, placement, surface);
    if is_anti_alias {
        instance
    } else {
        instance.hard_edges(crate::render_plan::snap_hard_path(path, kind, placement))
    }
}

/// Whether `instance` is a plain (neither hairline nor projected) mesh
/// under a similarity: `[a, b, c, d]` is a rotation times a uniform scale,
/// up to the rounding a chain of rotations leaves.
fn plain_mesh(instance: &GpuPathInstance) -> bool {
    let [a, b, c, d] = instance.affine;
    let scale = a.hypot(b);
    let tolerance = scale * 1e-5;
    instance.options[1] == 0.
        && scale > 0.
        && scale.is_finite()
        && (a - d).abs() <= tolerance
        && (b + c).abs() <= tolerance
}

impl WgpuRenderer {
    pub(super) fn append_path(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        path: &std::sync::Arc<Path>,
        kind: PathMeshKind,
        brush: &Brush,
        placement: PathPlacement,
    ) {
        let slot = self.lowering_slot;
        // Slot content may move into the clip: the scene culled it already.
        if clip == ClipState::Empty || (slot == 0 && !path_visible(path, kind, placement, clip)) {
            return;
        }
        let surface = [self.target_width as f32, self.target_height as f32];
        // Exact device scans encode quantized edges and clipped winding
        // in the instance. Keep the cold path even when currently outside
        // the scissor: eligibility itself can change with placement.
        let elements = path.bez_path().elements();
        let scan = self.slots.affine(slot)
            && match (kind, brush) {
                (PathMeshKind::Fill(_), Brush::Solid(color)) => {
                    color.alpha == 255
                        && (3..=9).contains(&elements.len())
                        && elements.iter().all(|el| {
                            matches!(
                                el,
                                kurbo::PathEl::MoveTo(_)
                                    | kurbo::PathEl::LineTo(_)
                                    | kurbo::PathEl::ClosePath
                            )
                        })
                }
                (PathMeshKind::Fill(_), Brush::LinearGradient(g)) => {
                    elements.len() == 4 && g.stops.as_slice().len() == 2
                }
                (PathMeshKind::Stroke { .. }, Brush::Solid(color)) => {
                    color.alpha == 255
                        && matches!(elements.len(), 2 | 4 | 6 | 8)
                        && elements.as_chunks::<2>().0.iter().all(|pair| {
                            matches!(pair, [kurbo::PathEl::MoveTo(_), kurbo::PathEl::LineTo(_)])
                        })
                }
                _ => false,
            };
        if scan {
            self.note_slot(SlotReach::FIXED);
        }
        let device_scan = slot == 0 || scan;
        if device_scan
            && let (
                PathMeshKind::Stroke {
                    width,
                    cap,
                    device_linear: None,
                    ..
                },
                Brush::Solid(color),
            ) = (kind, brush)
            && let Some(instances) = crate::render_plan::disjoint_stroke_instances(
                path,
                f32::from_bits(width),
                cap,
                *color,
                placement,
                surface,
                clip,
            )
            && self.append_convex_paths(batches, clip, instances.into_iter().flatten())
        {
            return;
        }
        let convex = match (kind, brush) {
            _ if !device_scan => None,
            (PathMeshKind::Fill(_), Brush::Solid(color)) => {
                convex_path_instance(path, *color, placement, surface, clip)
            }
            (PathMeshKind::Fill(_), Brush::LinearGradient(gradient)) => {
                convex_gradient_triangle_instance(path, gradient, placement, surface)
            }
            (
                PathMeshKind::Stroke {
                    width,
                    cap,
                    device_linear: None,
                    ..
                },
                Brush::Solid(color),
            ) if color.alpha == 255 => diagonal_stroke_corners(path, f32::from_bits(width), cap)
                .and_then(|corners| {
                    let transform = placement.transform.to_kurbo();
                    let scale = f64::from(placement.scale);
                    let polygon = corners.map(|p| {
                        let p = transform * p;
                        kurbo::Point::new(p.x * scale, p.y * scale)
                    });
                    convex_solid_instance(polygon, 4, *color, surface)
                }),
            _ => None,
        };
        if let Some(instance) = convex
            && self.append_convex_path(batches, clip, instance)
        {
            return;
        }
        #[cfg(not(incular_d3d11))]
        if device_scan
            && let (PathMeshKind::Fill(_), Brush::Solid(color)) = (kind, brush)
            && color.alpha == 255
            && (5..=9).contains(&path.bez_path().elements().len())
            && let Some(outline) =
                crate::convex_clip::ConvexClip::new(path, placement.transform, placement.scale)
            && outline.scan.is_some()
        {
            // Draw one device-aligned cover quad with the same analytic
            // scan we use for the clip. This adds no mask pass, stores no
            // tessellation, and leaves curved or complex paths untouched.
            let bounds = outline.bounds;
            let scale = placement.scale;
            let outer = [
                (bounds.origin.x * scale).floor() - 1.,
                (bounds.origin.y * scale).floor() - 1.,
                ((bounds.origin.x + bounds.size.width) * scale).ceil() + 1.,
                ((bounds.origin.y + bounds.size.height) * scale).ceil() + 1.,
            ];
            let [left, top, right, bottom] = outer.map(|edge| edge / scale);
            let clip = self.push_convex_clip(clip, outline, scale);
            if clip != ClipState::Empty {
                append_rectangle(
                    batches,
                    clip,
                    RectangleInstance {
                        rect: Rect::from_origin_size(
                            Offset::new(left, top),
                            Size::new(right - left, bottom - top),
                        ),
                        color: *color,
                    },
                    scale,
                );
            }
            return;
        }
        self.append_mesh_path(batches, clip, path, kind, brush, placement, true);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "path lowering shares the frame's placement and batch state"
    )]
    pub(super) fn append_mesh_path(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        path: &Path,
        kind: PathMeshKind,
        brush: &Brush,
        placement: PathPlacement,
        is_anti_alias: bool,
    ) {
        let slot = self.lowering_slot;
        if !is_anti_alias
            && (clip == ClipState::Empty
                || (slot == 0 && !path_visible(path, kind, placement, clip)))
        {
            return;
        }
        #[cfg(not(incular_d3d11))]
        if !is_anti_alias
            && slot == 0
            && self.tiles.enabled
            && let (PathMeshKind::Fill(rule), Brush::Solid(color)) = (kind, brush)
            && let Some(batch) = self.tile_fill(path, rule, *color, placement, clip)
        {
            batches.push(batch);
            return;
        }
        if !is_anti_alias && let (PathMeshKind::Fill(_), Brush::Solid(color)) = (kind, brush) {
            let surface = [self.target_width as f32, self.target_height as f32];
            if let Some(instance) = crate::render_plan::hard_convex_path_instance(
                path, *color, placement, surface, clip,
            ) && self.append_convex_path(batches, clip, instance)
            {
                return;
            }
            #[cfg(not(incular_d3d11))]
            if color.alpha == 255
                && let Some((clip, bounds)) = path
                    .axis_aligned_oval_bounds()
                    .and_then(|oval| {
                        let bounds = placement.transform.try_transform_rect_bbox(oval)?;
                        let clip = self.push_hard_oval_clip(
                            clip,
                            oval,
                            placement.transform,
                            placement.scale,
                        )?;
                        Some((clip, bounds))
                    })
                    .or_else(|| {
                        self.push_hard_rounded_rect_fill_clip(
                            clip,
                            path.elliptical_rrect_clip()?,
                            placement.transform,
                            placement.scale,
                        )
                    })
            {
                // The binary curve scan supplies all coverage. A
                // padded color field supplies only source ink, as for a
                // clipped solid rectangle, without an offscreen mask.
                if clip != ClipState::Empty {
                    append_rectangle(
                        batches,
                        clip,
                        RectangleInstance {
                            rect: crate::compositor::uniform_outset(bounds, 1. / placement.scale),
                            color: *color,
                        },
                        placement.scale,
                    );
                }
                return;
            }
        }
        let key = mesh_key(path, kind, placement);
        if self.ensure_path_mesh(key, path) {
            self.push_mesh_path(batches, clip, path, key, brush, placement, is_anti_alias);
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "matches append_mesh_path with its resolved mesh key"
    )]
    pub(super) fn push_mesh_path(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        path: &Path,
        key: PathMeshKey,
        brush: &Brush,
        placement: PathPlacement,
        is_anti_alias: bool,
    ) {
        let slot = self.lowering_slot;
        let kind = key.kind;
        let gradient_id = self.ensure_gradient(brush);
        let surface = [self.target_width as f32, self.target_height as f32];
        let mut instance =
            paint_path_instance(path, brush, kind, placement, surface, is_anti_alias);
        if slot != 0 {
            let fill = match kind {
                PathMeshKind::Fill(rule) | PathMeshKind::DetailedFill(rule) => Some(rule),
                _ => None,
            };
            instance.slot = self.slots.bind(
                slot,
                placement.transform,
                slots::Guards {
                    fill,
                    pixel_phase: self.slots.affine(slot)
                        && (instance.options[0] == 5. || brush_has_repeated_offsets(brush)),
                },
            );
            // Mesh gradients recover local coordinates from the slot-adjusted
            // translation before sampling, even at hard stops and sweep seams.
            self.slots.note(
                slot,
                if instance.options[2] != 0.
                    || key.kind == PathMeshKind::VertexList
                    || (self.slots.affine(slot)
                        && matches!(
                            kind,
                            PathMeshKind::Stroke {
                                device_linear: Some(_),
                                ..
                            }
                        ))
                    || (self.slots.affine(slot)
                        && matches!(kind, PathMeshKind::Stroke { .. })
                        && path
                            .bez_path()
                            .elements()
                            .iter()
                            .filter(|el| matches!(el, kurbo::PathEl::MoveTo(_)))
                            .take(2)
                            .count()
                            > 1)
                {
                    SlotReach::FIXED
                } else {
                    SlotReach::MOVES
                },
            );
        }
        let batch = DrawBatch::Path {
            clip,
            key,
            gradient: gradient_id,
            filter: None,
            more: Vec::new(),
            instance,
            bounds: BatchBounds::UNKNOWN,
        };
        self.push_path(batches, batch);
    }

    /// Pushes a path batch. A path whose paint has known bounds joins the
    /// last identical path among the batches before it when it may move
    /// ahead of the batches since ([`joined_batch`]): its instance joins
    /// that batch's, so rows that pair an icon with a background and a
    /// label draw their icons as one instanced draw from one batch, and
    /// later draws may move past it in turn.
    fn push_path(&self, batches: &mut Vec<DrawBatch>, mut batch: DrawBatch) {
        let DrawBatch::Path {
            clip,
            key,
            gradient,
            filter: None,
            instance,
            bounds,
            ..
        } = &mut batch
        else {
            batches.push(batch);
            return;
        };
        let Some(device) = self.path_paint_bounds(*key, instance) else {
            batches.push(batch);
            return;
        };
        *bounds = BatchBounds::new(device, instance.slot);
        let convex = instance.options[2] != 0.;
        let joined = joined_batch(batches, device, PATH_FRINGE, instance.slot, |previous| {
            matches!(
                previous,
                DrawBatch::Path {
                    clip: previous_clip,
                    key: previous_key,
                    gradient: previous_gradient,
                    filter: None,
                    instance: previous,
                    ..
                } if previous_clip == clip
                    && previous_key == key
                    && previous_gradient == gradient
                    // Convex scans and meshes never share a draw.
                    && (previous.options[2] != 0.) == convex
            )
        });
        let Some(index) = joined else {
            batches.push(batch);
            return;
        };
        let DrawBatch::Path {
            more,
            bounds: joined_bounds,
            ..
        } = &mut batches[index]
        else {
            unreachable!("joined_batch returns a batch `joins` accepted");
        };
        if more.capacity() == 0 {
            *more = crate::batch_vecs::paths();
        }
        more.push(*instance);
        joined_bounds.extend(bounds);
    }

    /// Device bounds of `instance`'s paint, for the paths whose paint stays
    /// within [`PATH_FRINGE`] of them. A convex scan keeps its antialiased
    /// edge inside its cover quad. A mesh qualifies only as a plain fill or
    /// stroke under a similarity (rotation and uniform scale): the vertex
    /// stage moves each outline vertex half its miter divided by the scale,
    /// so the antialiasing fringe reaches at most two device pixels past
    /// the mesh at any angle, as it does unrotated. A skew or non-uniform
    /// scale stretches the fringe in one direction, so those get no bounds.
    pub(super) fn path_paint_bounds(
        &self,
        key: PathMeshKey,
        instance: &GpuPathInstance,
    ) -> Option<[f32; 4]> {
        let convex = instance.options[2] != 0.;
        if key.kind == PathMeshKind::VertexList || !(convex || plain_mesh(instance)) {
            return None;
        }
        let mesh = self.gpu_path_cache.get(&key)?;
        let bounds = quad_bounds(mesh.bounds, instance.affine, &instance.translation);
        (!bounds.iter().any(|edge| edge.is_nan())).then_some(bounds)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "path lowering shares the frame's placement and batch state"
    )]
    pub(super) fn append_filtered_path(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        path: &Path,
        kind: PathMeshKind,
        brush: &Brush,
        placement: PathPlacement,
        filter: ColorFilter,
        coverage_blend: incular_painting::PathCoverageBlend,
        is_anti_alias: bool,
    ) {
        if clip == ClipState::Empty || !path_visible(path, kind, placement, clip) {
            return;
        }
        let kind = match kind {
            PathMeshKind::Fill(rule) => crate::render_plan::fill_mesh_kind(rule, placement),
            _ => crate::render_plan::stroke_fringe_for_placement(path, kind, placement),
        };
        let key = PathMeshKey {
            path: path.id(),
            kind,
        };
        if !self.ensure_path_mesh(key, path) {
            return;
        }
        let gradient = self.ensure_gradient(brush);
        let make_binding = |params| {
            let texture = if let Some(gradient) = gradient {
                let key = GradientResourceKey {
                    gradient,
                    format: self.window_gpu.config.format,
                };
                &self.gradient_cache.get(&key)?.resource.resource._texture
            } else {
                &self.solid_gradient._texture
            };
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            Some(self.source_filter_bind_group(&view, &self.gradient_sampler, params))
        };
        let ([stage, mode], color) = filter.stage().encoded();
        let mask = match coverage_blend {
            incular_painting::PathCoverageBlend::DestinationIn => 1,
            incular_painting::PathCoverageBlend::Clear => 2,
            incular_painting::PathCoverageBlend::DestinationOver
            | incular_painting::PathCoverageBlend::SourceAtop
            | incular_painting::PathCoverageBlend::Xor
            | incular_painting::PathCoverageBlend::Plus
            | incular_painting::PathCoverageBlend::Screen => 3,
            incular_painting::PathCoverageBlend::Source => 5,
            incular_painting::PathCoverageBlend::SourceIn
            | incular_painting::PathCoverageBlend::SourceOut => 6,
            incular_painting::PathCoverageBlend::DestinationAtop => 8,
            incular_painting::PathCoverageBlend::Modulate => 9,
            _ => 0,
        };
        let params = GpuColorMatrixParams {
            matrix: filter.to_matrix(),
            stage: [stage, mode, 0, mask],
            color,
        };
        let source_filter = if let Some(DrawBatch::Path {
            gradient: previous_gradient,
            filter: Some(previous_filter),
            ..
        }) = batches.last()
            && *previous_gradient == gradient
            && !previous_filter.alpha_only
            && previous_filter.params == params
            && previous_filter.coverage_blend == coverage_blend
        {
            previous_filter.clone()
        } else {
            let Some(binding) = make_binding(params) else {
                return;
            };
            std::sync::Arc::new(SourcePaintFilter {
                params,
                binding,
                coverage_blend,
                alpha_only: false,
            })
        };
        let surface = [self.target_width as f32, self.target_height as f32];
        let instance = paint_path_instance(path, brush, kind, placement, surface, is_anti_alias);
        use incular_painting::PathCoverageBlend as Blend;
        let extra_filter = |params, coverage_blend, alpha_only| {
            Some(std::sync::Arc::new(SourcePaintFilter {
                binding: make_binding(params)?,
                params,
                coverage_blend,
                alpha_only,
            }))
        };
        let mut append = |filter| {
            batches.push(DrawBatch::Path {
                clip,
                key,
                gradient,
                filter: Some(filter),
                more: Vec::new(),
                instance,
                bounds: BatchBounds::UNKNOWN,
            });
        };
        let mask = GpuColorMatrixParams {
            matrix: ColorFilter::identity().to_matrix(),
            stage: [0, 0, 0, 4],
            color: [0.; 4],
        };
        match coverage_blend {
            Blend::Source => {
                // D' = D(1 - coverage), then add S * coverage. Both
                // draws share one cached mesh, placement, and clip.
                let Some(erase) = extra_filter(mask, Blend::Clear, false) else {
                    return;
                };
                append(erase);
                append(source_filter);
            }
            Blend::SourceIn => {
                // RGB must read the original destination alpha; update
                // alpha separately without touching the RGB already written.
                let mut alpha = params;
                alpha.stage[3] = 7;
                let Some(retain) = extra_filter(alpha, Blend::SourceIn, true) else {
                    return;
                };
                append(source_filter);
                append(retain);
            }
            Blend::SourceOut => {
                // RGB first, for the same reason. The alpha to leave,
                // coverage * As * (1 - Ad) + (1 - coverage) * Ad, takes two
                // blends: the first gives the ratio of its parts at Ad = 0
                // and Ad = 1, the second, as for SrcIn, scales it.
                let (mut ratio, mut alpha) = (params, params);
                ratio.stage[3] = 10;
                alpha.stage[3] = 7;
                let (Some(ratio), Some(retain)) = (
                    extra_filter(ratio, Blend::SourceOut, true),
                    extra_filter(alpha, Blend::SourceIn, true),
                ) else {
                    return;
                };
                append(source_filter);
                append(ratio);
                append(retain);
            }
            Blend::DestinationAtop => {
                // Keep the original destination alpha available to RGB,
                // then interpolate alpha between destination and source.
                let mut alpha = params;
                alpha.stage[3] = 5;
                let (Some(erase), Some(add)) = (
                    extra_filter(mask, Blend::Clear, true),
                    extra_filter(alpha, Blend::Source, true),
                ) else {
                    return;
                };
                append(source_filter);
                append(erase);
                append(add);
            }
            _ => append(source_filter),
        }
    }

    pub(super) fn append_convex_path(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        instance: GpuPathInstance,
    ) -> bool {
        self.append_convex_paths(batches, clip, [instance])
    }

    fn append_convex_paths(
        &mut self,
        batches: &mut Vec<DrawBatch>,
        clip: ClipState,
        instances: impl IntoIterator<Item = GpuPathInstance>,
    ) -> bool {
        let unit = self.shape_path(false, Size::new(1., 1.));
        let key = PathMeshKey {
            path: unit.id(),
            kind: PathMeshKind::HardEdgeRect,
        };
        if !self.ensure_path_mesh(key, &unit) {
            return false;
        }
        for instance in instances {
            let batch = DrawBatch::Path {
                clip,
                key,
                gradient: None,
                more: Vec::new(),
                instance,
                filter: None,
                bounds: BatchBounds::UNKNOWN,
            };
            self.push_path(batches, batch);
        }
        true
    }

    /// The retained path of a rectangle or oval of `size` at the origin.
    pub(super) fn shape_path(&mut self, oval: bool, size: Size) -> std::sync::Arc<Path> {
        let frame = self.mesh_arena.epoch;
        let entry = self
            .shape_paths
            .entry(ShapePathKey {
                oval,
                width: size.width.to_bits(),
                height: size.height.to_bits(),
            })
            .or_insert_with(|| {
                let rect = Rect::from_origin_size(Offset::ZERO, size);
                RetainedShapePath {
                    path: std::sync::Arc::new(if oval {
                        oval_path(rect)
                    } else {
                        rect_path(rect)
                    }),
                    last_used_frame: frame,
                }
            });
        entry.last_used_frame = frame;
        entry.path.clone()
    }
    pub(super) fn ensure_path_mesh(&mut self, key: PathMeshKey, path: &Path) -> bool {
        self.ensure_mesh_with(key, path, || build_mesh(key.kind, path))
    }

    pub(super) fn ensure_mesh_with(
        &mut self,
        key: PathMeshKey,
        path: &Path,
        build: impl FnOnce() -> Option<PreparedMesh>,
    ) -> bool {
        self.counters.path_tessellation_requests += 1;
        if let Some(gpu) = self.gpu_path_cache.get_mut(&key) {
            gpu.last_used_frame = self.mesh_arena.epoch;
            self.counters.path_tessellation_cache_hits += 1;
            self.counters.path_gpu_cache_hits += 1;
            return true;
        }
        self.counters.path_tessellation_cache_misses += 1;
        match key.kind {
            PathMeshKind::Fill(_) | PathMeshKind::DetailedFill(_) => {
                self.counters.path_fill_tessellations += 1
            }
            PathMeshKind::Stroke { .. } => self.counters.path_stroke_tessellations += 1,
            _ => {}
        }
        let Some(PreparedMesh { mesh, upload }) = build() else {
            return false;
        };
        self.counters.path_cpu_vertices += mesh.vertices.len() as u64;
        self.counters.path_cpu_indices += mesh.indices.len() as u64;
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            return false;
        }
        let upload = upload.unwrap_or_else(|| MeshUpload::new(&mesh));
        // A request beyond the device limit gets no entry.
        let Some(mut gpu) = self.mesh_arena.upload(
            &self.device,
            &self.queue,
            &mut self.uploads,
            super::mesh_arena::MeshVertices::Path(&upload.vertices),
            &mesh.indices,
            upload.bounds,
        ) else {
            return false;
        };
        gpu.path = Some(path.clone());
        self.gpu_path_cache.insert(key, gpu);
        self.counters.path_gpu_cache_misses += 1;
        self.counters.path_gpu_uploads += 1;
        true
    }
    /// The Canvas has already validated and assembled these triangles. Use
    /// the normal retained GPU path buffers without allocating a second CPU
    /// geometry copy or running a tessellator.
    pub(super) fn ensure_vertex_mesh(
        &mut self,
        key: PathMeshKey,
        geometry: &incular_painting::Vertices,
    ) -> bool {
        let triangles = geometry.triangle_indices();
        let triangle_count = triangles.len() / 3;
        let buffer_limit = self.device.limits().max_buffer_size;
        if triangle_count as u64 * 4 * std::mem::size_of::<crate::pipelines::GpuVertexMesh>() as u64
            > buffer_limit
            || triangle_count as u64 * 6 * std::mem::size_of::<u32>() as u64 > buffer_limit
            || triangle_count > (u32::MAX / 6) as usize
        {
            return false;
        }
        if let Some(mesh) = self.gpu_path_cache.get_mut(&key) {
            mesh.last_used_frame = self.mesh_arena.epoch;
            self.counters.path_gpu_cache_hits += 1;
            return true;
        }
        // Each retained quad carries its original triangle to the vertex
        // stage. The fragment shader applies the hard fixed-point span.
        let mut packed = Vec::with_capacity(triangle_count * 4);
        let mut raster_indices = Vec::<u32>::with_capacity(triangle_count * 6);
        for triangle in triangles.as_chunks::<3>().0 {
            let a = geometry.positions()[triangle[0] as usize];
            let b = geometry.positions()[triangle[1] as usize];
            let c = geometry.positions()[triangle[2] as usize];
            let base = packed.len() as u32;
            let colors = geometry.colors().map_or([0; 3], |colors| {
                [triangle[0], triangle[1], triangle[2]].map(|i| {
                    let c = colors[i as usize];
                    u32::from_le_bytes([c.red, c.green, c.blue, c.alpha])
                })
            });
            let texture = geometry
                .texture_coordinates()
                .unwrap_or(geometry.positions());
            let texture = [triangle[0], triangle[1], triangle[2]].map(|i| {
                let p = texture[i as usize];
                [p.x, p.y]
            });
            for corner in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                packed.push(crate::pipelines::GpuVertexMesh {
                    corner,
                    points: [[a.x, a.y], [b.x, b.y], [c.x, c.y]],
                    colors,
                    texture,
                });
            }
            raster_indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let Some(gpu) = self.mesh_arena.upload(
            &self.device,
            &self.queue,
            &mut self.uploads,
            super::mesh_arena::MeshVertices::Canvas(&packed),
            &raster_indices,
            mesh_bounds(
                &packed
                    .iter()
                    .flat_map(|vertex| vertex.points)
                    .collect::<Vec<_>>(),
            ),
        ) else {
            return false;
        };
        self.gpu_path_cache.insert(key, gpu);
        self.counters.path_gpu_cache_misses += 1;
        self.counters.path_gpu_uploads += 1;
        true
    }

    /// Makes the paint lookup retained independently from all geometry.
    /// The local key spans the stops identity and this window's surface
    /// format, matching the shared key exactly; a surface reconfiguration
    /// therefore retires old-format entries as stale instead of reusing
    /// them.
    pub(super) fn ensure_gradient(&mut self, brush: &Brush) -> Option<GradientId> {
        let id = gradient_id(brush)?;
        let key = GradientResourceKey {
            gradient: id,
            format: self.window_gpu.config.format,
        };
        self.counters.gradient_instances += 1;
        match brush {
            Brush::LinearGradient(_) => self.counters.linear_gradient_instances += 1,
            Brush::RadialGradient(_) => self.counters.radial_gradient_instances += 1,
            Brush::SweepGradient(_) => self.counters.radial_gradient_instances += 1,
            Brush::Solid(_) => {}
        }
        if self.gradient_cache.contains(&key) {
            self.gradient_cache.record_use(key, self.counters.frames);
            self.counters.gradient_cache_hits += 1;
            return Some(id);
        }
        let stops = match brush {
            Brush::LinearGradient(g) => &g.stops,
            Brush::RadialGradient(g) => &g.stops,
            Brush::SweepGradient(g) => &g.stops,
            Brush::Solid(_) => unreachable!("solid has no gradient id"),
        };
        // Both texture encodings preserve straight encoded-sRGB and alpha.
        let upload = gradient_texture_upload(stops, self.device.limits().max_texture_dimension_2d);
        let acquisition = self.shared.gradient_resource(
            id,
            self.window_gpu.config.format,
            &upload,
            &self.gradient_bind_group_layout,
            &self.gradient_sampler,
        );
        let admitted = acquisition.admitted();
        let uploaded = acquisition.uploaded;
        if admitted {
            debug_assert!(
                self.shared.gradient_textures_contains(&key),
                "window gradient cache must reference a retained shared entry"
            );
        }
        // The shared `Arc` moves into local retention unchanged — never a
        // re-wrapped inner handle — so liveness checks observe renderer
        // ownership (see `into_local_parts`).
        let (resource, retention) = acquisition.into_local_parts();
        self.gradient_cache
            .insert(key, resource, retention, self.counters.frames);
        self.counters.gradient_cache_misses += 1;
        if uploaded {
            self.counters.gradient_resource_creations += 1;
            self.counters.gradient_resource_uploads += 1;
        }
        Some(id)
    }
    pub(super) fn gradient_bind_group(&self, id: Option<GradientId>) -> &wgpu::BindGroup {
        id.and_then(|id| {
            self.gradient_cache
                .get(&GradientResourceKey {
                    gradient: id,
                    format: self.window_gpu.config.format,
                })
                .map(|entry| &entry.resource.resource.bind_group)
        })
        .unwrap_or(&self.solid_gradient.bind_group)
    }
    pub(super) fn ensure_gpu_image(&mut self, image: &ImageHandle) -> Result<(), RendererError> {
        let id = image.id();
        if let Some(entry) = self.image_cache.get(&id) {
            let gpu = &entry.resource;
            debug_assert_eq!(gpu.resource.width, image.decoded().width());
            debug_assert_eq!(gpu.resource.height, image.decoded().height());
            self.image_cache.record_use(id, self.counters.frames);
            self.counters.image_cache_hits += 1;
            return Ok(());
        }
        let acquisition = self.shared.image_resource(image)?;
        // Only admitted textures carry a context-wide identity: bypassed
        // (oversized-for-budget) uploads hold a fresh per-upload identity
        // with no registry entry, so the identity check below covers
        // admitted acquisitions only.
        if acquisition.admitted() {
            debug_assert_eq!(
                self.shared.image_resource_identity(id),
                Some(acquisition.resource.identity),
                "window image cache must reference the context-wide texture identity"
            );
        }
        let uploaded = acquisition.uploaded;
        let (resource, retention) = acquisition.into_local_parts();
        self.image_cache.insert(
            id,
            GpuImage {
                resource,
                mips: None,
                bind_groups: FastHashMap::default(),
            },
            retention,
            self.counters.frames,
        );
        self.counters.image_cache_misses += 1;
        if uploaded {
            self.counters.image_texture_creations += 1;
            self.counters.image_texture_uploads += 1;
        }
        Ok(())
    }
    /// Flushes this frame's texture use into the shared owner in one batch
    /// and drops locally stale entries, for images and gradients together
    /// under a single shared lock. Runs once per frame after submit, so
    /// per-draw references cost no shared lock: use is recorded locally
    /// during encoding and reported here, deduplicated by id. Stale entries
    /// (shared-evicted, or superseded by a re-upload under a new
    /// generation) are dropped with their bind groups; submitted work stays
    /// valid through the wgpu lifetime contract, and the next use
    /// re-resolves to the current shared generation.
    pub(super) fn sync_shared_textures(&mut self) {
        let mut shared = self
            .shared
            .inner
            .resources
            .lock()
            .expect("shared resource lock");
        // Textures of images nothing can draw any more go first, so the sync
        // below drops their local bindings in the same pass.
        shared.release_dropped_images();
        shared.end_texture_frame();
        let (_, pruned) = self
            .image_cache
            .sync_with_shared(&mut shared.image_textures);
        // No descriptor may outlive its locally resolved generation.
        if !pruned.is_empty() {
            self.image_tables
                .retain(|key, _| key.still_live(&self.image_cache));
            self.slots.key = None;
        }
        self.gradient_cache
            .sync_with_shared(&mut shared.gradient_textures);
    }
    /// Releases locally retained textures the shared owner no longer
    /// retains, with their bind groups, for images, gradients, and glyph
    /// atlas pages together. Safe on a renderer presenting no frames:
    /// staleness is pure generation comparison, and anything still
    /// referenced by submitted work stays valid through the wgpu lifetime
    /// contract.
    ///
    /// Reclamation events and executors: the per-frame sync above covers
    /// active renderers; the unconfigured early-return path in `frame.rs`
    /// covers renderers still driven while presenting nothing; otherwise
    /// the window owner calls this during idle maintenance (event-loop idle
    /// work, memory-pressure handling, pre-resume) or simply drops the
    /// renderer, which releases everything. No background reaper keeps idle
    /// renderers alive, and shared eviction never reaches into a renderer
    /// it does not own — all mutation here runs on the owning thread under
    /// one shared lock, the same order the frame path uses.
    pub fn reclaim_stale_textures(&mut self) -> usize {
        let shared = self
            .shared
            .inner
            .resources
            .lock()
            .expect("shared resource lock");
        let removed = self.image_cache.reclaim_stale(&shared.image_textures).len();
        if removed > 0 {
            self.image_tables
                .retain(|key, _| key.still_live(&self.image_cache));
            self.slots.key = None;
        }
        removed
            + self
                .gradient_cache
                .reclaim_stale(&shared.gradient_textures)
                .len()
            + self
                .atlas_pages
                .reclaim(&|page| shared.glyph_atlas.page_generation(page))
    }

    pub(super) fn evict_unused_images(&mut self) {
        let dropped = self
            .image_cache
            .evict_unused(self.counters.frames, IMAGE_CACHE_MAX_UNUSED_FRAMES);
        if dropped > 0 {
            self.image_tables
                .retain(|key, _| key.still_live(&self.image_cache));
            self.slots.key = None;
        }
        self.counters.image_texture_evictions += dropped as u64;
    }

    /// Sets the device-shared glyph page budget and retires unprotected
    /// excess immediately. Current frame pages remain protected until submit;
    /// pending excess is retired when that protection is released. Idle
    /// windows release their stale bindings through host maintenance.
    pub fn set_glyph_page_budget(&mut self, max_pages: usize) {
        self.shared
            .set_glyph_page_budget(max_pages, &self.frame_pinned_glyph_pages);
    }
    pub(super) fn evict_unused_path_meshes(&mut self) {
        self.mesh_arena.epoch = self.mesh_arena.epoch.saturating_add(1);
        if self.mesh_arena.epoch > PATH_CACHE_MAX_UNUSED_FRAMES {
            self.trim_path_meshes(PATH_CACHE_MAX_UNUSED_FRAMES);
        }
    }

    pub(super) fn trim_path_meshes(&mut self, age: u64) {
        // All encoded readers must have reached queue.submit (D3D11:
        // ExecuteCommandList) before a later write can reuse their bytes.
        // Queue ordering then protects in-flight readers without a GPU wait.
        if !self.commands.fully_submitted() {
            return;
        }
        let frame = self.mesh_arena.epoch;
        let before = self.gpu_path_cache.len();
        self.gpu_path_cache.retain(|_, mesh| {
            let keep = frame.saturating_sub(mesh.last_used_frame) <= age;
            if !keep {
                self.mesh_arena.release(mesh);
            }
            keep
        });
        self.shape_paths
            .retain(|_, shape| frame.saturating_sub(shape.last_used_frame) <= age);
        let removed = before - self.gpu_path_cache.len();
        self.counters.path_gpu_evictions += removed as u64;
        // A run of headless captures can outlive a retained window scene.
        // Do not replay any cached draw whose mesh was just evicted.
        if removed > 0 && self.slots.key.is_some() && self.slots.batches.iter().any(|batch| {
            matches!(batch, DrawBatch::Path { key, .. } | DrawBatch::StencilPath { key, .. } if !self.gpu_path_cache.contains_key(key))
        }) {
            self.slots.key = None;
        }
    }
    pub(super) fn evict_unused_gradients(&mut self) {
        let dropped = self
            .gradient_cache
            .evict_unused(self.counters.frames, GRADIENT_CACHE_MAX_UNUSED_FRAMES);
        self.counters.gradient_resource_evictions += dropped as u64;
    }
    pub(super) fn release_opacity_sources(&mut self, layers: &[incular_painting::LayerId]) {
        for layer in layers {
            if let Some(entry) = self.offscreen_cache.remove(layer) {
                self.counters.offscreen_cached_bytes = self
                    .counters
                    .offscreen_cached_bytes
                    .saturating_sub(entry.bytes);
                // Remove this layer's pixels and binding immediately. The
                // underlying allocation can still be reused by the pool.
                self.offscreen_target_pool.recycle(entry.target);
                self.counters.offscreen_texture_evictions += 1;
            }
        }
    }

    pub(super) fn evict_offscreen_cache(&mut self) {
        let frame = self.counters.frames;
        let (sources, effects) = (&self.offscreen_cache, &self.effect_cache);
        if self.offscreen_budget.settle(frame, |layer| {
            sources.contains_key(&layer) || effects.contains_key(&layer)
        }) {
            self.counters.offscreen_budget_growths += 1;
        }
        self.counters.offscreen_cache_budget_bytes = self.offscreen_budget.bytes();
        self.trim_layers(self.offscreen_budget.bytes());
    }

    /// Evicts layers nothing drew lately, and then the least recently drawn
    /// ones until `bytes` are left.
    pub(super) fn trim_layers(&mut self, bytes: usize) {
        let frame = self.counters.frames;
        let is_stale = |used: u64| frame.saturating_sub(used) > OFFSCREEN_CACHE_MAX_UNUSED_FRAMES;
        // The bool names the cache an entry is in.
        let entries = self
            .offscreen_cache
            .iter()
            .map(|(layer, entry)| (entry.last_used_frame, true, *layer))
            .chain(
                self.effect_cache
                    .iter()
                    .map(|(layer, entry)| (entry.last_used_frame, false, *layer)),
            );
        if self.counters.offscreen_cached_bytes <= bytes
            && !entries.clone().any(|(used, ..)| is_stale(used))
        {
            return;
        }
        // One sorted list instead of a search through both caches for every
        // evicted layer.
        let mut oldest: Vec<_> = entries.collect();
        oldest.sort_unstable_by_key(|(used, is_source, _)| (*used, !is_source));
        for (last_used, is_source, layer) in oldest {
            let stale = is_stale(last_used);
            if self.counters.offscreen_cached_bytes <= bytes && !stale {
                break;
            }
            if !stale {
                self.offscreen_budget.note_budget_eviction(layer, frame);
            }
            if is_source {
                let Some(entry) = self.offscreen_cache.remove(&layer) else {
                    continue;
                };
                self.counters.offscreen_cached_bytes = self
                    .counters
                    .offscreen_cached_bytes
                    .saturating_sub(entry.bytes);
                self.offscreen_target_pool.recycle(entry.target);
            } else {
                let Some(entry) = self.effect_cache.remove(&layer) else {
                    continue;
                };
                self.remove_effect_cache_bytes(entry.bytes);
                self.offscreen_target_pool.recycle(entry.target);
            }
            self.counters.offscreen_texture_evictions += 1;
            self.counters.effect_texture_evictions += u64::from(!is_source);
        }
    }
    pub(super) fn prepare_image_bind_groups(&mut self, batches: BatchSpan<'_>) {
        for batch in batches.iter() {
            if let DrawBatch::Images {
                table: None,
                image,
                sampling,
                binding: ImageBinding::Cached,
                ..
            } = batch
            {
                let already_bound = self
                    .image_cache
                    .get(image)
                    .is_some_and(|entry| entry.resource.bind_groups.contains_key(sampling));
                if already_bound {
                    continue;
                }
                let Some(view) = self.image_cache.get(image).and_then(|entry| {
                    if *sampling == ImageSampling::LinearMipmap {
                        entry.resource.mips.as_ref().map(|mips| &mips.view)
                    } else {
                        Some(&entry.resource.resource.view)
                    }
                }) else {
                    continue;
                };
                let Some(sampler) = self.image_samplers.get(sampling) else {
                    continue;
                };
                let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("incular retained image bind group"),
                    layout: &self.image_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                    ],
                });
                if let Some(resource) = self.image_cache.resource_mut(image) {
                    resource.bind_groups.insert(*sampling, bind_group);
                }
            }
        }
    }
    pub(super) fn filtered_image_bind_group(
        &self,
        image: ImageId,
        sampling: ImageSampling,
        params: GpuImageColorParams,
    ) -> Option<wgpu::BindGroup> {
        let image = &self.image_cache.get(&image)?.resource;
        let view = if sampling == ImageSampling::LinearMipmap {
            &image.mips.as_ref()?.view
        } else {
            &image.resource.view
        };
        let sampler = self.image_samplers.get(&sampling)?;
        Some(self.source_filter_bind_group_bytes(view, sampler, bytemuck::bytes_of(&params)))
    }

    pub(super) fn source_filter_bind_group(
        &self,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        params: GpuColorMatrixParams,
    ) -> wgpu::BindGroup {
        self.source_filter_bind_group_bytes(view, sampler, bytemuck::bytes_of(&params))
    }

    pub(super) fn source_filter_bind_group_bytes(
        &self,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        params: &[u8],
    ) -> wgpu::BindGroup {
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("incular source paint filter parameters"),
                contents: params,
                usage: wgpu::BufferUsages::UNIFORM,
            });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("incular source paint filter"),
            layout: &self.color_matrix_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        })
    }

    pub(super) fn image_bind_group(
        &self,
        image: ImageId,
        sampling: ImageSampling,
    ) -> Option<&wgpu::BindGroup> {
        self.image_cache
            .get(&image)?
            .resource
            .bind_groups
            .get(&sampling)
    }
    pub(super) fn ensure_atlas_page(&mut self, page: u16, generation: u64) {
        // A generation mismatch replaces the slot: the shared page was
        // evicted and reused for different content since this binding was
        // built. Replacement is safe here because callers only ensure
        // freshly resolved generations, and frame-pinned pages can never be
        // selected for eviction mid-frame — so no already-emitted batch of
        // this frame can reference the replaced texture.
        let missing_or_stale = self.atlas_pages.generation(page) != Some(generation);
        if missing_or_stale {
            let texture = self.shared.shared_glyph_texture(page, generation);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("incular glyph atlas bind group"),
                layout: &self.atlas_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.atlas_sampler),
                    },
                ],
            });
            self.atlas_pages.ensure(page, generation, || GpuAtlasPage {
                _texture: texture,
                bind_group,
            });
            self.counters.atlas_texture_recreations += 1;
        }
    }
}

impl crate::ReclaimStaleTextures for WgpuRenderer {
    fn reclaim_stale_textures(&mut self) -> usize {
        WgpuRenderer::reclaim_stale_textures(self)
    }
}

/// `[x, y, width, height]` of `vertices`; NaN when there are none or any is
/// not finite, so overlap tests treat the mesh as covering everything.
fn mesh_bounds(vertices: &[[f32; 2]]) -> [f32; 4] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for &[x, y] in vertices {
        if !x.is_finite() || !y.is_finite() {
            return [f32::NAN; 4];
        }
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x),
            bounds[3].max(y),
        ];
    }
    if bounds[0] > bounds[2] {
        return [f32::NAN; 4];
    }
    [
        bounds[0],
        bounds[1],
        bounds[2] - bounds[0],
        bounds[3] - bounds[1],
    ]
}

pub(super) fn mesh_key(path: &Path, kind: PathMeshKind, placement: PathPlacement) -> PathMeshKey {
    let kind = match kind {
        PathMeshKind::Fill(rule) => crate::render_plan::fill_mesh_kind(rule, placement),
        _ => crate::render_plan::stroke_fringe_for_placement(path, kind, placement),
    };
    PathMeshKey {
        path: path.id(),
        kind,
    }
}

/// Interleave vertices and reduce bounds alongside tessellation. This is
/// transient staging, never part of the retained CPU mesh or GPU arena.
struct MeshUpload {
    vertices: Vec<[f32; 5]>,
    bounds: [f32; 4],
}

impl MeshUpload {
    fn new(mesh: &PathMesh) -> Self {
        Self {
            vertices: mesh.gpu_vertices(),
            bounds: mesh_bounds(&mesh.vertices),
        }
    }
}

pub(super) struct PreparedMesh {
    mesh: PathMesh,
    upload: Option<MeshUpload>,
}

pub(super) fn build_mesh(kind: PathMeshKind, path: &Path) -> Option<PreparedMesh> {
    let mesh = tessellate(kind, path)?;
    // Limit lookahead staging to 80 KiB per job. Exceptional meshes
    // are interleaved one at a time when the owner uploads them.
    let upload = (mesh.vertices.len() <= 4096).then(|| MeshUpload::new(&mesh));
    Some(PreparedMesh { mesh, upload })
}

fn tessellate(kind: PathMeshKind, path: &Path) -> Option<PathMesh> {
    match kind {
        PathMeshKind::Fill(rule) => tessellate_path(path, rule, None),
        PathMeshKind::DetailedFill(rule) => crate::geometry::tessellate_detailed_fill(path, rule),
        PathMeshKind::HardEdgeRect => path.tight_bounds().map(PathMesh::hard_edge_rect),
        PathMeshKind::VertexList => None,
        PathMeshKind::Stroke {
            width,
            cap,
            join,
            miter_limit,
            device_linear,
            extend_concave_fringe,
        } => {
            let stroke = Stroke {
                width: f32::from_bits(width),
                cap,
                join,
                miter_limit: f32::from_bits(miter_limit),
            };
            if let Some(matrix) = device_linear {
                crate::geometry::tessellate_hairline(path, stroke, hairline_transform(matrix))
            } else {
                crate::geometry::tessellate_path_with_fringe(
                    path,
                    FillRule::NonZero,
                    Some(stroke),
                    extend_concave_fringe,
                )
            }
        }
    }
}
