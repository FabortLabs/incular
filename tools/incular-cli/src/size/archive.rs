//! What is in an app's package: an `.apk`, `.aab` or `.ipa`, which are zip
//! files, or a folder.

use super::{program::is_program, report::Entry};
use anyhow::{Context, Result, bail};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use std::{
    fs,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
};

/// The bytes that `data` takes once compressed, as a download or an installer
/// would.
pub(super) fn compressed(data: &[u8]) -> u64 {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data).expect("a Vec takes every write");
    encoder.finish().expect("a Vec takes every write").len() as u64
}

/// A zip file, as far as its list of files goes. Phones' packages need no
/// more of the format: no encryption, no parts, and less than 4 GB.
#[derive(Debug)]
pub(super) struct Zip<'a> {
    bytes: &'a [u8],
    files: Vec<ZipFile>,
}

#[derive(Debug)]
struct ZipFile {
    entry: Entry,
    method: u16,
    /// Of the header before its data.
    offset: usize,
}

const STORED: u16 = 0;
const DEFLATED: u16 = 8;

impl<'a> Zip<'a> {
    /// Reads the list of files, or returns `None` for what isn't a zip file.
    pub fn open(bytes: &'a [u8]) -> Result<Option<Self>> {
        if !bytes.starts_with(b"PK\x03\x04") {
            return Ok(None);
        }
        let files = Self::list(bytes).context("the archive's list of files is damaged")?;
        Ok(Some(Self { bytes, files }))
    }

    fn list(bytes: &[u8]) -> Option<Vec<ZipFile>> {
        // The list's own place stands at the end, before a comment.
        let end = memchr::memmem::rfind(bytes, b"PK\x05\x06")?;
        let count = u16_at(bytes, end + 10)?;
        let mut at = u32_at(bytes, end + 16)?;
        let mut files = Vec::with_capacity(count.into());
        for _ in 0..count {
            let header = bytes.get(at..at + 46)?;
            if !header.starts_with(b"PK\x01\x02") {
                return None;
            }
            let name_length = usize::from(u16_at(header, 28)?);
            let rest = usize::from(u16_at(header, 30)?) + usize::from(u16_at(header, 32)?);
            let name = bytes.get(at + 46..at + 46 + name_length)?;
            let entry = Entry {
                path: String::from_utf8_lossy(name).into_owned(),
                size: u32_at(header, 24)? as u64,
                compressed: u32_at(header, 20)? as u64,
            };
            if !entry.path.ends_with('/') {
                files.push(ZipFile {
                    entry,
                    method: u16_at(header, 10)?,
                    offset: u32_at(header, 42)?,
                });
            }
            at += 46 + name_length + rest;
        }
        Some(files)
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.files.iter().map(|file| file.entry.clone()).collect()
    }

    /// The largest program or library in the archive, and its path there.
    pub fn program(&self) -> Result<Option<(String, Vec<u8>)>> {
        let mut files: Vec<_> = self
            .files
            .iter()
            .filter(|f| may_hold_program(&f.entry))
            .collect();
        files.sort_by_key(|file| std::cmp::Reverse(file.entry.size));
        for file in files {
            let bytes = self
                .read(file)
                .with_context(|| format!("cannot unpack {}", file.entry.path))?;
            if is_program(&bytes) {
                return Ok(Some((file.entry.path.clone(), bytes)));
            }
        }
        Ok(None)
    }

    fn read(&self, file: &ZipFile) -> Result<Vec<u8>> {
        let data = || {
            let name = usize::from(u16_at(self.bytes, file.offset + 26)?);
            let extra = usize::from(u16_at(self.bytes, file.offset + 28)?);
            let start = file.offset + 30 + name + extra;
            let length = usize::try_from(file.entry.compressed).ok()?;
            self.bytes.get(start..start.checked_add(length)?)
        };
        let data = data().context("its data is outside the archive")?;
        match file.method {
            STORED => Ok(data.to_vec()),
            DEFLATED => {
                let mut bytes = Vec::new();
                DeflateDecoder::new(data)
                    .take(file.entry.size)
                    .read_to_end(&mut bytes)?;
                Ok(bytes)
            }
            method => bail!("compression method {method} is unknown"),
        }
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

/// Programs have no extension on Apple's systems.
fn may_hold_program(entry: &Entry) -> bool {
    let extension = Path::new(&entry.path).extension();
    extension.is_none_or(|extension| {
        ["so", "wasm", "exe", "dylib"]
            .iter()
            .any(|known| extension == *known)
    })
}

/// A folder with a built app, such as a web app's or an `.app`.
#[derive(Debug)]
pub(super) struct Folder {
    root: PathBuf,
    /// With their paths under the root, `/` between the parts.
    files: Vec<(String, u64)>,
}

impl Folder {
    pub fn open(root: &Path) -> Result<Self> {
        let mut files = Vec::new();
        let mut dirs = vec![root.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            let entries =
                fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?;
            for entry in entries {
                let entry = entry?;
                // A link's target counts where it is.
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    dirs.push(entry.path());
                } else if kind.is_file() {
                    let path = entry.path();
                    let path = path.strip_prefix(root).expect("found under it");
                    files.push((crate::process::portable(path), entry.metadata()?.len()));
                }
            }
        }
        files.sort();
        Ok(Self {
            root: root.to_path_buf(),
            files,
        })
    }

    /// The files, with the sizes a server that compresses would send.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        self.files
            .iter()
            .map(|(path, size)| {
                Ok(Entry {
                    path: path.clone(),
                    size: *size,
                    compressed: compressed(&self.read(path)?).min(*size),
                })
            })
            .collect()
    }

    /// The largest program or library in the folder, and its path there.
    pub fn program(&self) -> Result<Option<(String, Vec<u8>)>> {
        let mut files: Vec<_> = self.files.iter().collect();
        files.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
        for (path, _) in files {
            let bytes = self.read(path)?;
            if is_program(&bytes) {
                return Ok(Some((path.clone(), bytes)));
            }
        }
        Ok(None)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>> {
        super::read(&self.root.join(path))
    }
}
