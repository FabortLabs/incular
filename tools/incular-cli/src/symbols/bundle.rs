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

pub fn verify(path: &Path, library: &str, ids: &[(String, String)]) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    for (abi, id) in ids {
        let image = read(&mut archive, &format!("base/lib/{abi}/{library}"))?;
        if identity::parse(&image)?.id != *id
            || object::File::parse(image.as_slice())?.has_debug_symbols()
        {
            bail!("AAB packaged native image {abi} is not the stripped expected build {id}");
        }
        let prefix =
            format!("BUNDLE-METADATA/com.android.tools.build.debugsymbols/{abi}/{library}");
        // AGP FULL emits a .dbg file (some toolchains name it .sym). Check
        // DWARF and the real build ID rather than trusting the extension.
        let candidates = [format!("{prefix}.dbg"), format!("{prefix}.sym"), prefix];
        let entry = candidates
            .iter()
            .find(|candidate| archive.index_for_name(candidate).is_some())
            .with_context(|| format!("AAB lacks Play native symbols for {abi}/{id}"))?;
        let symbols = read(&mut archive, entry)?;
        if identity::parse(&symbols)?.id != *id
            || !object::File::parse(symbols.as_slice())?.has_debug_symbols()
        {
            bail!("AAB Play metadata {abi} has wrong build ID or no full debug information");
        }
    }
    Ok(())
}
