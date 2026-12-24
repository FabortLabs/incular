//! Online render graph. Lowering discovers cache hits, destination reads and
//! even recursive layer-image captures as it goes. Emit nodes directly in
//! topological (painter) order instead of cloning batches into a second IR.
//!
//! A node reads the previous writer and a write follows both the previous
//! writer and *all* its readers. In this order the newest predecessor
//! subsumes the earlier ones. Only the frontier of each physical texture
//! survives, including across nested scopes. A queue submission closes that
//! prefix: later commands are ordered after it without waiting on the CPU.
//! Texture keys deliberately cover all mip levels. Immutable imports such
//! as glyph pages are published by the existing upload barrier. They never
//! enter the transient pool.
use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use incular_core::fast_hash::FastHashMap;

#[derive(Default)]
struct Frontier {
    writer: usize,
    reader: usize,
}

#[derive(Default)]
pub(super) struct FrameGraph {
    resources: FastHashMap<wgpu::Texture, Frontier>,
    node: usize,
    predecessor: usize,
    since: Option<incular_core::time::Instant>,
}

impl FrameGraph {
    pub(super) fn begin(&mut self) {
        self.node += 1;
        self.predecessor = 0;
    }

    pub(super) fn read(&mut self, view: &wgpu::TextureView) {
        let access = self.resources.entry(view.texture().clone()).or_default();
        self.predecessor = self.predecessor.max(access.writer);
        access.reader = self.node;
    }

    // Includes load/store attachments: even a discard write must wait
    // for the prior writer and readers. A load does not need another
    // read node (or a self-edge) to express this dependency.
    pub(super) fn write(&mut self, view: &wgpu::TextureView) {
        let access = self.resources.entry(view.texture().clone()).or_default();
        if access.reader != self.node {
            self.predecessor = self.predecessor.max(access.reader);
        }
        self.predecessor = self.predecessor.max(access.writer);
        access.writer = self.node;
        access.reader = 0;
    }

    pub(super) fn transfer(&mut self, source: &wgpu::TextureView, output: &wgpu::TextureView) {
        self.begin();
        self.read(source);
        self.write(output);
    }

    /// A caller with the *last logical use* (single consumer, or the last
    /// planned reader of a shared capture) can fold the next write onto the
    /// input. Require the producer's read to actually have been encoded; a
    /// mere matching descriptor, or a prior generation's read, isn't enough.
    pub(super) fn alias_after_read(
        &self,
        owned: &mut Option<OffscreenTarget>,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Option<OffscreenTarget> {
        owned.take_if(|target| {
            target.width == width
                && target.height == height
                && target.format == format
                && self.resources.get(&target._color).is_some_and(|access| {
                    access.reader == self.node && access.reader > access.writer
                })
        })
    }

    /// Let an independent run start on the GPU while the CPU lowers the
    /// rest of a long frame. Do not split a producer/consumer chain merely
    /// because pipeline creation was slow. Bound the queued prefix even
    /// for a long connected graph. Only called between encoder leases.
    pub(super) fn ready(&mut self) -> bool {
        let since = *self
            .since
            .get_or_insert_with(incular_core::time::Instant::now);
        self.node >= 64 || (self.node >= 8 && self.predecessor == 0 && us_since(since) >= 250)
    }

    pub(super) fn submitted(&mut self) {
        self.resources.clear();
        self.node = 0;
        self.predecessor = 0;
        self.since = None;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/frame_graph.rs"]
mod tests;
