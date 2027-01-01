//! `cargo incular devices`: where `cargo incular run android`, `run ios` and
//! `run web` can start an app.

use crate::{android, config::Abi, process, web};
use anyhow::Result;
use std::process::Command;

/// Prints the Android devices and emulators `adb` sees, the booted iOS
/// simulators and the browser.
pub fn list() -> Result<()> {
    println!("Android (run android --device <serial>)");
    match android::Sdk::find() {
        Err(error) => println!("  no Android SDK: {error:#}"),
        Ok(sdk) => {
            let adb = sdk.adb();
            let listing = process::output(Command::new(&adb).arg("devices"))?;
            let listing = String::from_utf8_lossy(&listing.stdout);
            let devices = android::devices(&listing);
            if devices.is_empty() {
                println!(
                    "  none connected: start an emulator or plug in a phone with USB debugging on"
                );
            }
            for (serial, state) in devices {
                if state != "device" {
                    println!("  {serial}  {state}");
                    continue;
                }
                let property = |name: &str| {
                    process::probe(
                        Command::new(&adb).args(["-s", serial, "shell", "getprop", name]),
                    )
                    .map(|value| value.trim().to_owned())
                    .unwrap_or_default()
                };
                let model = property("ro.product.model");
                let abis = property("ro.product.cpu.abilist");
                let abi = abis
                    .split(',')
                    .find_map(Abi::from_name)
                    .map_or("no ABI Incular builds", Abi::name);
                println!("  {serial}  {model}  {abi}");
            }
        }
    }
    println!("\nWeb (run web opens the app in your browser)");
    match web::browser::chrome() {
        Some(chrome) => println!("  {} takes the pictures of --screenshot", chrome.display()),
        None => println!("  no Chrome or Edge found, which --screenshot needs"),
    }
    println!("\niOS simulators (run ios starts the app on the booted one)");
    if !cfg!(target_os = "macos") {
        println!("  macOS with Xcode only");
        return Ok(());
    }
    match process::probe(Command::new("xcrun").args(["simctl", "list", "devices", "booted"])) {
        None => println!(
            "  `xcrun simctl` failed: install Xcode and run `sudo xcode-select -s /Applications/Xcode.app`"
        ),
        Some(listing) => {
            let booted: Vec<&str> = listing
                .lines()
                .map(str::trim)
                .filter(|line| line.contains("(Booted)"))
                .collect();
            if booted.is_empty() {
                println!(
                    "  none booted: `open -a Simulator`, or `xcrun simctl boot \"iPhone 16\"`"
                );
            }
            for simulator in booted {
                println!("  {simulator}");
            }
        }
    }
    Ok(())
}
