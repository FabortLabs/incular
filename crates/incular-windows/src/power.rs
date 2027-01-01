//! Whether the computer runs on mains power.

use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// `ACLineStatus` of a computer that runs on its battery.
const OFFLINE: u8 = 0;

/// Also true where Windows does not know, as on a computer without a battery.
pub(super) fn is_charging() -> bool {
    let mut status = SYSTEM_POWER_STATUS {
        ACLineStatus: u8::MAX,
        BatteryFlag: 0,
        BatteryLifePercent: 0,
        SystemStatusFlag: 0,
        BatteryLifeTime: 0,
        BatteryFullLifeTime: 0,
    };
    // SAFETY: the pointer is to a live structure, which the call fills.
    let known = unsafe { GetSystemPowerStatus(&raw mut status) } != 0;
    !known || status.ACLineStatus != OFFLINE
}
