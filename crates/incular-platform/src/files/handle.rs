//! A file the app may read, wherever the system keeps it.

use super::{folder::Guard, invalid, io_error};
use crate::device::{DeviceError, DeviceFuture, spawn_blocking};
use futures_core::Stream;
use std::{
    any::Any,
    fmt,
    fs::File,
    future::poll_fn,
    io::{self, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};

/// Large enough that the trip to another thread does not matter.
const CHUNK: usize = 256 * 1024;

type Opener = Arc<dyn Fn() -> Result<Box<dyn Read + Send>, DeviceError> + Send + Sync>;
type Slices = Arc<dyn Fn(Range<u64>) -> DeviceFuture<Vec<u8>> + Send + Sync>;

#[derive(Clone)]
enum Source {
    Memory(Arc<Vec<u8>>),
    Path(Arc<Path>),
    Opener(Opener),
    /// With the size of the file.
    Slices(Slices, u64),
}

/// A file that the user picked or that is in a [`FolderHandle`].
///
/// Cloning is cheap. The handle does not hold the content. It is good while
/// the app runs; to keep a file longer, copy it to the app's own folder with
/// [`FolderHandle::write_file`].
///
/// [`FolderHandle`]: super::FolderHandle
/// [`FolderHandle::write_file`]: super::FolderHandle::write_file
#[derive(Clone)]
pub struct FileHandle {
    name: Arc<str>,
    size: Option<u64>,
    source: Source,
    guard: Option<Guard>,
}

impl FileHandle {
    /// A file in memory, for tests and for hosts.
    pub fn from_bytes(name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self::from_shared(name, Arc::new(bytes.into()))
    }

    pub(super) fn from_shared(name: impl Into<String>, bytes: Arc<Vec<u8>>) -> Self {
        Self::new(name, Some(bytes.len() as u64), Source::Memory(bytes))
    }

    /// A file on the disk. It looks up the size, so call it where waiting is
    /// allowed.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let size = path.metadata().ok().map(|file| file.len());
        Self::new(name, size, Source::Path(path.into()))
    }

    /// A file without a path that opens like one, for hosts. `open` runs on a
    /// thread that may wait, once for each reader. What it returns may still
    /// fail at the end, to say that something is missing.
    pub fn from_opener(
        name: impl Into<String>,
        size: Option<u64>,
        open: impl Fn() -> Result<Box<dyn Read + Send>, DeviceError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, size, Source::Opener(Arc::new(open)))
    }

    /// A file that is read in parts, for browsers.
    pub fn from_slices(
        name: impl Into<String>,
        size: u64,
        read: impl Fn(Range<u64>) -> DeviceFuture<Vec<u8>> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, Some(size), Source::Slices(Arc::new(read), size))
    }

    fn new(name: impl Into<String>, size: Option<u64>, source: Source) -> Self {
        Self {
            name: name.into().into(),
            size,
            source,
            guard: None,
        }
    }

    /// Keeps `guard` until the last clone and the last reader are gone, for
    /// hosts that have to clean up then.
    #[must_use]
    pub fn with_guard(self, guard: impl Any + Send + Sync) -> Self {
        self.with_shared_guard(Arc::new(guard))
    }

    /// Whether the file may go away with the last clone of this.
    pub(crate) fn is_temporary(&self) -> bool {
        self.guard.is_some()
    }

    pub(super) fn with_shared_guard(mut self, guard: Guard) -> Self {
        self.guard = Some(guard);
        self
    }

    /// The same content under another name, for hosts that let the user choose
    /// one.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into().into();
        self
    }

    /// The name with its extension, without a folder.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The extension of the name in lower case, or an empty string.
    #[must_use]
    pub fn extension(&self) -> String {
        Path::new(&*self.name)
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    /// The size in bytes, unless the system does not know it, as for some files
    /// in online storage.
    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    /// Where the file is, if it has a path. In browsers and for most files that
    /// are picked on Android there is none.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            Source::Path(path) => Some(path),
            _ => None,
        }
    }

    /// The content, if the handle has it already.
    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match &self.source {
            Source::Memory(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(super) fn shared_bytes(&self) -> Option<Arc<Vec<u8>>> {
        match &self.source {
            Source::Memory(bytes) => Some(bytes.clone()),
            _ => None,
        }
    }

    /// Reads all of it into memory. Use [`read_stream`](Self::read_stream) for
    /// files that may be large.
    pub fn read(&self) -> DeviceFuture<Vec<u8>> {
        match &self.source {
            Source::Memory(bytes) => DeviceFuture::ready(Ok(bytes.to_vec())),
            Source::Slices(read, size) => read(0..*size),
            Source::Path(_) | Source::Opener(_) => {
                let file = self.clone();
                spawn_blocking(move || {
                    let mut bytes = Vec::new();
                    // A wrong size must not take all of the memory.
                    if let Some(size) = file.size.and_then(|size| usize::try_from(size).ok()) {
                        let _ = bytes.try_reserve_exact(size);
                    }
                    let mut opened = file.open_blocking()?;
                    opened
                        .read_to_end(&mut bytes)
                        .map_err(|error| io_error(&error))?;
                    Ok(bytes)
                })
            }
        }
    }

    /// Reads all of it as UTF-8 text.
    pub fn read_text(&self) -> impl Future<Output = Result<String, DeviceError>> + Send + 'static {
        let bytes = self.read();
        let name = self.name.clone();
        async move {
            String::from_utf8(bytes.await?).map_err(|_| invalid(format!("`{name}` is not UTF-8")))
        }
    }

    /// Reads it part by part, so that a large file does not fill the memory.
    /// The next part is read when the app asks for it.
    pub fn read_stream(&self) -> FileReader {
        FileReader {
            state: match &self.source {
                Source::Memory(bytes) => Reading::Memory(bytes.clone(), 0),
                Source::Slices(read, size) => Reading::Slices(read.clone(), 0..*size, None),
                Source::Path(_) | Source::Opener(_) => Reading::Disk(Some(Disk::Closed), None),
            },
            file: self.clone(),
        }
    }

    /// Copies the content to `writer` on this thread, which has to be one that
    /// may wait. For hosts.
    ///
    /// # Errors
    ///
    /// Those of the file and of `writer`, and [`DeviceError::Unsupported`] for a
    /// file of a browser.
    pub fn copy_to(&self, writer: &mut impl Write) -> Result<(), DeviceError> {
        match &self.source {
            Source::Memory(bytes) => writer.write_all(bytes),
            _ => match self.open_blocking()? {
                // The system can copy these by itself.
                Opened::File(mut file) => io::copy(&mut file, writer).map(drop),
                Opened::Other(mut file) => io::copy(&mut file, writer).map(drop),
            },
        }
        .map_err(|error| io_error(&error))
    }

    fn open_blocking(&self) -> Result<Opened, DeviceError> {
        match &self.source {
            Source::Path(path) => File::open(path)
                .map(Opened::File)
                .map_err(|error| io_error(&error)),
            Source::Opener(open) => open().map(Opened::Other),
            Source::Memory(_) | Source::Slices(..) => Err(DeviceError::Unsupported),
        }
    }
}

impl fmt::Debug for FileHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FileHandle")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("path", &self.path())
            .finish_non_exhaustive()
    }
}

enum Opened {
    File(File),
    Other(Box<dyn Read + Send>),
}

impl Read for Opened {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(file) => file.read(buffer),
            Self::Other(file) => file.read(buffer),
        }
    }
}

enum Disk {
    Closed,
    Open(Opened),
}

type DiskRead = DeviceFuture<(Opened, Vec<u8>)>;

enum Reading {
    /// With the position.
    Memory(Arc<Vec<u8>>, usize),
    /// With what is left to read.
    Slices(Slices, Range<u64>, Option<DeviceFuture<Vec<u8>>>),
    /// The file is away while a thread reads it.
    Disk(Option<Disk>, Option<DiskRead>),
    Finished,
}

/// The parts of a file, from [`FileHandle::read_stream`].
///
/// ```
/// # use incular_platform::{device::DeviceError, files::FileHandle};
/// # async fn count(file: FileHandle) -> Result<usize, DeviceError> {
/// let mut size = 0;
/// let mut parts = file.read_stream();
/// while let Some(part) = parts.try_next().await? {
///     size += part.len();
/// }
/// # Ok(size)
/// # }
/// ```
///
/// It is also a [`Stream`] of `Result`s; an error is always the last.
#[must_use = "nothing is read until this is asked for a part"]
pub struct FileReader {
    state: Reading,
    file: FileHandle,
}

impl FileReader {
    /// Reads the next part. `None` means that the file has ended.
    ///
    /// # Errors
    ///
    /// Why the file cannot be read, once. `None` follows.
    pub async fn try_next(&mut self) -> Result<Option<Vec<u8>>, DeviceError> {
        poll_fn(|context| Pin::new(&mut *self).poll_next(context))
            .await
            .transpose()
    }

    /// An empty part is the end.
    fn poll_part(&mut self, context: &mut Context<'_>) -> Poll<Result<Vec<u8>, DeviceError>> {
        match &mut self.state {
            Reading::Finished => Poll::Ready(Ok(Vec::new())),
            Reading::Memory(bytes, position) => {
                let rest = &bytes[*position..];
                let part = rest[..rest.len().min(CHUNK)].to_vec();
                *position += part.len();
                Poll::Ready(Ok(part))
            }
            Reading::Slices(read, rest, pending) => {
                if rest.is_empty() {
                    return Poll::Ready(Ok(Vec::new()));
                }
                let end = rest.end.min(rest.start + CHUNK as u64);
                let reading = pending.get_or_insert_with(|| read(rest.start..end));
                let part = ready!(Pin::new(reading).poll(context));
                *pending = None;
                rest.start = end;
                Poll::Ready(part)
            }
            Reading::Disk(disk, pending) => {
                if let Some(disk) = disk.take() {
                    let file = self.file.clone();
                    *pending = Some(spawn_blocking(move || {
                        let mut opened = match disk {
                            Disk::Open(opened) => opened,
                            Disk::Closed => file.open_blocking()?,
                        };
                        let mut part = Vec::with_capacity(CHUNK);
                        // Fills the part, also from a file that comes over the
                        // network in small pieces.
                        (&mut opened)
                            .take(CHUNK as u64)
                            .read_to_end(&mut part)
                            .map_err(|error| io_error(&error))?;
                        Ok((opened, part))
                    }));
                }
                let reading = pending.as_mut().expect("the file is here or being read");
                let read = ready!(Pin::new(reading).poll(context));
                *pending = None;
                let (opened, part) = read?;
                *disk = Some(Disk::Open(opened));
                Poll::Ready(Ok(part))
            }
        }
    }
}

impl Stream for FileReader {
    type Item = Result<Vec<u8>, DeviceError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let part = ready!(self.poll_part(context));
        if part.as_ref().map_or(true, Vec::is_empty) {
            self.state = Reading::Finished;
        }
        Poll::Ready(match part {
            Ok(part) if part.is_empty() => None,
            part => Some(part),
        })
    }
}

impl fmt::Debug for FileReader {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("FileReader")
            .field(&self.file)
            .finish()
    }
}
