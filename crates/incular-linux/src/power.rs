//! Whether the computer runs on mains power, from what the kernel lists.

use std::{fs, path::Path};

/// Also true for a computer without a battery.
#[must_use]
pub fn is_charging() -> bool {
    is_charging_in(Path::new("/sys/class/power_supply"))
}

/// [`is_charging`] by the power supplies in `directory`.
#[must_use]
pub fn is_charging_in(directory: &Path) -> bool {
    let Ok(supplies) = fs::read_dir(directory) else {
        return true;
    };
    let mut has_battery = false;
    for supply in supplies.flatten() {
        let read = |name: &str| fs::read_to_string(supply.path().join(name)).unwrap_or_default();
        // A mouse or a headset has a battery too.
        if read("scope").trim() == "Device" {
            continue;
        }
        match read("type").trim() {
            "Battery" => has_battery = true,
            // Mains, USB and its kinds. 2 is online with a voltage of its own.
            _ if matches!(read("online").trim(), "1" | "2") => return true,
            _ => {}
        }
    }
    !has_battery
}
