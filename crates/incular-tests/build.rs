//! Mirrors the build facts of crates whose tests depend on them.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    println!("cargo::rustc-check-cfg=cfg(incular_d3d11)");
    println!("cargo::rustc-check-cfg=cfg(incular_runtime_fxc)");
    // `incular-wgpu` decides whether it runs on native Direct3D 11; its tests
    // gate on the same `incular_d3d11` cfg.
    if env::var("DEP_INCULAR_WGPU_D3D11").as_deref() == Ok("1") {
        println!("cargo::rustc-cfg=incular_d3d11");
    }
    // `incular-wgpu`'s tests mount `src/built_in_shaders.rs`, which includes
    // the shader IR its build script generated through `env!("OUT_DIR")`.
    // Copy that output here so the same paths resolve in this crate.
    let generated = PathBuf::from(
        env::var_os("DEP_INCULAR_WGPU_OUT_DIR")
            .expect("incular-wgpu publishes its OUT_DIR through `links` metadata"),
    );
    println!("cargo::rerun-if-changed={}", generated.display());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR"));
    copy_files(&generated, &out_dir);
}

fn copy_files(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).expect("incular-wgpu's OUT_DIR") {
        let path = entry.expect("OUT_DIR entry").path();
        if path.is_file() {
            fs::copy(&path, to.join(path.file_name().expect("file name")))
                .expect("copy generated shader");
        }
    }
}
