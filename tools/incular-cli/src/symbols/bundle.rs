//! Check the actual AAB, not the Gradle exit status. A missing or mismatched
//! native symbol archive must not be reported as a symbol-ready Play bundle.
use super::identity;
use anyhow::{Context, Result, bail};
use object::Object;
use std::{fs::File, io::Read, path::Path};
use zip::ZipArchive;

const MAX_LIBRARY: u64 = 512 * 1024 * 1024;

fn read(archive: &mut ZipArchive<File>, path: &str) -> Result<Vec<u8>> {
    let file = archive
        .by_name(path)
        .with_context(|| format!("AAB lacks {path}"))?;
    if !file.is_file() || file.size() > MAX_LIBRARY {
        bail!("invalid native AAB entry {path}");
    }
    let mut bytes = Vec::new();
    file.take(MAX_LIBRARY + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LIBRARY {
        bail!("native AAB entry exceeds 512 MiB");
    }
    Ok(bytes)
}

/// All AAB builds must have readable native entries with matching linked
/// identities whenever one was available. Only captured builds require
/// Play symbol metadata; a missing optional tool doesn't waive identity.
pub fn verify_outputs(
    path: &Path,
    library: &str,
    outputs: &[(String, Option<String>, bool)],
) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    for (abi, id, captured) in outputs {
        let image = read(&mut archive, &format!("base/lib/{abi}/{library}"))?;
        let binary = object::File::parse(image.as_slice())?;
        if binary.format() != object::BinaryFormat::Elf {
            bail!("AAB native image {abi} is not ELF");
        }
        if let Some(id) = id
            && identity::parse(&image)?.id != *id
        {
            bail!("AAB packaged native image {abi} does not match build {id}");
        }
        if !captured {
            continue;
        }
        let id = id.as_ref().context("captured AAB image has no build ID")?;
        if binary.has_debug_symbols() {
            bail!("AAB packaged native image {abi} is not the stripped expected build {id}");
        }
        let prefix =
            format!("BUNDLE-METADATA/com.android.tools.build.debugsymbols/{abi}/{library}");
        // AGP FULL emits a .dbg file (some toolchains name it .sym). Check
        // DWARF and the real build ID rather than trusting the extension.
        let candidates = [format!("{prefix}.dbg"), format!("{prefix}.sym"), prefix];
        let mut matches = candidates
            .iter()
            .filter(|candidate| archive.index_for_name(candidate).is_some());
        let entry = matches
            .next()
            .with_context(|| format!("AAB lacks Play native symbols for {abi}/{id}"))?;
        if matches.next().is_some() {
            bail!("AAB has ambiguous Play native symbols for {abi}/{id}");
        }
        let symbols = read(&mut archive, entry)?;
        if identity::parse(&symbols)?.id != *id
            || !object::File::parse(symbols.as_slice())?.has_debug_symbols()
        {
            bail!("AAB Play metadata {abi} has wrong build ID or no line information");
        }
    }
    Ok(())
}

pub fn verify(path: &Path, library: &str, ids: &[(String, String)]) -> Result<()> {
    let outputs = ids
        .iter()
        .map(|(abi, id)| (abi.clone(), Some(id.clone()), true))
        .collect::<Vec<_>>();
    verify_outputs(path, library, &outputs)
}
