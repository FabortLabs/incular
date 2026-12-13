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

fn counted(grew: isize) {
    // `try_with` because allocation continues while thread locals are torn down.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    GLOBAL_ALLOCATIONS.fetch_add(1, Relaxed);
    LIVE.fetch_add(grew, Relaxed);
}

// SAFETY: every method forwards to `CountingAllocator`, which forwards to the
// system allocator; the counters never influence pointers or layouts.
unsafe impl GlobalAlloc for TestAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract.
        let pointer = unsafe { CountingAllocator.alloc(layout) };
        if !pointer.is_null() {
            counted(layout.size() as isize);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
        let pointer = unsafe { CountingAllocator.alloc_zeroed(layout) };
        if !pointer.is_null() {
            counted(layout.size() as isize);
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
            counted(new_size as isize - layout.size() as isize);
        }
        resized
    }
}
