//! What the app asked of the phone's own interface around it.

use incular_config::ContentSensitivity;
use incular_platform::{
    ApplicationSwitcherDescription, DeviceOrientation, SystemUiMode, SystemUiOverlay,
    WindowOperation,
};

/// One change the shell makes to the system interface, in the order the app
/// asked for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemChromeCommand {
    /// The allowed rotations; none leaves them to the system.
    PreferredOrientations(Vec<DeviceOrientation>),
    UiMode(SystemUiMode),
    UiOverlays(Vec<SystemUiOverlay>),
    RestoreUiOverlays,
    SwitcherDescription(ApplicationSwitcherDescription),
    /// Whether screen sharing and screenshots may show the view.
    ContentSensitivity(ContentSensitivity),
}

impl SystemChromeCommand {
    /// The command of a window operation that concerns the system interface.
    pub(crate) fn from_operation(operation: WindowOperation) -> Option<Self> {
        Some(match operation {
            WindowOperation::SetPreferredOrientations(orientations) => {
                Self::PreferredOrientations(orientations)
            }
            WindowOperation::SetSystemUiMode(mode) => Self::UiMode(mode),
            WindowOperation::SetSystemUiOverlays(overlays) => Self::UiOverlays(overlays),
            WindowOperation::RestoreSystemUiOverlays => Self::RestoreUiOverlays,
            WindowOperation::SetSwitcherDescription(description) => {
                Self::SwitcherDescription(description)
            }
            WindowOperation::SetContentSensitivity(sensitivity) => {
                Self::ContentSensitivity(sensitivity)
            }
            _ => return None,
        })
    }
}
