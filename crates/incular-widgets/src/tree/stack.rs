//! Central stack policy for the small set of tree algorithms whose shape is
//! naturally recursive (layout, paint, semantic grouping, and compatible
//! subtree reconciliation). Bookkeeping traversals must use explicit work
//! stacks instead.
//!
//! `stacker` only knows the thread's stack limit on desktop operating
//! systems. Elsewhere `stacker::maybe_grow` assumes the stack is exhausted
//! and switches to a freshly mapped segment on every call. On Android and iOS
//! that would map a 2 MiB stack for every layout, paint and semantics pass,
//! and on Android it would also run the tree on a stack that bionic's
//! frame-pointer unwinder (used by GWP-ASan on sampled frees) does not
//! recognise, so the unwinder walked off the end of the segment and crashed.
//! Supplying the native limit ourselves keeps the passes on the thread's own
//! stack until they really run out of room.

const RED_ZONE_BYTES: usize = 128 * 1024;
const STACK_SEGMENT_BYTES: usize = 2 * 1024 * 1024;

/// Runs `f`, first moving to a new stack segment if fewer than
/// [`RED_ZONE_BYTES`] remain on the current one.
#[inline]
pub(crate) fn with_recursive_tree_stack<R>(f: impl FnOnce() -> R) -> R {
    // Inside a segment `stacker` grew, it knows that segment's limit.
    let remaining = stacker::remaining_stack().or_else(native::remaining_stack);
    match remaining {
        Some(remaining) if remaining >= RED_ZONE_BYTES => f(),
        _ => stacker::grow(STACK_SEGMENT_BYTES, f),
    }
}

#[cfg(any(target_os = "android", target_vendor = "apple"))]
mod native {
    use std::cell::Cell;

    thread_local! {
        /// Lowest usable address of this thread's stack, looked up once:
        /// bionic answers it for the main thread by reading
        /// `/proc/self/maps`.
        static LIMIT: Cell<Option<Option<usize>>> = const { Cell::new(None) };
    }

    pub(super) fn remaining_stack() -> Option<usize> {
        let limit = LIMIT.with(|cell| match cell.get() {
            Some(limit) => limit,
            None => {
                let limit = stack_limit();
                cell.set(Some(limit));
                limit
            }
        })?;
        let marker = 0_u8;
        let here = std::hint::black_box(&raw const marker).addr();
        Some(here.saturating_sub(limit))
    }

    #[cfg(target_os = "android")]
    fn stack_limit() -> Option<usize> {
        let mut attr = std::mem::MaybeUninit::<libc::pthread_attr_t>::uninit();
        // SAFETY: `pthread_getattr_np` initialises `attr` for the calling
        // thread when it returns 0, and only then is it read and destroyed.
        unsafe {
            if libc::pthread_getattr_np(libc::pthread_self(), attr.as_mut_ptr()) != 0 {
                return None;
            }
            let mut address = std::ptr::null_mut();
            let mut size = 0;
            let found = libc::pthread_attr_getstack(attr.as_ptr(), &mut address, &mut size) == 0;
            libc::pthread_attr_destroy(attr.as_mut_ptr());
            found.then_some(address.addr())
        }
    }

    #[cfg(target_vendor = "apple")]
    fn stack_limit() -> Option<usize> {
        // SAFETY: both calls only read the calling thread's own attributes.
        // Apple reports the stack's highest address; it grows down `size`
        // bytes from there.
        unsafe {
            let thread = libc::pthread_self();
            let top = libc::pthread_get_stackaddr_np(thread).addr();
            top.checked_sub(libc::pthread_get_stacksize_np(thread))
        }
    }
}

#[cfg(not(any(target_os = "android", target_vendor = "apple")))]
mod native {
    /// `stacker` already knows the limit on these targets, or nothing does.
    pub(super) fn remaining_stack() -> Option<usize> {
        None
    }
}
