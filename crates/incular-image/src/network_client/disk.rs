//! Downloaded pictures kept on disk between launches.
//!
//! One file holds one response: the picture's bytes, then what the cache
//! knows about it, then a checksum of both. The file can so be written while
//! the picture arrives, and a damaged or half-written one is only a miss.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"incimg01";
const EXTENSION: &str = "img";
const PART: &str = "part";
/// Checksum, length of the notes, magic.
const FOOTER: usize = 32 + 4 + MAGIC.len();
/// Reading a picture marks it as used at most this often.
const TOUCH: Duration = Duration::from_secs(60 * 60);
/// A download that is still unfinished after this long was abandoned.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);
/// After this many single deletions, one entry stands for all of them.
const MOST_EVICTED: usize = 1024;

static NEXT_PART: AtomicU64 = AtomicU64::new(0);

/// The name of a request's file. It covers every header, so that a response
/// to one user's credentials is never shown for another's, and it reveals
/// neither the address nor the headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    pub fn new<'a>(uri: &str, headers: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut digest = Sha256::new();
        let mut add = |text: &str| {
            digest.update((text.len() as u64).to_le_bytes());
            digest.update(text.as_bytes());
        };
        add(uri);
        for (name, value) in headers {
            add(&name.to_ascii_lowercase());
            add(value);
        }
        let digest = digest.finalize();
        Self(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// The name of an address alone.
    pub fn of_address(uri: &str) -> String {
        Self::new(uri, []).0
    }
}

/// What the cache knows about a stored response.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// Seconds since 1970 until which it is shown without asking.
    pub fresh_until: u64,
    /// For how many seconds it was fresh, which a server that confirms it
    /// need not repeat.
    pub lifetime: u64,
    /// Never show it stale, not even offline.
    pub must_revalidate: bool,
    /// The [`Key::of_address`] that the redirects ended at. The validators
    /// mean something only there.
    pub source: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Notes {
    pub fn is_fresh(&self, now: SystemTime) -> bool {
        seconds(now) < self.fresh_until
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(self.fresh_until.to_le_bytes());
        out.extend(self.lifetime.to_le_bytes());
        out.push(u8::from(self.must_revalidate));
        for text in [
            Some(&self.source),
            self.etag.as_ref(),
            self.last_modified.as_ref(),
        ] {
            // An absent validator and an empty one both mean none.
            let text = text.map(String::as_str).unwrap_or_default();
            out.extend((text.len() as u32).to_le_bytes());
            out.extend(text.as_bytes());
        }
        out
    }

    fn decode(mut bytes: &[u8]) -> Option<Self> {
        let mut take = |len: usize| {
            let (head, tail) = bytes.split_at_checked(len)?;
            bytes = tail;
            Some(head)
        };
        let fresh_until = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let lifetime = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let must_revalidate = take(1)? != [0];
        let mut text = || {
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?);
            let text = std::str::from_utf8(take(len as usize)?).ok()?;
            Some((!text.is_empty()).then(|| text.to_owned()))
        };
        Some(Self {
            fresh_until,
            lifetime,
            must_revalidate,
            source: text()?.unwrap_or_default(),
            etag: text()?,
            last_modified: text()?,
        })
    }
}

/// Seconds since 1970.
pub fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A stored response whose checksum matched.
pub struct Stored {
    pub body: Vec<u8>,
    pub notes: Notes,
}

/// A directory of stored responses with a limit on its size. The least
/// recently shown go first. Every failure to read or write is a miss: a full
/// or read-only disk costs downloads, never a picture.
pub struct DiskCache {
    directory: PathBuf,
    max_bytes: u64,
    /// Counts what was deleted on request. A picture that was asked for
    /// before is not stored any more: it may be what the application wanted
    /// gone. Read without the lock, which a busy disk can hold for long.
    generation: AtomicU64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The size of the directory, once it has been measured.
    used: Option<u64>,
    /// The generation that deleted everything.
    cleared: u64,
    /// The generations that deleted one file each since then.
    evicted: HashMap<PathBuf, u64>,
}

impl State {
    fn may_store(&self, file: &Path, since: u64) -> bool {
        since >= self.cleared
            && self
                .evicted
                .get(file)
                .is_none_or(|evicted| since >= *evicted)
    }
}

impl DiskCache {
    pub fn new(directory: PathBuf, max_bytes: u64) -> Self {
        Self {
            directory,
            max_bytes,
            generation: AtomicU64::new(0),
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take this when a picture is asked for, for [`Self::write`].
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Call it with the lock.
    fn next_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn path(&self, key: &Key) -> PathBuf {
        self.directory.join(&key.0).with_extension(EXTENSION)
    }

    pub fn read(&self, key: &Key) -> Option<Stored> {
        let path = self.path(key);
        let mut file = File::open(&path).ok()?;
        let metadata = file.metadata().ok()?;
        let stored = (metadata.len() <= self.max_bytes)
            .then(|| read_entry(&mut file, metadata.len()))
            .flatten();
        drop(file);
        if stored.is_none() {
            let _ = fs::remove_file(&path);
            return None;
        }
        let used_lately = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|since| since < TOUCH);
        if !used_lately && let Ok(file) = OpenOptions::new().append(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        stored
    }

    /// Starts to store the response to a request from `generation`.
    /// `None` when the disk refuses.
    pub fn write(self: &Arc<Self>, key: &Key, generation: u64) -> Option<Writing> {
        create_private_directory(&self.directory).ok()?;
        let number = NEXT_PART.fetch_add(1, Ordering::Relaxed);
        let part = self
            .directory
            .join(format!("{}-{}-{number}", key.0, std::process::id()))
            .with_extension(PART);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .ok()?;
        Some(Writing {
            cache: self.clone(),
            generation,
            target: self.path(key),
            part: Part(part),
            file,
            digest: Sha256::new(),
            written: 0,
        })
    }

    /// Replaces the notes of a stored response after the server confirmed it.
    pub fn refresh(&self, key: &Key, stored: &Stored, notes: &Notes) {
        let path = self.path(key);
        let write = || -> io::Result<()> {
            let mut file = OpenOptions::new().write(true).open(&path)?;
            let mut digest = Sha256::new();
            digest.update(&stored.body);
            file.seek(SeekFrom::Start(stored.body.len() as u64))?;
            let tail = tail(notes, digest);
            file.write_all(&tail)?;
            file.set_len((stored.body.len() + tail.len()) as u64)
        };
        if write().is_err() {
            let _ = fs::remove_file(&path);
        }
    }

    /// Deletes one response.
    pub fn remove(&self, key: &Key) {
        let _ = fs::remove_file(self.path(key));
    }

    /// Deletes one response, and lets no request until now store it again.
    pub fn evict(&self, key: &Key) {
        let mut state = self.lock();
        let generation = self.next_generation();
        if state.evicted.len() == MOST_EVICTED {
            // Storing too little is safe, and this stays small.
            state.evicted.clear();
            state.cleared = generation;
        }
        state.evicted.insert(self.path(key), generation);
        self.remove(key);
    }

    /// Deletes every response, and lets no request until now store one.
    pub fn clear(&self) {
        let mut state = self.lock();
        state.cleared = self.next_generation();
        state.evicted.clear();
        for entry in self.entries() {
            let _ = fs::remove_file(entry.path);
        }
        state.used = None;
    }

    /// Counts a new file, and deletes the oldest once there are too many.
    fn grown(&self, state: &mut State, bytes: u64) {
        // The first measure already sees the new file.
        let total = match state.used {
            Some(used) => used.saturating_add(bytes),
            None => self.entries().iter().map(|entry| entry.bytes).sum(),
        };
        state.used = Some(if total > self.max_bytes {
            self.trim()
        } else {
            total
        });
    }

    /// Deletes down to nine tenths of the limit, so that a full cache does
    /// not list its directory for every picture. Returns what is left.
    fn trim(&self) -> u64 {
        let mut entries = self.entries();
        entries.sort_unstable_by_key(|entry| entry.used);
        let mut total: u64 = entries.iter().map(|entry| entry.bytes).sum();
        for entry in entries {
            if total <= self.max_bytes / 10 * 9 {
                break;
            }
            if fs::remove_file(&entry.path).is_ok() {
                total -= entry.bytes;
            }
        }
        total
    }

    /// The stored responses. Deletes downloads that a crash left behind.
    fn entries(&self) -> Vec<Entry> {
        let Ok(files) = fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        files
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let metadata = file.metadata().ok()?;
                let used = metadata.modified().unwrap_or(UNIX_EPOCH);
                match path.extension()?.to_str()? {
                    EXTENSION => Some(Entry {
                        path,
                        bytes: metadata.len(),
                        used,
                    }),
                    PART => {
                        if used.elapsed().is_ok_and(|age| age > ABANDONED) {
                            let _ = fs::remove_file(&path);
                        }
                        None
                    }
                    // Not ours.
                    _ => None,
                }
            })
            .collect()
    }
}

struct Entry {
    path: PathBuf,
    bytes: u64,
    used: SystemTime,
}

fn read_entry(file: &mut File, len: u64) -> Option<Stored> {
    let len = usize::try_from(len).ok()?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).ok()?;
    file.read_to_end(&mut bytes).ok()?;
    let (rest, footer) = bytes.split_at_checked(bytes.len().checked_sub(FOOTER)?)?;
    let (checksum, footer) = footer.split_at(32);
    let (notes_len, magic) = footer.split_at(4);
    if magic != MAGIC || Sha256::digest(rest).as_slice() != checksum {
        return None;
    }
    let notes_len = u32::from_le_bytes(notes_len.try_into().ok()?) as usize;
    let body_len = rest.len().checked_sub(notes_len)?;
    let notes = Notes::decode(&rest[body_len..])?;
    bytes.truncate(body_len);
    Some(Stored { body: bytes, notes })
}

/// What follows the picture in its file. `digest` has seen the picture.
fn tail(notes: &Notes, mut digest: Sha256) -> Vec<u8> {
    let mut tail = notes.encode();
    let len = (tail.len() as u32).to_le_bytes();
    digest.update(&tail);
    tail.extend_from_slice(digest.finalize().as_slice());
    tail.extend(len);
    tail.extend(MAGIC);
    tail
}

/// The pictures may be private, so other users of the computer cannot list
/// or read them.
fn create_private_directory(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

/// An unfinished file, deleted unless it is renamed.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A response on its way to the disk. Dropping it stores nothing.
pub struct Writing {
    cache: Arc<DiskCache>,
    generation: u64,
    target: PathBuf,
    // Declared before `part`: Windows deletes only closed files.
    file: File,
    part: Part,
    digest: Sha256,
    written: u64,
}

impl Writing {
    /// Adds bytes. After `false` the response cannot be stored.
    #[must_use]
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        self.written += bytes.len() as u64;
        self.digest.update(bytes);
        self.written <= self.cache.max_bytes && self.file.write_all(bytes).is_ok()
    }

    /// Puts the whole response in place, unless it was deleted since its
    /// request.
    pub fn finish(self, notes: &Notes) {
        let Self {
            cache,
            generation,
            target,
            mut file,
            part,
            digest,
            written,
        } = self;
        let tail = tail(notes, digest);
        let complete = file.write_all(&tail).is_ok();
        drop(file);
        let mut state = cache.lock();
        if complete && state.may_store(&target, generation) && fs::rename(&part.0, target).is_ok() {
            cache.grown(&mut state, written + tail.len() as u64);
        }
    }
}
