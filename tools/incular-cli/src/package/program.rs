//! What an executable's first bytes say it runs on. Cargo's settings may name
//! another target than this computer, so the program itself is asked.

use anyhow::{Context, Result, bail};
use std::path::Path;

/// The system and processor of a program, as `std::env::consts` names them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Platform {
    pub os: &'static str,
    pub arch: &'static str,
}

/// Reads an executable's or a library's header.
#[must_use]
pub fn platform(program: &[u8]) -> Option<Platform> {
    let bytes = |start: usize, length: usize| program.get(start..start.checked_add(length)?);
    let u16_at = |start| Some(u16::from_le_bytes(bytes(start, 2)?.try_into().ok()?));
    let u32_at = |start| Some(u32::from_le_bytes(bytes(start, 4)?.try_into().ok()?));
    let (os, arch) = if program.starts_with(b"\x7fELF") {
        let arch = match u16_at(18)? {
            62 => "x86_64",
            183 => "aarch64",
            3 => "x86",
            _ => return None,
        };
        ("linux", arch)
    } else if program.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) {
        let arch = match u32_at(4)? {
            0x0100_0007 => "x86_64",
            0x0100_000c => "aarch64",
            _ => return None,
        };
        ("macos", arch)
    } else if program.starts_with(b"MZ") {
        let header = usize::try_from(u32_at(0x3c)?).ok()?;
        if bytes(header, 4)? != b"PE\0\0" {
            return None;
        }
        let arch = match u16_at(header.checked_add(4)?)? {
            0x8664 => "x86_64",
            0xaa64 => "aarch64",
            0x14c => "x86",
            _ => return None,
        };
        ("windows", arch)
    } else {
        return None;
    };
    Some(Platform { os, arch })
}

/// The processor `executable` is for, when that is a program for `os`.
pub(super) fn arch_for(executable: &Path, os: &str) -> Result<&'static str> {
    let program = std::fs::read(executable)
        .with_context(|| format!("cannot read {}", executable.display()))?;
    let shown = executable.display();
    match platform(&program) {
        Some(platform) if platform.os == os => Ok(platform.arch),
        Some(platform) => bail!(
            "{shown} is a program for {}, not {os}: build.target in Cargo's settings, or \
             CARGO_BUILD_TARGET, names another system",
            platform.os
        ),
        None => bail!("{shown} is not a program that installers are made for"),
    }
}
