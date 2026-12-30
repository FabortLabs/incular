//! Which computers count as charging.

use incular_linux::power::is_charging_in;
use std::{fs, path::Path};

fn add(directory: &Path, name: &str, files: &[(&str, &str)]) {
    let supply = directory.join(name);
    fs::create_dir_all(&supply).unwrap();
    for (file, text) in files {
        fs::write(supply.join(file), format!("{text}\n")).unwrap();
    }
}

#[test]
fn a_laptop_charges_while_it_is_plugged_in() {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    assert!(is_charging_in(&directory.join("none")));
    assert!(is_charging_in(directory));
    add(
        directory,
        "hidpp_battery_0",
        &[("type", "Battery"), ("scope", "Device")],
    );
    assert!(is_charging_in(directory), "a mouse is no laptop");
    add(directory, "BAT0", &[("type", "Battery")]);
    assert!(!is_charging_in(directory));
    add(directory, "AC", &[("type", "Mains"), ("online", "0")]);
    assert!(!is_charging_in(directory));
    add(directory, "ucsi", &[("type", "USB"), ("online", "1")]);
    assert!(is_charging_in(directory));
}
