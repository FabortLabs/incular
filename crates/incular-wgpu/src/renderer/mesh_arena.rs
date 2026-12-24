//! Stable GPU storage for paths, stencil masks and Canvas triangle lists.
//! A page has one vertex stride (or u32 indices); its byte ranges never
//! move. Only the post-submit cache sweep may return them to the arena.
use super::mesh_ranges::FreeRanges;
use super::upload_belt::UploadBelt;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::{GpuCounters, GpuVertexMesh};
use incular_rendering::Path;
use std::{collections::BTreeSet, ops::Range};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Path,
    Canvas,
    Index,
}

impl Kind {
    fn stride(self) -> u32 {
        match self {
            Self::Path => size_of::<[f32; 5]>() as u32,
            Self::Canvas => size_of::<GpuVertexMesh>() as u32,
            Self::Index => size_of::<u32>() as u32,
        }
    }
}

pub(super) enum MeshVertices<'a> {
    Path(&'a [[f32; 5]]),
    Canvas(&'a [GpuVertexMesh]),
}

struct Page {
    buffer: wgpu::Buffer,
    kind: Kind,
    free: FreeRanges,
    live: usize,
}

struct Allocation {
    page: usize,
    bytes: Range<u32>,
}

pub(super) struct GpuPathMesh {
    vertices: Allocation,
    indices: Allocation,
    pub(super) index_count: u32,
    pub(super) bounds: [f32; 4],
    pub(super) last_used_frame: u64,
    /// The path this was built from, if any. Paths with the same geometry
    /// share an identity only while one of them lives, so a page that is
    /// built again finds its meshes here.
    pub(super) path: Option<Path>,
}

#[derive(Default)]
pub(super) struct MeshArena {
    pages: Vec<Option<Page>>,
    vacant: Vec<usize>,
    // Largest contiguous hole, then page ID. A full or dedicated buffer
    // costs nothing to search when a scene contains many unique meshes.
    fits: [BTreeSet<(u32, usize)>; 3],
    base_vertex: bool,
    limit: u32,
    pub(super) epoch: u64,
    pub(super) reserved: u64,
    pub(super) occupied: u64,
    pub(super) allocations: u64,
}

impl MeshArena {
    pub(super) fn new(device: &wgpu::Device, adapter: &wgpu::Adapter) -> Self {
        #[cfg(not(incular_d3d11))]
        let base_vertex = adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::BASE_VERTEX);
        #[cfg(incular_d3d11)]
        let base_vertex = {
            let _ = adapter;
            true
        };
        Self {
            base_vertex,
            limit: device.limits().max_buffer_size.min(u64::from(u32::MAX)) as u32,
            ..Self::default()
        }
    }

    /// The renderer has dropped every mesh. Preserve device capabilities
    /// and cumulative allocations without constructing holes for dead pages.
    pub(super) fn clear(&mut self) {
        self.pages = Vec::new();
        self.fits = Default::default();
        self.vacant = Vec::new();
        self.reserved = 0;
        self.occupied = 0;
    }

    pub(super) fn buffers(&self) -> u64 {
        (self.pages.len() - self.vacant.len()) as u64
    }

    fn allocate(&mut self, device: &wgpu::Device, kind: Kind, size: u32) -> Allocation {
        let fits = &mut self.fits[kind as usize];
        let slot = if let Some(&entry) = fits.range((size, 0)..).next() {
            fits.remove(&entry);
            entry.1
        } else {
            let index = kind == Kind::Index;
            let target = if index { 32 * 1024 } else { 64 * 1024 };
            // An oversized mesh gets exactly its own buffer. There is no
            // trailing partial vertex even on a device with a small limit.
            let stride = kind.stride();
            let capacity = (self.limit.min(target) / stride * stride).max(size);
            let usage = if index {
                wgpu::BufferUsages::INDEX
            } else {
                wgpu::BufferUsages::VERTEX
            };
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(if index {
                    "incular mesh indices"
                } else {
                    "incular mesh vertices"
                }),
                size: capacity.into(),
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.allocations += 1;
            self.reserved += u64::from(capacity);
            let page = Page {
                buffer,
                kind,
                free: FreeRanges::new(capacity),
                live: 0,
            };
            if let Some(slot) = self.vacant.pop() {
                self.pages[slot] = Some(page);
                slot
            } else {
                self.pages.push(Some(page));
                self.pages.len() - 1
            }
        };
        let page = self.pages[slot].as_mut().unwrap();
        let bytes = page.free.take(size);
        page.live += 1;
        self.occupied += u64::from(size);
        let largest = page.free.largest();
        if largest != 0 {
            fits.insert((largest, slot));
        }
        Allocation { page: slot, bytes }
    }

    pub(super) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uploads: &mut UploadBelt,
        vertices: MeshVertices<'_>,
        indices: &[u32],
        bounds: [f32; 4],
    ) -> Option<GpuPathMesh> {
        let (kind, vertices): (_, &[u8]) = match vertices {
            MeshVertices::Path(vertices) => (Kind::Path, bytemuck::cast_slice(vertices)),
            MeshVertices::Canvas(vertices) => (Kind::Canvas, bytemuck::cast_slice(vertices)),
        };
        let index_bytes: &[u8] = bytemuck::cast_slice(indices);
        // Check both requests before committing either allocation.
        if [vertices, index_bytes]
            .iter()
            .any(|b| b.is_empty() || b.len() > self.limit as usize)
        {
            return None;
        }
        debug_assert!(vertices.len().is_multiple_of(kind.stride() as usize));
        let v = self.allocate(device, kind, vertices.len() as u32);
        let i = self.allocate(device, Kind::Index, index_bytes.len() as u32);
        for (allocation, data) in [(&v, vertices), (&i, index_bytes)] {
            let page = self.pages[allocation.page].as_ref().unwrap();
            uploads.write(queue, &page.buffer, allocation.bytes.start.into(), data);
        }
        Some(GpuPathMesh {
            vertices: v,
            indices: i,
            index_count: indices.len() as u32,
            bounds,
            last_used_frame: self.epoch,
            path: None,
        })
    }

    pub(super) fn release(&mut self, mesh: &GpuPathMesh) {
        for allocation in [&mesh.vertices, &mesh.indices] {
            let slot = allocation.page;
            let page = self.pages[slot].as_mut().unwrap();
            let fits = &mut self.fits[page.kind as usize];
            fits.remove(&(page.free.largest(), slot));
            self.occupied -= allocation.bytes.len() as u64;
            page.live -= 1;
            if page.live == 0 {
                self.reserved -= page.buffer.size();
                self.pages[slot] = None;
                self.vacant.push(slot);
            } else {
                page.free.release(allocation.bytes.clone());
                fits.insert((page.free.largest(), slot));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct MeshBindings {
    vertex: Option<(usize, u64)>,
    index: Option<usize>,
}

impl MeshBindings {
    // Pages cannot be replaced while this pass is open. If the adapter
    // lacks base-vertex support, bind at the local byte offset instead.
    pub(super) fn bind(
        &mut self,
        arena: &MeshArena,
        mesh: &GpuPathMesh,
        pass: &mut wgpu::RenderPass<'_>,
        quad_bound: &mut bool,
        counters: &mut GpuCounters,
    ) -> (Range<u32>, i32) {
        let v = &mesh.vertices;
        let i = &mesh.indices;
        let page = arena.pages[v.page].as_ref().unwrap();
        let (offset, base) = if arena.base_vertex {
            (0, (v.bytes.start / page.kind.stride()) as i32)
        } else {
            (u64::from(v.bytes.start), 0)
        };
        if *quad_bound || self.vertex != Some((v.page, offset)) {
            pass.set_vertex_buffer(0, page.buffer.slice(offset..));
            self.vertex = Some((v.page, offset));
            *quad_bound = false;
            counters.path_vertex_buffer_binds += 1;
        }
        if self.index != Some(i.page) {
            pass.set_index_buffer(
                arena.pages[i.page].as_ref().unwrap().buffer.slice(..),
                wgpu::IndexFormat::Uint32,
            );
            self.index = Some(i.page);
            counters.path_index_buffer_binds += 1;
        }
        (i.bytes.start / 4..i.bytes.end / 4, base)
    }
}
