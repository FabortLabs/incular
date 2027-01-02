//! Foreground gamepads, using the W3C standard positional mapping.
//! One UI-thread ticker serves all subscriptions and stops with the last one.
mod session;
pub use incular_platform::device::DeviceError;
pub use session::{Subscription, subscribe};

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_vendor = "apple", path = "apple.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_vendor = "apple",
        target_os = "windows",
        target_os = "linux",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;

/// W3C standard button indices. Faces are positions, not printed labels.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    LeftStick,
    RightStick,
    Up,
    Down,
    Left,
    Right,
    Home,
}
impl Button {
    pub const ALL: [Self; 17] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::Select,
        Self::Start,
        Self::LeftStick,
        Self::RightStick,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Home,
    ];
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    LeftX,
    LeftY,
    RightX,
    RightY,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PadId(u64);

/// None denotes a control the host cannot report, rather than a released
/// button or centered axis. Values are normalized but not dead-zoned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonState {
    pub value: f32,
    pub pressed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub id: PadId,
    pub name: String,
    pub buttons: [Option<ButtonState>; 17],
    pub axes: [Option<f32>; 4],
}
impl Pad {
    pub const fn button(&self, button: Button) -> Option<ButtonState> {
        self.buttons[button as usize]
    }
    pub const fn axis(&self, axis: Axis) -> Option<f32> {
        self.axes[axis as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Connected(PadId),
    Disconnected(PadId),
    Pressed(PadId, Button),
    Released(PadId, Button),
}
/// Snapshot and observed button transitions for this frame. A newly connected
/// pad or a resumed session establishes a baseline (no false press events).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub pads: Vec<Pad>,
    pub events: Vec<Event>,
    /// Devices the host exposes but cannot map to standard positions.
    pub unmapped: usize,
}

const MAX_PADS: usize = 32;
const MAX_NAME_BYTES: usize = 256;

/// Platform adapters and the fake backend use platform-local opaque keys.
#[derive(Clone, Debug)]
struct Sample {
    key: u64,
    name: String,
    buttons: [Option<ButtonState>; 17],
    axes: [Option<f32>; 4],
    // An event-driven host may first learn a held button without observing
    // the physical transition. Suppress an edge for just that sample.
    baseline_buttons: u32,
    observed_press: u32,
}
impl Sample {
    fn new(key: u64, name: String) -> Self {
        Self {
            key,
            name,
            buttons: [None; 17],
            axes: [None; 4],
            baseline_buttons: 0,
            observed_press: 0,
        }
    }
    fn sanitize(&mut self) {
        if self.name.len() > MAX_NAME_BYTES {
            self.name
                .truncate(self.name.floor_char_boundary(MAX_NAME_BYTES));
        }
        for value in &mut self.axes {
            *value = value.filter(|v| v.is_finite()).map(|v| v.clamp(-1., 1.));
        }
        for button in &mut self.buttons {
            *button = button.filter(|b| b.value.is_finite()).map(|b| ButtonState {
                value: b.value.clamp(0., 1.),
                pressed: b.pressed,
            });
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn digital(pressed: bool) -> Option<ButtonState> {
    Some(ButtonState {
        value: f32::from(pressed),
        pressed,
    })
}
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn analog(value: f32) -> Option<ButtonState> {
    Some(ButtonState {
        value,
        pressed: value >= 0.5,
    })
}

#[derive(Default)]
struct Samples {
    pads: Vec<Sample>,
    unmapped: usize,
}
trait Backend {
    fn poll(&mut self) -> Result<Samples, DeviceError>;
    fn suspend(&mut self) {}
}

/// A deterministic backend for tests and examples. Its lifetime belongs to
/// the fake instance; it never overrides the application's real controllers.
pub mod fake;
