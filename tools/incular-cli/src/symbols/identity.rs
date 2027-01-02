//! Identity is read from the linked image, never from a file name or version.
use anyhow::{Context, Result, bail};
use object::{BinaryFormat, Object, ObjectSegment};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

/// Absence of identity is different from a corrupt or mismatched identity.
/// It disables optional capture, never strict symbolization.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(super) struct MissingIdentity(pub &'static str);

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Elf,
    MachO,
    Pdb,
    Wasm,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub id: String,
    pub format: Format,
    /// Preferred image base for module-relative native crash PCs.
    pub base: u64,
}

pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn digest(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buf[..read]);
    }
}

/// Bounded image read, including a bound if the file grows during the read.
pub fn image(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > MAX_IMAGE_BYTES {
        bail!("symbol image must be a file of at most 512 MiB");
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        bail!("symbol image grew past 512 MiB");
    }
    Ok(bytes)
}

/// Native CodeView uses little endian for the first three UUID fields.
pub fn pdb_guid(mut bytes: [u8; 16]) -> String {
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    hex(&bytes)
}

/// Read MSF 7.0's directory and PDB information stream without an LLVM
/// subprocess or an allocation proportional to the declared PDB size.
/// The stream directory carries one block list per non-nil stream.
pub fn pdb_id(path: &Path) -> Result<String> {
    const MAGIC: &[u8; 32] = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0";
    const MAX_DIRECTORY: usize = 16 * 1024 * 1024;
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if !file.metadata()?.is_file() || length > MAX_IMAGE_BYTES {
        bail!("PDB must be a regular file of at most 512 MiB");
    }
    let mut header = [0; 56];
    file.read_exact(&mut header)?;
    if &header[..32] != MAGIC {
        bail!("unsupported PDB MSF header");
    }
    let word = |bytes: &[u8], offset: usize| -> Result<u32> {
        Ok(u32::from_le_bytes(
            bytes
                .get(offset..offset + 4)
                .context("truncated PDB stream directory")?
                .try_into()?,
        ))
    };
    let block_size = word(&header, 32)? as usize;
    let blocks = word(&header, 40)? as usize;
    let directory_size = word(&header, 44)? as usize;
    let block_map = word(&header, 52)? as usize;
    if !(512..=65536).contains(&block_size)
        || !block_size.is_power_of_two()
        || blocks < 2
        || (blocks as u64).checked_mul(block_size as u64) != Some(length)
        || !(4..=MAX_DIRECTORY).contains(&directory_size)
        || block_map == 0
        || block_map >= blocks
    {
        bail!("invalid PDB MSF block layout");
    }
    let directory_blocks = directory_size.div_ceil(block_size);
    if directory_blocks > block_size / 4 {
        bail!("PDB directory block map exceeds one block");
    }
    let mut read_block = |index: usize, output: &mut [u8]| -> Result<()> {
        if index == 0 || index >= blocks || output.len() > block_size {
            bail!("PDB block index out of bounds");
        }
        file.seek(SeekFrom::Start(index as u64 * block_size as u64))?;
        file.read_exact(output)?;
        Ok(())
    };
    let mut indices = vec![0; directory_blocks * 4];
    read_block(block_map, &mut indices)?;
    let mut directory = vec![0; directory_size];
    // The total block count is bounded by the actual file length above.
    // A bit vector avoids allocating a tree node for every stream block.
    let mut occupied = vec![false; blocks];
    occupied[block_map] = true;
    let mut claim = |index: usize| -> Result<()> {
        if index == 0 || index >= blocks || std::mem::replace(&mut occupied[index], true) {
            bail!("invalid or duplicate PDB block");
        }
        Ok(())
    };
    for (i, chunk) in directory.chunks_mut(block_size).enumerate() {
        let block = word(&indices, i * 4)? as usize;
        claim(block)?;
        read_block(block, chunk)?;
    }
    let streams = word(&directory, 0)? as usize;
    if streams < 4 || streams > (directory.len() - 4) / 4 {
        bail!("invalid PDB stream count");
    }
    let mut cursor = 4 + streams * 4;
    let mut info_block = None;
    let mut debug_info = false;
    for index in 0..streams {
        let size = word(&directory, 4 + index * 4)?;
        if size == u32::MAX {
            continue;
        }
        let count = (size as usize).div_ceil(block_size);
        if count > (directory.len() - cursor) / 4 || count > blocks {
            bail!("PDB stream block list exceeds directory");
        }
        for page in 0..count {
            let block = word(&directory, cursor + page * 4)? as usize;
            claim(block)?;
            if index == 1 && page == 0 && size >= 28 {
                info_block = Some(block);
            }
        }
        cursor += count * 4;
        if index == 3 && size >= 64 {
            debug_info = true;
        }
    }
    if cursor != directory.len() || !debug_info {
        bail!("PDB has no valid debug information stream");
    }
    let mut info = [0; 28];
    read_block(
        info_block.context("PDB has no information stream")?,
        &mut info,
    )?;
    // VC70 (20000404) and later info streams carry a full GUID. Older
    // PDB versions do not have the identity used by CodeView RSDS.
    if word(&info, 0)? < 20000404 {
        bail!("PDB predates GUID information");
    }
    let age = word(&info, 8)?;
    let guid = pdb_guid(info[12..28].try_into()?);
    let id = format!("pdb-{guid}-{age}");
    validate_id(&id)?;
    Ok(id)
}

pub fn parse(bytes: &[u8]) -> Result<Identity> {
    if bytes.starts_with(b"\0asm") {
        return Ok(Identity {
            id: format!("wasm-{}", hex(&Sha256::digest(bytes))),
            format: Format::Wasm,
            base: 0,
        });
    }
    let file = object::File::parse(bytes).context("unsupported executable image")?;
    let (format, id) = match file.format() {
        BinaryFormat::Elf => {
            let id = file.build_id()?.ok_or(MissingIdentity(
                "ELF has no GNU build ID; link with --build-id",
            ))?;
            (Format::Elf, format!("elf-{}", hex(id)))
        }
        BinaryFormat::MachO => {
            let uuid = file
                .mach_uuid()?
                .ok_or(MissingIdentity("Mach-O has no UUID"))?;
            (Format::MachO, format!("macho-{}", hex(&uuid)))
        }
        BinaryFormat::Pe => {
            let info = file.pdb_info()?.ok_or(MissingIdentity(
                "PE has no CodeView PDB GUID/age; use an MSVC PDB-producing target",
            ))?;
            (
                Format::Pdb,
                format!("pdb-{}-{}", pdb_guid(info.guid()), info.age()),
            )
        }
        _ => bail!("unsupported executable image format: {:?}", file.format()),
    };
    validate_id(&id)?;
    // Debug-only ELF files keep the original PT_LOAD virtual addresses
    // even if their file-backed bytes have been dropped. Mach-O dSYMs also
    // retain __TEXT's virtual address (without its original file bytes).
    let base = match format {
        Format::Pdb => file.relative_address_base(),
        Format::Elf => file
            .segments()
            .map(|segment| segment.address())
            .min()
            .unwrap_or(0),
        Format::MachO => file
            .segments()
            .find(|segment| segment.name().ok().flatten() == Some("__TEXT"))
            .context("Mach-O has no __TEXT segment")?
            .address(),
        Format::Wasm => 0,
    };
    Ok(Identity { format, id, base })
}

pub fn validate_id(id: &str) -> Result<Format> {
    let hex = |value: &str, len: usize| {
        value.len() == len
            && value
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    let Some((format, rest)) = id.split_once('-') else {
        bail!("build ID needs a format prefix (elf-, macho-, pdb-, wasm-)");
    };
    match format {
        "elf"
            if (8..=128).contains(&rest.len())
                && rest.len().is_multiple_of(2)
                && hex(rest, rest.len()) =>
        {
            Ok(Format::Elf)
        }
        "macho" if hex(rest, 32) => Ok(Format::MachO),
        "wasm" if hex(rest, 64) => Ok(Format::Wasm),
        "pdb" => {
            let (guid, age) = rest.split_once('-').context("PDB ID needs GUID and age")?;
            let age = age.parse::<u32>().context("invalid PDB age")?;
            if hex(guid, 32) && age != 0 && id == format!("pdb-{guid}-{age}") {
                Ok(Format::Pdb)
            } else {
                bail!("invalid PDB build ID");
            }
        }
        _ => bail!("invalid build ID"),
    }
}
