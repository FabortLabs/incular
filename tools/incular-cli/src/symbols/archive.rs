//! Local, immutable-by-build-ID symbol archives. Nothing is published with
//! the distributable image except Android's explicit Play symbol metadata.
use super::{
    identity::{self, Format, Identity},
    tools,
};
use anyhow::{Context, Result, bail};
use object::Object;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strip {
    Debug,
    Symbols,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    version: String,
    id: String,
    format: Format,
    base: u64,
    symbol: PathBuf,
    sha256: String,
    // PE requires a matching image and PDB beside it.
    image_sha256: Option<String>,
}

#[derive(Debug)]
pub struct Archive {
    directory: PathBuf,
    manifest: Manifest,
}

impl Archive {
    pub fn id(&self) -> &str {
        &self.manifest.id
    }
    pub fn version(&self) -> &str {
        &self.manifest.version
    }
    pub fn format(&self) -> Format {
        self.manifest.format
    }
    pub fn base(&self) -> u64 {
        self.manifest.base
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn symbol(&self) -> PathBuf {
        self.directory.join(&self.manifest.symbol)
    }
    pub fn executable(&self) -> PathBuf {
        if self.format() == Format::Pdb {
            self.directory.join("image.exe")
        } else {
            self.symbol()
        }
    }
}

pub fn segment(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 128
        || matches!(value, "." | "..")
        || value.starts_with('.')
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c))
    {
        bail!("invalid symbol archive version or name");
    }
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    if !fs::symlink_metadata(path)?.file_type().is_dir() {
        bail!(
            "symbol archive directory may not be a link: {}",
            path.display()
        );
    }
    Ok(())
}

fn member(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!("invalid symbol archive member");
    }
    let full = root.join(relative);
    let full_canonical = full.canonicalize()?;
    if !full_canonical.starts_with(root.canonicalize()?)
        || !fs::symlink_metadata(&full)?.file_type().is_file()
    {
        bail!("symbol archive member must be a regular file inside its archive");
    }
    Ok(full)
}

/// llvm-pdbutil reports the canonical GUID (rather than raw little-endian
/// CodeView bytes). Fail closed for tool/format/output errors.
fn pdb_id(path: &Path) -> Result<String> {
    let output = tools::output(
        Command::new(tools::tool("llvm-pdbutil"))
            .args(["dump", "-summary"])
            .arg(path),
    )?;
    if !output
        .lines()
        .any(|line| line.trim() == "Has Debug Info: true")
    {
        bail!("PDB has no full debug info");
    }
    let guid = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("GUID:"))
        .context("PDB has no GUID")?
        .trim()
        .trim_matches(['{', '}'])
        .replace('-', "")
        .to_ascii_lowercase();
    let age = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Age:"))
        .context("PDB has no age")?
        .trim()
        .parse::<u32>()?;
    let id = format!("pdb-{guid}-{age}");
    identity::validate_id(&id)?;
    Ok(id)
}

fn check_member(path: &Path, manifest: &Manifest) -> Result<()> {
    if identity::digest(path)? != manifest.sha256 {
        bail!("archived symbol checksum mismatch");
    }
    if manifest.format == Format::Pdb {
        if pdb_id(path)? != manifest.id {
            bail!("archived PDB GUID/age mismatch");
        }
    } else {
        let actual = identity::parse(&identity::image(path)?)?;
        if actual.id != manifest.id || actual.base != manifest.base {
            bail!("archived symbol build ID or image base mismatch");
        }
    }
    Ok(())
}

fn open(root: &Path, version: &str, id: &str) -> Result<Archive> {
    segment(version)?;
    let format = identity::validate_id(id)?;
    let version_dir = root.join(version);
    let dir = version_dir.join(id);
    for d in [&version_dir, &dir] {
        if !fs::symlink_metadata(d)?.file_type().is_dir() {
            bail!("symbol archive must not be a directory symlink");
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(member(&dir, Path::new("manifest.json"))?)?
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 64 * 1024 {
        bail!("symbol manifest too large");
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    if manifest.id != id || manifest.version != version || manifest.format != format {
        bail!("symbol manifest identity does not match the requested build");
    }
    check_member(&member(&dir, &manifest.symbol)?, &manifest)?;
    if manifest.format == Format::Pdb {
        let executable = member(&dir, Path::new("image.exe"))?;
        let checksum = identity::digest(&executable)?;
        let bytes = identity::image(&executable)?;
        let actual = identity::parse(&bytes)?;
        let file = object::File::parse(bytes.as_slice())?;
        let codeview = file
            .pdb_info()?
            .context("archive PE has no CodeView directory")?;
        if manifest.image_sha256.as_deref() != Some(checksum.as_str())
            || actual.id != id
            || actual.base != manifest.base
            || manifest.symbol.to_str().map(str::as_bytes) != Some(codeview.path())
        {
            bail!("archived PE/PDB pair mismatch");
        }
    }
    Ok(Archive {
        directory: dir,
        manifest,
    })
}

/// Select exactly one build ID. A version, when supplied, must match; never
/// choose the latest release or an arbitrary match when two versions differ.
pub fn find(root: &Path, version: Option<&str>, id: &str) -> Result<Archive> {
    identity::validate_id(id)?;
    if !fs::symlink_metadata(root)?.file_type().is_dir() {
        bail!("symbol archive root must not be a directory symlink");
    }
    if let Some(version) = version {
        return open(root, version, id)
            .with_context(|| format!("no valid symbols for {version}/{id}"));
    }
    let mut version = None;
    for entry in fs::read_dir(root).context("no symbol archives; build a release first")? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || !entry.path().join(id).exists() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid archive version"))?;
        segment(&name)?;
        if version.replace(name).is_some() {
            bail!("build ID {id} is archived under several versions; specify the version");
        }
    }
    open(
        root,
        &version.with_context(|| format!("no symbols for build ID {id}"))?,
        id,
    )
}

/// PDB paths embedded in a linked PE can be absolute. Only copy a verified
/// sibling PDB, and rewrite the *archived* image's CodeView path to a local
/// basename, so symbolization cannot accidentally open a newer build or a
/// network share from the original path. The shipped PE is unchanged.
fn archive_pdb(image: &Path, bytes: &[u8], id: &str, dir: &Path) -> Result<(PathBuf, String)> {
    let pe = object::File::parse(bytes)?;
    let info = pe.pdb_info()?.context("no PDB debug directory")?;
    let path = std::str::from_utf8(info.path()).context("non UTF-8 PDB path")?;
    let basename = path.rsplit(['/', '\\']).next().context("no PDB basename")?;
    segment(basename)?;
    let parent = image.parent().context("PE has no parent directory")?;
    let candidates = [
        image.with_file_name(basename),
        image.with_extension("pdb"),
        parent.join("deps").join(basename),
    ];
    let pdb = candidates.iter().find(|candidate| {
        // Cargo may copy a hashed PDB from deps/ to app.pdb. Never open the
        // absolute/UNC path embedded in the PE or a link to another tree.
        fs::symlink_metadata(candidate).is_ok_and(|m| m.file_type().is_file())
            && pdb_id(candidate).is_ok_and(|candidate_id| candidate_id == id)
    }).context("no matching CodeView GUID/age PDB beside the executable or in deps/; install llvm-pdbutil if missing")?;
    let relative = if path.len() >= "symbols.pdb".len() {
        "symbols.pdb"
    } else if path.len() >= 5 {
        "s.pdb"
    } else {
        "p"
    };
    if path.len() < relative.len() {
        bail!("empty PDB path in PE");
    }
    fs::copy(pdb, dir.join(relative))?;
    let offset = info
        .path()
        .as_ptr()
        .addr()
        .checked_sub(bytes.as_ptr().addr())
        .context("invalid CodeView path offset")?;
    let mut archived = bytes.to_vec();
    let range = archived
        .get_mut(offset..offset + path.len())
        .context("CodeView path out of bounds")?;
    range.fill(0);
    range[..relative.len()].copy_from_slice(relative.as_bytes());
    let executable = dir.join("image.exe");
    fs::write(&executable, &archived)?;
    if identity::parse(&archived)?.id != id {
        bail!("rewriting archived PDB path changed build identity");
    }
    Ok((relative.into(), identity::digest(&executable)?))
}

/// Extract symbols from a linked image and publish an archive atomically.
/// The original Cargo artifact never gets stripped or rewritten.
pub fn store(root: &Path, version: &str, image: &Path, objcopy: Option<&Path>) -> Result<Archive> {
    segment(version)?;
    let bytes = identity::image(image)?;
    let Identity { id, format, base } = identity::parse(&bytes)?;
    directory(root)?;
    let version_dir = root.join(version);
    directory(&version_dir)?;
    let dest = version_dir.join(&id);
    if dest.exists() {
        return open(root, version, &id);
    }
    let staging = tempfile::Builder::new()
        .prefix(".incoming-")
        .tempdir_in(&version_dir)?;
    let mut image_sha256 = None;
    let symbol: PathBuf = match format {
        Format::Elf => {
            drop(bytes);
            let symbol = PathBuf::from("symbols.debug");
            tools::output(
                Command::new(
                    objcopy
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| tools::tool("llvm-objcopy")),
                )
                .arg("--only-keep-debug")
                .arg(image)
                .arg(staging.path().join(&symbol)),
            )?;
            symbol
        }
        Format::MachO => {
            drop(bytes);
            let name = image
                .file_name()
                .and_then(|n| n.to_str())
                .context("invalid Mach-O file name")?;
            segment(name)?;
            let bundle = staging.path().join("symbols.dSYM");
            tools::output(
                Command::new(tools::tool("dsymutil"))
                    .arg(image)
                    .arg("-o")
                    .arg(&bundle),
            )?;
            PathBuf::from("symbols.dSYM/Contents/Resources/DWARF").join(name)
        }
        Format::Pdb => {
            let (path, digest) = archive_pdb(image, &bytes, &id, staging.path())?;
            drop(bytes);
            image_sha256 = Some(digest);
            path
        }
        Format::Wasm => {
            drop(bytes);
            let symbol = PathBuf::from("symbols.wasm");
            fs::copy(image, staging.path().join(&symbol))?;
            symbol
        }
    };
    let file = member(staging.path(), &symbol)?;
    match format {
        Format::Elf | Format::MachO => {
            let bytes = identity::image(&file)?;
            if !object::File::parse(bytes.as_slice())?.has_debug_symbols() {
                bail!(
                    "linked build has no DWARF debug information; cannot preserve readable symbols"
                );
            }
        }
        Format::Wasm => {
            super::report::wasm_names_for_image(&identity::image(&file)?)?;
        }
        Format::Pdb => {}
    }
    let manifest = Manifest {
        version: version.into(),
        id: id.clone(),
        format,
        base,
        symbol,
        sha256: identity::digest(&file)?,
        image_sha256,
    };
    check_member(&file, &manifest)?;
    let mut manifest_file = fs::File::create(staging.path().join("manifest.json"))?;
    manifest_file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    manifest_file.sync_all()?;
    // A nonempty existing destination cannot be replaced by directory rename.
    // If another builder already archived this ID verify its archive instead.
    match fs::rename(staging.path(), &dest) {
        Ok(()) => Ok(Archive {
            directory: dest,
            manifest,
        }),
        Err(_) if dest.is_dir() => open(root, version, &id),
        Err(error) => Err(error).context("cannot publish symbol archive"),
    }
}

/// Copy and strip the *shipped* image. Work in a temporary path, keep the
/// original file name, never clobber an existing different build.
pub fn stripped_copy(
    image: &Path,
    out: &Path,
    archive: &Archive,
    strip: Strip,
    objcopy: Option<&Path>,
) -> Result<PathBuf> {
    let name = image.file_name().context("image has no file name")?;
    directory(out)?;
    let version = out.join(archive.version());
    directory(&version)?;
    let build = version.join(archive.id());
    directory(&build)?;
    let destination = build.join(match strip {
        Strip::Debug => "debug-stripped",
        Strip::Symbols => "symbols-stripped",
    });
    directory(&destination)?;
    let target = destination.join(name);
    let staging = tempfile::Builder::new()
        .prefix(".image-")
        .tempfile_in(&destination)?;
    fs::copy(image, staging.path())?;
    let strip_flag = match strip {
        Strip::Debug => "--strip-debug",
        Strip::Symbols => "--strip-all",
    };
    match archive.format() {
        Format::Elf => {
            tools::output(
                Command::new(
                    objcopy
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| tools::tool("llvm-objcopy")),
                )
                .arg(strip_flag)
                .arg(staging.path()),
            )?;
        }
        Format::MachO => {
            tools::output(
                Command::new(tools::tool("llvm-strip"))
                    .arg(strip_flag)
                    .arg(staging.path()),
            )?;
            if cfg!(target_os = "macos") {
                tools::output(
                    Command::new("codesign")
                        .args(["--force", "--sign", "-", "--timestamp=none", "--identifier"])
                        .arg(name)
                        .arg(staging.path()),
                )?;
            }
        }
        // MSVC puts debug information in the separate PDB. Stripping the PE
        // debug directory would destroy its GUID/age; retain that directory.
        Format::Pdb => {}
        Format::Wasm => bail!("WebAssembly uses its post-bindgen name section"),
    }
    let actual = identity::parse(&identity::image(staging.path())?)?;
    if actual.id != archive.id() || actual.base != archive.base() {
        bail!("stripping changed the executable's build ID");
    }
    match staging.persist_noclobber(&target) {
        Ok(_) => Ok(target),
        Err(error) if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file()) => {
            if identity::digest(error.file.path())? == identity::digest(&target)? {
                Ok(target)
            } else {
                bail!("refusing to replace a different existing stripped image");
            }
        }
        Err(error) => Err(error).context("cannot publish stripped image"),
    }
}
