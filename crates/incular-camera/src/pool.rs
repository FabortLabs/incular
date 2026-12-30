//! Frames that the CPU writes, in memory that is used again.

use incular_video::{FramePlanes, PixelPlane};
use std::sync::{Arc, Mutex, PoisonError, Weak};

type Buffers = Mutex<Vec<Vec<u8>>>;

/// How many unused buffers to keep.
const SPARE: usize = 4;

/// Memory for frames of one size.
#[derive(Default)]
pub(crate) struct Pool(Arc<Buffers>);

impl Pool {
    /// `length` bytes to write a frame to, with whatever an earlier one left.
    pub(crate) fn take(&self, length: usize) -> Pooled {
        let mut spare = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut bytes = spare.pop().unwrap_or_default();
        drop(spare);
        bytes.resize(length, 0);
        Pooled {
            bytes,
            planes: [(0, 0); 3],
            pool: Arc::downgrade(&self.0),
        }
    }
}

/// A frame in the memory of a [`Pool`], which gets it back afterwards.
pub(crate) struct Pooled {
    pub(crate) bytes: Vec<u8>,
    /// Where each plane starts, and the bytes from one row to the next.
    pub(crate) planes: [(usize, u32); 3],
    pool: Weak<Buffers>,
}

impl FramePlanes for Pooled {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let (start, stride) = self.planes[index];
        PixelPlane {
            data: self.bytes.get(start..).unwrap_or_default(),
            stride,
        }
    }
}

impl Drop for Pooled {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            let mut spare = pool.lock().unwrap_or_else(PoisonError::into_inner);
            if spare.len() < SPARE {
                spare.push(std::mem::take(&mut self.bytes));
            }
        }
    }
}
