//! The one global allocator of the test binary.
//!
//! A binary has a single `#[global_allocator]`, so the allocation and memory
//! tests share this one instead of each installing their own. It forwards to
//! [`incular_core::memory::CountingAllocator`], which keeps
//! [`incular_core::memory::heap_stats`] working, and adds the counters those
//! tests read:
//!
//! - [`ALLOCATIONS`]: allocations and reallocations made by the current
//!   thread. Tests on other threads never disturb it.
//! - [`Spent`]: the same count with the bytes that were requested and the
//!   bytes that growing buffers copied, for tests with a [`Budget`].
//! - [`GLOBAL_ALLOCATIONS`] and [`LIVE`]: process-wide allocation count and
//!   live bytes. Read them only from a test that runs alone in its process,
//!   as `cargo nextest` or `--test-threads=1` arranges.

use incular_core::memory::CountingAllocator;
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed};

thread_local! {
    /// Allocations and reallocations made by this thread so far.
    pub static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static REQUESTED: Cell<usize> = const { Cell::new(0) };
    static MOVED: Cell<usize> = const { Cell::new(0) };
}

/// Allocations and reallocations made by the whole process so far.
pub static GLOBAL_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// Bytes the process currently holds in live allocations.
pub static LIVE: AtomicIsize = AtomicIsize::new(0);

/// Install with `#[global_allocator]` in the test binary's root.
#[derive(Clone, Copy, Debug, Default)]
pub struct TestAllocator;

/// Allocations the current thread makes while `pass` runs.
pub fn allocations_during(pass: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);
    pass();
    ALLOCATIONS.with(Cell::get) - before
}

/// What the current thread asked of the allocator during a piece of work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    /// Allocations and reallocations.
    pub calls: usize,
    /// Bytes those calls asked for: the whole new size of a reallocation.
    pub requested: usize,
    /// Bytes reallocations had to keep, which the allocator copies unless it
    /// can grow the block where it is. Copies that code makes itself, such as
    /// `extend_from_slice` into spare room, are not seen here.
    pub moved: usize,
}

impl Spent {
    fn so_far() -> Self {
        Self {
            calls: ALLOCATIONS.with(Cell::get),
            requested: REQUESTED.with(Cell::get),
            moved: MOVED.with(Cell::get),
        }
    }
}

/// What the current thread asks of the allocator while `pass` runs.
pub fn spent_during(pass: impl FnOnce()) -> Spent {
    let before = Spent::so_far();
    pass();
    let after = Spent::so_far();
    Spent {
        calls: after.calls - before.calls,
        requested: after.requested - before.requested,
        moved: after.moved - before.moved,
    }
}

/// The most that a warmed piece of work may ask of the allocator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub calls: usize,
    pub requested: usize,
    pub moved: usize,
}

impl Budget {
    /// For work that must reuse everything it needs.
    pub const NOTHING: Self = Self {
        calls: 0,
        requested: 0,
        moved: 0,
    };

    /// # Errors
    ///
    /// Names the work and each limit it exceeded.
    pub fn check(&self, work: &str, spent: Spent) -> Result<(), String> {
        let over: Vec<_> = [
            ("allocations", spent.calls, self.calls),
            ("requested bytes", spent.requested, self.requested),
            ("moved bytes", spent.moved, self.moved),
        ]
        .into_iter()
        .filter(|(_, spent, limit)| spent > limit)
        .map(|(what, spent, limit)| format!("{spent} {what} (at most {limit})"))
        .collect();
        if over.is_empty() {
            Ok(())
        } else {
            Err(format!("{work} is over its budget: {}", over.join(", ")))
        }
    }
}

fn counted(previous: usize, requested: usize) {
    // `try_with` because allocation continues while thread locals are torn down.
    let add = |total: &'static std::thread::LocalKey<Cell<usize>>, amount| {
        let _ = total.try_with(|total| total.set(total.get() + amount));
    };
    add(&ALLOCATIONS, 1);
    add(&REQUESTED, requested);
    add(&MOVED, previous.min(requested));
    GLOBAL_ALLOCATIONS.fetch_add(1, Relaxed);
    LIVE.fetch_add(requested as isize - previous as isize, Relaxed);
}

// SAFETY: every method forwards to `CountingAllocator`, which forwards to the
// system allocator; the counters never influence pointers or layouts.
unsafe impl GlobalAlloc for TestAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract.
        let pointer = unsafe { CountingAllocator.alloc(layout) };
        if !pointer.is_null() {
            counted(0, layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
        let pointer = unsafe { CountingAllocator.alloc_zeroed(layout) };
        if !pointer.is_null() {
            counted(0, layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { CountingAllocator.dealloc(pointer, layout) };
        LIVE.fetch_sub(layout.size() as isize, Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract.
        let resized = unsafe { CountingAllocator.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            counted(layout.size(), new_size);
        }
        resized
    }
}
