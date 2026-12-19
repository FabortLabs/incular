//! Sets `incular_host_segmentation` where words and line breaks in scripts
//! written without spaces come from the platform: Windows, Apple's platforms
//! and Android, unless the `bundled-dictionaries` feature links ICU4X's
//! dictionaries. Keep the target list in step with `Cargo.toml`.

use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(incular_host_segmentation)");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let vendor = env::var("CARGO_CFG_TARGET_VENDOR").unwrap_or_default();
    let host = os == "windows" || os == "android" || vendor == "apple";
    if host && env::var_os("CARGO_FEATURE_BUNDLED_DICTIONARIES").is_none() {
        println!("cargo::rustc-cfg=incular_host_segmentation");
    }
}
