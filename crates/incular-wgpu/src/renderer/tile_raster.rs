//! Experimental binary vector coverage. Bin vertical edges, not triangles.
//! For a ray from -infinity to a pixel center, crossings in previous tiles
//! are constant across a row. Send that winding once; the GPU resolves only
//! the edges in its own tile. A nearest-sampled mask restores the original
//! solid color at its exact position in painter order.

use super::*;
use std::collections::VecDeque;

#[path = "tile_spans.rs"]
mod tile_spans;

const TILE: u32 = 8;
const MAX_PIXELS: u64 = 256 * 1024;
const MAX_REFS: usize = 64 * 1024;
const MAX_MASKS: usize = 16;
const MAX_BYTES: u64 = 4 << 20;

#[derive(PartialEq)]
struct Key {
    path: PathId,
    rule: FillRule,
    affine: [f32; 4],
    translation: [f32; 4],
    scissor: [u32; 4],
}

struct Bins {
    rect: [u32; 4],
    grid: [u32; 2],
    words: Vec<i32>,
}

impl Key {
    fn pixel(&self, p: kurbo::Point) -> Option<[i32; 2]> {
        let [a, b, c, d] = self.affine;
        let [tx, ty, ..] = self.translation;
        // Match the f32 mesh inputs, and require an exact integral result
        // even before rounding the products. No FMA-dependent half ties.
        let x = f64::from(p.x as f32);
        let y = f64::from(p.y as f32);
        let px = f64::from(a) * x + f64::from(c) * y + f64::from(tx);
        let py = f64::from(b) * x + f64::from(d) * y + f64::from(ty);
        ([px, py, x, y]
            .iter()
            .all(|v| v.abs() <= 32768. && v.fract() == 0.))
        .then_some([px as i32, py as i32])
    }

    fn edges(&self, path: &Path) -> Option<([i32; 4], Vec<tile_spans::Edge>)> {
        let mut edges = Vec::new();
        let mut left = i32::MAX;
        let mut right = i32::MIN;
        let mut top = i32::MAX;
        let mut bottom = i32::MIN;
        let mut edge = |[x, y]: [i32; 2], [end, to]: [i32; 2]| {
            if x != end {
                return (y == to).then_some(());
            }
            if y != to {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y.min(to));
                bottom = bottom.max(y.max(to));
                edges.push((x, y, to));
            }
            Some(())
        };
        // Fill implicitly closes every contour, including the last open one.
        let mut start = None;
        let mut prev = None;
        for &el in path.bez_path().elements() {
            match el {
                PathEl::MoveTo(p) => {
                    if let Some(s) = start {
                        edge(prev?, s)?;
                    }
                    start = Some(self.pixel(p)?);
                    prev = start;
                }
                PathEl::LineTo(p) => {
                    let next = self.pixel(p)?;
                    edge(prev?, next)?;
                    prev = Some(next);
                }
                PathEl::ClosePath => {
                    edge(prev?, start?)?;
                    prev = start;
                }
                _ => return None,
            }
        }
        edge(prev?, start?)?;
        let [x, y, w, h] = self.scissor;
        left = left.max(x as i32);
        right = right.min((x + w) as i32);
        top = top.max(y as i32);
        bottom = bottom.min((y + h) as i32);
        if left >= right || top >= bottom || edges.len() < 16 {
            return None;
        }
        Some(([left, top, right, bottom], edges))
    }

    fn bins(&self, rect: [i32; 4], edges: Vec<tile_spans::Edge>) -> Option<Bins> {
        let [left, top, right, bottom] = rect;
        let width = (right - left) as u32;
        let height = (bottom - top) as u32;
        let cols = width.div_ceil(TILE);
        let rows = height.div_ceil(TILE);
        let tiles = cols * rows;
        // Avoid large sparse masks for cheap outlines. Account for padding
        // too: a tall one-pixel strip still occupies one group per eight rows.
        if u64::from(tiles) * 64 > MAX_PIXELS.min(edges.len() as u64 * 256) {
            return None;
        }
        let mut refs = Vec::new();
        for (x, y, to) in edges {
            let lo = y.min(to).max(top);
            let hi = y.max(to).min(bottom);
            if x >= right || lo >= hi {
                continue;
            }
            // Fold every crossing left of the scissor onto x=0. Discarding
            // those edges would invert the first visible winding interval.
            let x = (x.max(left) - left) as u32;
            let low = (lo - top) as u32;
            let high = (hi - top) as u32;
            for row in low / TILE..high.div_ceil(TILE) {
                if refs.len() == MAX_REFS {
                    return None;
                }
                let from = low.saturating_sub(row * TILE);
                let until = (high - row * TILE).min(TILE);
                let packed = (x % TILE) | (from << 3) | (until << 6) | (u32::from(y > to) << 10);
                refs.push((row * cols + x / TILE, packed));
            }
        }
        refs.sort_unstable_by_key(|&(tile, _)| tile);
        // Absolute offsets followed by signed row carries. The total edge
        // count is bounded by the input element cap, well inside i32.
        let mut words = vec![0; 1 + 10 * tiles as usize];
        words[0] = match self.rule {
            FillRule::EvenOdd => 1,
            FillRule::NonZero => -1,
        };
        words.reserve(refs.len());
        let mut refs = refs.into_iter().peekable();
        for row in 0..rows {
            let mut winding = [0i32; 8];
            for col in 0..cols {
                let tile = row * cols + col;
                let header = 1 + tile as usize * 10;
                words[header] = words.len() as i32;
                words[header + 2..header + 10].copy_from_slice(&winding);
                while let Some((_, edge)) = refs.next_if(|&(id, _)| id == tile) {
                    words.push(edge as i32);
                    let from = ((edge >> 3) & 7) as usize;
                    let until = ((edge >> 6) & 15) as usize;
                    for v in &mut winding[from..until] {
                        *v += if edge & 1024 == 0 { 1 } else { -1 };
                    }
                }
                words[header + 1] = words.len() as i32;
                if words[header + 1] - words[header] > 256 {
                    return None;
                }
            }
        }
        Some(Bins {
            rect: [left as u32, top as u32, width, height],
            grid: [cols, rows],
            words,
        })
    }
}

#[derive(Default)]
pub(super) struct TileRaster {
    supported: Option<bool>,
    pub(super) enabled: bool,
    pipeline: Option<wgpu::ComputePipeline>,
    masks: VecDeque<(Key, Arc<TileMask>)>,
    pub(super) bytes: u64,
    // Even if nested render passes release their batches immediately, keep
    // a fixed per-lowering admission limit on new GPU allocations.
    epoch: u64,
    admissions: usize,
}

impl TileRaster {
    pub(super) fn new(device: &wgpu::Device, adapter: &wgpu::Adapter) -> Self {
        let mut tiles = Self::default();
        if std::env::var("INCULAR_EXPERIMENTAL_TILE_RASTER").as_deref() == Ok("1") {
            tiles.select(device, adapter, true);
        }
        tiles
    }

    pub(super) fn select(
        &mut self,
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
        enabled: bool,
    ) -> bool {
        let supported = *self.supported.get_or_insert_with(|| {
            let limits = device.limits();
            !cfg!(target_arch = "wasm32")
                && adapter
                    .get_downlevel_capabilities()
                    .flags
                    .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
                && limits.max_compute_workgroup_size_x >= 8
                && limits.max_compute_workgroup_size_y >= 8
                && limits.max_compute_invocations_per_workgroup >= 64
                && limits.max_storage_buffers_per_shader_stage >= 1
                && limits.max_storage_textures_per_shader_stage >= 1
                && adapter
                    .get_texture_format_features(wgpu::TextureFormat::Rgba8Unorm)
                    .allowed_usages
                    .contains(
                        wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                    )
        });
        self.enabled = enabled && supported;
        supported
    }
    pub(super) fn clear(&mut self) -> usize {
        self.masks.clear();
        std::mem::take(&mut self.bytes) as usize
    }
    pub(super) fn count(&self) -> u64 {
        self.masks.len() as u64
    }

    fn room(&mut self, bytes: u64) -> Option<()> {
        // Never evict an input referenced by an outstanding batch. Fall
        // back to the mesh instead of growing unbounded on a busy frame.
        while self.bytes + bytes > MAX_BYTES || self.masks.len() >= MAX_MASKS {
            let i = self
                .masks
                .iter()
                .position(|(_, m)| Arc::strong_count(m) == 1)?;
            let (_, m) = self.masks.remove(i)?;
            self.bytes -= u64::from(m.rect[2]) * u64::from(m.rect[3]) * 4;
        }
        Some(())
    }
}

impl WgpuRenderer {
    pub(super) fn tile_fill(
        &mut self,
        path: &Path,
        rule: FillRule,
        color: Color,
        placement: PathPlacement,
        clip: ClipState,
    ) -> Option<DrawBatch> {
        if color.alpha != 255
            || clip.soft_index() != 0
            || !(32..=8192).contains(&path.bez_path().elements().len())
            || !path.is_rectilinear_fill()
        {
            return None;
        }
        let (affine, translation) = physical_affine(placement.transform, placement.scale);
        let [a, b, c, d] = affine;
        if !(b == 0. && c == 0. && a != 0. && d != 0. || a == 0. && d == 0. && b != 0. && c != 0.)
            || !affine.iter().chain(&translation).all(|v| v.abs() <= 32768.)
        {
            return None;
        }
        let key = Key {
            path: path.id(),
            rule,
            affine,
            translation,
            scissor: scissor_rect(clip, self.target_width, self.target_height, placement.scale)?,
        };
        let mask = if let Some(index) = self.tiles.masks.iter().position(|(old, _)| *old == key) {
            self.counters.tile_raster_hits += 1;
            let entry = self.tiles.masks.remove(index)?;
            let mask = entry.1.clone();
            self.tiles.masks.push_back(entry);
            mask
        } else {
            if self.tiles.epoch != self.mesh_arena.epoch {
                self.tiles.epoch = self.mesh_arena.epoch;
                self.tiles.admissions = 0;
            }
            if self.tiles.admissions >= MAX_MASKS {
                return None;
            }
            let (rect, edges) = key.edges(path)?;
            if let Some(batch) = tile_spans::batch(rect, &edges, rule, color, placement.scale, clip)
            {
                return Some(batch);
            }
            let bins = key.bins(rect, edges)?;
            let mask = self.compute_mask(&bins)?;
            self.tiles.admissions += 1;
            self.tiles.masks.push_back((key, mask.clone()));
            mask
        };
        let [x, y, width, height] = mask.rect;
        let instance = composite_instance_with_color(
            Placed::new(Offset::new(x as f32, y as f32), width, height),
            Placed::new(Offset::ZERO, self.target_width, self.target_height),
            1.,
            1.,
            color,
            true,
        );
        Some(DrawBatch::RetainedLayerImage {
            clip,
            key: RasterKey::Tile(mask),
            instance,
        })
    }

    fn compute_mask(&mut self, bins: &Bins) -> Option<Arc<TileMask>> {
        let [_, _, width, height] = bins.rect;
        let [cols, rows] = bins.grid;
        let limits = self.device.limits();
        let data = bytemuck::cast_slice::<i32, u8>(&bins.words);
        if cols.max(rows) > limits.max_compute_workgroups_per_dimension
            || width.max(height) > limits.max_texture_dimension_2d
            || data.len() as u64
                > limits
                    .max_storage_buffer_binding_size
                    .min(limits.max_buffer_size)
        {
            return None;
        }
        let sampler = self.image_samplers.get(&ImageSampling::Nearest)?.clone();
        let bytes = u64::from(width) * u64::from(height) * 4;
        self.tiles.room(bytes)?;
        let mut encoder = self.command_encoder();
        let device = &self.device;
        const LABEL: Option<&str> = Some("incular tiled vector coverage");
        if self.tiles.pipeline.is_none() {
            #[cfg(not(target_arch = "wasm32"))]
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: LABEL,
                source: crate::built_in_shaders::decode(crate::built_in_shaders::TILE_RASTER),
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: LABEL,
                layout: None,
                module: &shader,
                entry_point: Some("raster"),
                compilation_options: Default::default(),
                cache: None,
            });
            // Do not keep retrying an optional pipeline a native driver rejected.
            #[cfg(not(target_arch = "wasm32"))]
            if pollster::block_on(scope.pop()).is_some() {
                self.tiles.supported = Some(false);
                self.tiles.enabled = false;
                return None;
            }
            self.tiles.pipeline = Some(pipeline);
        }
        let pipeline = self.tiles.pipeline.as_ref()?;
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: LABEL,
            contents: data,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: LABEL,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: LABEL,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        self.graph.begin();
        self.graph.write(&view);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: LABEL,
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(cols, rows, 1);
        }
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: LABEL,
            layout: &self.composite_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        self.tiles.bytes += bytes;
        self.counters.tile_raster_dispatches += 1;
        self.counters.tile_raster_workgroups += u64::from(cols * rows);
        self.counters.tile_raster_upload_bytes += data.len() as u64;
        Some(Arc::new(TileMask {
            view,
            bind_group,
            rect: bins.rect,
            revision: next_texture_revision(),
        }))
    }
}
