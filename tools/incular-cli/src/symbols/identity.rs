//! Identity is read from the linked image, never from a file name or version.
use anyhow::{Context, Result, bail};
use object::{BinaryFormat, Object, ObjectSegment};
use sha2::{Digest, Sha256};
use std::{fmt::Write as _, fs::File, io::Read, path::Path};

const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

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
            let id = file.build_id()?.context("ELF has no GNU build ID")?;
            (Format::Elf, format!("elf-{}", hex(id)))
        }
        BinaryFormat::MachO => {
            let uuid = file.mach_uuid()?.context("Mach-O has no UUID")?;
            (Format::MachO, format!("macho-{}", hex(&uuid)))
        }
        BinaryFormat::Pe => {
            let info = file
                .pdb_info()?
                .context("PE has no CodeView PDB GUID/age")?;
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
