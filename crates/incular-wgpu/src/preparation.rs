//! One process-wide, nonblocking CPU budget for independent preparation.
//! Scoped borrowing prevents stale work across frames and leaves GPU access
//! on the caller. Return the range of slots completed on helper threads.
//! Callers gate small/warm runs and fall back for untouched slots.
use std::{sync::Mutex, thread};

pub(crate) fn prepare<T: Send>(
    jobs: &mut [T],
    build: impl Fn(&mut [T]) + Sync,
) -> std::ops::Range<usize> {
    let build = &build;
    // Multiple windows may lower concurrently. Never wait for another
    // renderer or let each window multiply the process's worker count.
    static HELPERS: Mutex<()> = Mutex::new(());
    // No shared data to repair if a previous scope unwound.
    let _guard = match HELPERS.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return 0..0,
    };
    // Leave a hardware thread for input/compositing when possible.
    let lanes = thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .min(3);
    if lanes < 2 {
        return 0..0;
    }
    let mut started = 0;
    let size = jobs.len().div_ceil(lanes);
    thread::scope(|scope| {
        let (owner, rest) = jobs.split_at_mut(size);
        for chunk in rest.chunks_mut(size) {
            let count = chunk.len();
            if thread::Builder::new()
                .name("incular-prepare".into())
                .spawn_scoped(scope, move || build(chunk))
                .is_err()
            {
                // Spawn failure: leave the suffix to the ordinary serial path.
                break;
            }
            started += count;
        }
        if started != 0 {
            build(owner);
        }
    });
    size..size + started
}
