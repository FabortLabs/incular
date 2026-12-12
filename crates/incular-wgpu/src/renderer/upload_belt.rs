//! The frame's small buffer writes, handed to the queue together.
//!
//! A queue write lands before the next submission whatever its size, and
//! each one costs a couple of microseconds of driver and staging work. A
//! frame of twenty blurred groups wrote instance bytes and effect
//! parameters sixty times. Every write of a submission already has bytes
//! of its own (instance streams append, effect parameters take fresh ring
//! slots), so nothing reads a written range before the submission: the
//! belt keeps small writes on the CPU, merges those that continue each
//! other in the same buffer, and writes each run once just before the
//! submission.

#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

/// Writes of at least this many bytes go to the queue at once: copying
/// them into the belt would cost about what the separate write saves.
const DIRECT_WRITE_BYTES: usize = 16 * 1024;

/// Bytes waiting to be written at `offset` in `buffer`.
#[derive(Default)]
struct Run {
    buffer: Option<wgpu::Buffer>,
    offset: u64,
    bytes: Vec<u8>,
}

impl Run {
    fn end(&self) -> u64 {
        self.offset + self.bytes.len() as u64
    }
}

/// Small writes waiting for the next submission, in the order they were
/// made. Runs are kept, emptied, between submissions, so a steady frame
/// stages without allocating.
#[derive(Default)]
pub(super) struct UploadBelt {
    runs: Vec<Run>,
    used: usize,
    /// Queue writes made since [`Self::flush`] last reported them.
    writes: u64,
}

impl UploadBelt {
    /// Writes `data` at `offset` in `buffer` before the next submission.
    /// Large writes go straight to the queue, unless a staged run they
    /// overlap would land after them and undo them.
    pub(super) fn write(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        offset: u64,
        data: &[u8],
    ) {
        self.write_slot(queue, buffer, offset, data, data.len());
    }

    /// Writes `data` at `offset` in `buffer` as [`Self::write`] does, into a
    /// slot of `slot` bytes that `data` starts. A staged write fills the
    /// rest of the slot with zeros, so writes into neighboring slots form
    /// one run.
    pub(super) fn write_slot(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        offset: u64,
        data: &[u8],
        slot: usize,
    ) {
        debug_assert!(data.len() <= slot, "the data fits its slot");
        let staged = &mut self.runs[..self.used];
        let end = offset + data.len() as u64;
        if data.len() >= DIRECT_WRITE_BYTES
            && !staged.iter().any(|run| {
                run.buffer.as_ref() == Some(buffer) && run.offset < end && offset < run.end()
            })
        {
            queue.write_buffer(buffer, offset, data);
            self.writes += 1;
            return;
        }
        let last = staged
            .iter_mut()
            .rev()
            .find(|run| run.buffer.as_ref() == Some(buffer))
            .filter(|run| run.end() == offset);
        let run = match last {
            Some(run) => run,
            None => {
                if self.used == self.runs.len() {
                    self.runs.push(Run::default());
                }
                let run = &mut self.runs[self.used];
                self.used += 1;
                run.buffer = Some(buffer.clone());
                run.offset = offset;
                run
            }
        };
        let start = run.bytes.len();
        run.bytes.extend_from_slice(data);
        run.bytes.resize(start + slot, 0);
    }

    /// Writes every staged run, in staging order. Returns the queue writes
    /// made since the last flush, these included.
    pub(super) fn flush(&mut self, queue: &wgpu::Queue) -> u64 {
        let used = std::mem::take(&mut self.used);
        for run in &mut self.runs[..used] {
            let buffer = run.buffer.take().expect("a staged run names its buffer");
            queue.write_buffer(&buffer, run.offset, &run.bytes);
            run.bytes.clear();
            run.bytes.shrink_to(super::rendering::STAGING_RETAIN_BYTES);
        }
        std::mem::take(&mut self.writes) + used as u64
    }
}
