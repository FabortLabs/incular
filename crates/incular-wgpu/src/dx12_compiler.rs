//! Picks DXC over FXC for the DX12 backend when wgpu would fall back to FXC.
//!
//! FXC takes 5–35 s per pipeline on Incular's shaders and compiles one at a
//! time, so a DX12 window's first frame could wait half a minute. DXC builds
//! the same pipelines in under a second each. wgpu tries a bundled DXC (the
//! `static-dxc` feature, which skips this module), then `dxcompiler.dll` on
//! the library search path, then FXC; this adds the Windows SDK's DXC
//! before that last step. The MSVC build tools Rust needs on Windows install
//! the SDK, so developer machines, where DX12 runs (DevTools, explicit
//! `dx12` builds), almost always have it.

use std::path::{Path, PathBuf};

/// Points an `Auto` compiler at the Windows SDK's DXC when no other DXC
/// would be found. `WGPU_DX12_COMPILER` and explicit choices are kept.
pub(crate) fn prefer_dxc(compiler: &mut wgpu::Dx12Compiler) {
    if !matches!(compiler, wgpu::Dx12Compiler::Auto) || searchable_dxc() {
        return;
    }
    if let Some(path) = sdk_dxc() {
        *compiler = wgpu::Dx12Compiler::DynamicDxc {
            dxc_path: path.to_string_lossy().into_owned(),
        };
    }
}

const DXC: &str = "dxcompiler.dll";

/// Whether `LoadLibrary("dxcompiler.dll")` would find one: next to the
/// executable or on `PATH` (the system directories ship none).
fn searchable_dxc() -> bool {
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH");
    beside_exe
        .into_iter()
        .chain(path.iter().flat_map(std::env::split_paths))
        .any(|dir| dir.join(DXC).is_file())
}

/// The newest Windows SDK's DXC for this architecture.
fn sdk_dxc() -> Option<PathBuf> {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "x64"
    };
    let root = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from)
        .join(r"Windows Kits\10\bin");
    std::fs::read_dir(root)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let version = sdk_version(entry.file_name().to_str()?)?;
            let dll = entry.path().join(arch).join(DXC);
            dll.is_file().then_some((version, dll))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, dll)| dll)
}

/// `10.0.26100.0` as comparable numbers.
fn sdk_version(name: &str) -> Option<[u32; 4]> {
    let mut parts = name.split('.').map(|part| part.parse().ok());
    let version = [
        parts.next()??,
        parts.next()??,
        parts.next()??,
        parts.next()??,
    ];
    parts.next().is_none().then_some(version)
}
