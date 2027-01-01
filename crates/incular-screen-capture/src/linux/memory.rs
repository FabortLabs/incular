//! Memory that has a file descriptor, to share with another process.

use std::{
    io,
    os::fd::{AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd},
    ptr::NonNull,
};

/// Memory mapped from a file descriptor, for as long as this lives. The other
/// process may close its side or make the file smaller only if it wants this
/// one to fail, so it is trusted as far as that.
pub(super) struct Mapping {
    base: NonNull<u8>,
    mapped: usize,
    /// Where the wanted part starts, since only whole pages can be mapped.
    start: usize,
}

// SAFETY: the memory belongs to nobody's thread, and unmapping it works on any.
unsafe impl Send for Mapping {}
// SAFETY: `&self` only reads.
unsafe impl Sync for Mapping {}

impl Mapping {
    /// The `length` bytes from `offset` on.
    pub(super) fn new(
        fd: BorrowedFd<'_>,
        offset: usize,
        length: usize,
        is_writable: bool,
    ) -> io::Result<Self> {
        // SAFETY: a plain query.
        let page = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096);
        let start = offset % page;
        let mapped = length
            .checked_add(start)
            .filter(|_| length > 0)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let access = if is_writable {
            libc::PROT_READ | libc::PROT_WRITE
        } else {
            libc::PROT_READ
        };
        // SAFETY: a new mapping, which touches no other memory.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                mapped,
                access,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                libc::off_t::try_from(offset - start).map_err(io::Error::other)?,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            base: NonNull::new(base.cast()).expect("a mapping is not at zero"),
            mapped,
            start,
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping has this length and lives as long as `self`.
        // Whoever fills it leaves it alone while a frame shows it.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.mapped) }
            .get(self.start..)
            .unwrap_or_default()
    }

    /// Only for a mapping that was made writable.
    pub(super) fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` is the only one here.
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.mapped) };
        &mut bytes[self.start..]
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: what `mmap` returned, which nobody uses any more.
        unsafe { libc::munmap(self.base.as_ptr().cast(), self.mapped) };
    }
}

/// New memory of `length` bytes.
pub(super) fn allocate(length: usize) -> io::Result<OwnedFd> {
    // SAFETY: the name is terminated, and the result is a new descriptor.
    let fd = unsafe {
        let fd = libc::memfd_create(c"incular-screen-capture".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(fd)
    };
    let file = std::fs::File::from(fd);
    file.set_len(length as u64)?;
    Ok(file.into())
}
