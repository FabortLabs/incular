//! Central stack policy for the small set of tree algorithms whose shape is
//! naturally recursive: layout, paint, semantic grouping and compatible
//! subtree reconciliation of widgets, and the compositor's walks of the
//! layers they record. Bookkeeping traversals must use explicit work stacks
//! instead.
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
//!
//! On the web nothing knows the page's stack limit, so the outermost guarded
//! call of a pass always moves to a new segment. A pass that guards only
//! every few levels therefore guards its root as well: otherwise every
//! sibling subtree would allocate a segment of its own.

const RED_ZONE_BYTES: usize = 128 * 1024;
const STACK_SEGMENT_BYTES: usize = 2 * 1024 * 1024;

/// Runs `f`, first moving to a new stack segment if the current one
/// [is short](stack_is_short).
///
/// Framework tree walks call this between levels so that a deep tree cannot
/// overflow the stack. It is not meant for applications.
#[inline]
pub fn with_recursive_tree_stack<R>(f: impl FnOnce() -> R) -> R {
    if stack_is_short() {
        with_new_stack_segment(f)
    } else {
        f()
    }
}

/// Whether fewer than 128 KiB remain on the current stack, or nobody knows.
/// For a walk too hot to ask at every level: it may go down a few levels
/// between two questions as long as they fit in that space.
#[inline]
#[must_use]
pub fn stack_is_short() -> bool {
    // Inside a segment `stacker` grew, it knows that segment's limit.
    stacker::remaining_stack()
        .or_else(native::remaining_stack)
        .is_none_or(|remaining| remaining < RED_ZONE_BYTES)
}

/// Runs `f` on a new stack segment, after [`stack_is_short`] said so.
#[cold]
pub fn with_new_stack_segment<R>(f: impl FnOnce() -> R) -> R {
    stacker::grow(STACK_SEGMENT_BYTES, f)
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
