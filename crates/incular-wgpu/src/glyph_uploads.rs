//! Batch sparse atlas writes into one mapped upload buffer, rather than one
//! driver allocation per glyph. Glyphs allocated side by side on an atlas
//! shelf share one copy rectangle, so small glyphs do not each pad their rows
//! to the copy alignment. Shared-context ownership lets either window flush
//! masks before drawing, including masks resolved by a failed frame.
#[cfg(incular_d3d11)]
use super::d3d11 as wgpu;
use super::{AtlasEntry, GLYPH_ATLAS_PADDING};
use std::ops::Range;

const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
/// Row pitch required for buffer-to-texture copies.
const ROW_ALIGNMENT: usize = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
/// D3D12 texture-data placement alignment; aligned offsets avoid a per-copy
/// staging detour in the DX12 backend and are harmless elsewhere.
const OFFSET_ALIGNMENT: usize = 512;

/// Consecutively allocated glyphs on one atlas shelf, uploaded as a single
/// padded rectangle. Its only other pixels are allocation borders and shelf
/// space below shorter glyphs, which the shelf allocator never hands out, so
/// zeroing them cannot clobber a neighbor.
struct Run {
    texture: wgpu::Texture,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    glyphs: Range<usize>,
}

impl Run {
    fn stride(&self) -> usize {
        (self.width as usize).div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT
    }

    fn staged_bytes(&self) -> usize {
        (self.stride() * self.height as usize).next_multiple_of(OFFSET_ALIGNMENT)
    }
}

/// A tight coverage bitmap and its content origin within its run. The bitmap
/// is the one the rasterizer filled: its only copy goes into the upload.
struct PendingGlyph {
    x: u32,
    width: u16,
    height: u16,
    bitmap: Vec<u8>,
}

impl PendingGlyph {
    /// The rows of coverage, each with its place in a staged run of `stride`
    /// bytes a row.
    fn rows(&self, stride: usize) -> impl Iterator<Item = (usize, &[u8])> {
        let first = usize::from(GLYPH_ATLAS_PADDING) * stride + self.x as usize;
        self.bitmap
            .chunks_exact(usize::from(self.width))
            .take(usize::from(self.height))
            .enumerate()
            .map(move |(row, coverage)| (first + row * stride, coverage))
    }
}

#[derive(Default)]
pub(crate) struct GlyphUploads {
    glyphs: Vec<PendingGlyph>,
    runs: Vec<Run>,
    staged_bytes: usize,
}

impl GlyphUploads {
    pub(crate) fn push(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: wgpu::Texture,
        entry: AtlasEntry,
        bitmap: Vec<u8>,
    ) {
        if entry.width == 0 || entry.height == 0 {
            return;
        }
        let padding = u32::from(GLYPH_ATLAS_PADDING);
        let left = u32::from(entry.x) - padding;
        let top = u32::from(entry.y) - padding;
        let width = u32::from(entry.width) + padding * 2;
        let height = u32::from(entry.height) + padding * 2;
        let extends = self
            .runs
            .last()
            .is_some_and(|run| run.texture == texture && run.y == top && run.x + run.width == left);
        if !extends {
            self.runs.push(Run {
                texture,
                x: left,
                y: top,
                width: 0,
                height: 0,
                glyphs: self.glyphs.len()..self.glyphs.len(),
            });
        }
        let run = self.runs.last_mut().expect("current run");
        self.staged_bytes -= run.staged_bytes();
        self.glyphs.push(PendingGlyph {
            x: left - run.x + padding,
            width: entry.width,
            height: entry.height,
            bitmap,
        });
        run.width = left + width - run.x;
        run.height = run.height.max(height);
        run.glyphs.end += 1;
        self.staged_bytes += run.staged_bytes();
        if self.staged_bytes >= MAX_PENDING_BYTES {
            self.flush(device, queue);
        }
    }

    #[cfg(incular_d3d11)]
    pub(crate) fn flush(&mut self, _: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.runs.is_empty() {
            return false;
        }
        let mut pixels = Vec::new();
        for run in &self.runs {
            let stride = run.stride();
            pixels.clear();
            pixels.resize(run.staged_bytes(), 0);
            for glyph in &self.glyphs[run.glyphs.clone()] {
                for (start, coverage) in glyph.rows(stride) {
                    pixels[start..start + coverage.len()].copy_from_slice(coverage);
                }
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &run.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: run.x,
                        y: run.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride as u32),
                    rows_per_image: Some(run.height),
                },
                wgpu::Extent3d {
                    width: run.width,
                    height: run.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        *self = Self::default();
        true
    }

    #[cfg(not(incular_d3d11))]
    pub(crate) fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.runs.is_empty() {
            return false;
        }
        // Mapped-at-creation buffers start zeroed, which supplies every
        // border and unused shelf pixel; only coverage rows are written.
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("incular batched glyph upload"),
            size: self.staged_bytes as u64,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("incular batched glyph copies"),
        });
        {
            let mut staging = buffer
                .slice(..)
                .get_mapped_range_mut()
                .expect("new upload buffer is mapped");
            let mut offset = 0;
            for run in &self.runs {
                let stride = run.stride();
                for glyph in &self.glyphs[run.glyphs.clone()] {
                    for (start, coverage) in glyph.rows(stride) {
                        let start = offset + start;
                        staging
                            .slice(start..start + coverage.len())
                            .copy_from_slice(coverage);
                    }
                }
                encoder.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: offset as u64,
                            bytes_per_row: Some(stride as u32),
                            rows_per_image: Some(run.height),
                        },
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &run.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: run.x,
                            y: run.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: run.width,
                        height: run.height,
                        depth_or_array_layers: 1,
                    },
                );
                offset += run.staged_bytes();
            }
        }
        buffer.unmap();
        queue.submit(Some(encoder.finish()));
        // No CPU staging capacity or mapped buffer remains retained at idle.
        // Submitted copies retain their GPU resources until completion.
        *self = Self::default();
        true
    }
}
