//! Flutter-shaped motion packets for a host that embeds Android views.

use std::fmt;

use incular_core::{Offset, PointerContactMetadata, PointerDeviceKind, PointerPhase};

use crate::PlatformViewPointerEvent;

/// One logical pointer sample from the framework side of an Android view.
/// Adapter packet flags describe samples split from one native MotionEvent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AndroidViewPointerSample {
    pub event: PlatformViewPointerEvent,
    pub time_ms: u64,
    pub contact: PointerContactMetadata,
    pub platform_data: u64,
    pub motion_event_id: u64,
}

impl AndroidViewPointerSample {
    #[must_use]
    pub const fn new(event: PlatformViewPointerEvent, time_ms: u64) -> Self {
        Self {
            event,
            time_ms,
            contact: PointerContactMetadata::DEFAULT,
            platform_data: 0,
            motion_event_id: event.embedder_id,
        }
    }
}

/// Android MotionEvent's pointer properties and coordinates in the same
/// slot. Keeping them together prevents the adapter from mismatching arrays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AndroidMotionPointer {
    pub id: u32,
    pub tool_type: u32,
    pub position: Offset,
    pub orientation: f32,
    pub pressure: f32,
    pub size: f32,
    pub tool_major: f32,
    pub tool_minor: f32,
    pub touch_major: f32,
    pub touch_minor: f32,
}

/// The identity and tool fields of one Android motion pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AndroidPointerProperties {
    pub id: u32,
    pub tool_type: u32,
}

impl fmt::Display for AndroidPointerProperties {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AndroidPointerProperties(id: {}, toolType: {})",
            self.id, self.tool_type
        )
    }
}

/// The coordinate fields of an Android motion pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AndroidPointerCoords {
    pub orientation: f32,
    pub pressure: f32,
    pub size: f32,
    pub tool_major: f32,
    pub tool_minor: f32,
    pub touch_major: f32,
    pub touch_minor: f32,
    pub x: f32,
    pub y: f32,
}

impl fmt::Display for AndroidPointerCoords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AndroidPointerCoords(orientation: {}, pressure: {}, size: {}, toolMajor: {}, \
             toolMinor: {}, touchMajor: {}, touchMinor: {}, x: {}, y: {})",
            MotionDecimal(self.orientation),
            MotionDecimal(self.pressure),
            MotionDecimal(self.size),
            MotionDecimal(self.tool_major),
            MotionDecimal(self.tool_minor),
            MotionDecimal(self.touch_major),
            MotionDecimal(self.touch_minor),
            MotionDecimal(self.x),
            MotionDecimal(self.y),
        )
    }
}

impl AndroidMotionPointer {
    #[must_use]
    pub const fn properties(&self) -> AndroidPointerProperties {
        AndroidPointerProperties {
            id: self.id,
            tool_type: self.tool_type,
        }
    }

    #[must_use]
    pub const fn coords(&self) -> AndroidPointerCoords {
        AndroidPointerCoords {
            orientation: self.orientation,
            pressure: self.pressure,
            size: self.size,
            tool_major: self.tool_major,
            tool_minor: self.tool_minor,
            touch_major: self.touch_major,
            touch_minor: self.touch_minor,
            x: self.position.x,
            y: self.position.y,
        }
    }
}

struct MotionDecimal(f32);

impl fmt::Display for MotionDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0;
        if value.is_nan() {
            return f.write_str("NaN");
        }
        if value.is_infinite() {
            return f.write_str(if value.is_sign_negative() {
                "-Infinity"
            } else {
                "Infinity"
            });
        }
        let magnitude = value.abs();
        if magnitude != 0. && !(1e-6..1e21).contains(&magnitude) {
            // Dart uses an explicit plus sign for positive exponents.
            let scientific = format!("{value:e}");
            if let Some((mantissa, exponent)) = scientific.split_once('e')
                && !exponent.starts_with('-')
            {
                return write!(f, "{mantissa}e+{exponent}");
            }
            return f.write_str(&scientific);
        }
        if value.fract() == 0. {
            write!(f, "{value}.0")
        } else {
            write!(f, "{value}")
        }
    }
}

fn write_motion_list<T: fmt::Display>(
    f: &mut fmt::Formatter<'_>,
    entries: impl IntoIterator<Item = T>,
) -> fmt::Result {
    f.write_str("[")?;
    for (index, entry) in entries.into_iter().enumerate() {
        if index != 0 {
            f.write_str(", ")?;
        }
        write!(f, "{entry}")?;
    }
    f.write_str("]")
}

/// A complete MotionEvent payload for a single embedded Android view.
#[derive(Clone, Debug, PartialEq)]
pub struct AndroidViewMotionEvent {
    pub down_time_ms: u64,
    pub event_time_ms: u64,
    /// Android's action code with the action pointer index packed above it.
    pub action: u32,
    pub pointers: Vec<AndroidMotionPointer>,
    pub source: u32,
    pub motion_event_id: u64,
    pub meta_state: u32,
    pub button_state: u32,
    pub x_precision: f32,
    pub y_precision: f32,
    pub device_id: i32,
    pub edge_flags: u32,
    pub flags: u32,
}

impl fmt::Display for AndroidViewMotionEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AndroidPointerEvent(downTime: {}, eventTime: {}, action: {}, pointerCount: {}, pointerProperties: ",
            self.down_time_ms,
            self.event_time_ms,
            self.action,
            self.pointers.len(),
        )?;
        write_motion_list(
            f,
            self.pointers.iter().map(AndroidMotionPointer::properties),
        )?;
        f.write_str(", pointerCoords: ")?;
        write_motion_list(f, self.pointers.iter().map(AndroidMotionPointer::coords))?;
        write!(
            f,
            ", metaState: {}, buttonState: {}, xPrecision: {}, yPrecision: {}, deviceId: {}, \
             edgeFlags: {}, source: {}, flags: {}, motionEventId: {})",
            self.meta_state,
            self.button_state,
            MotionDecimal(self.x_precision),
            MotionDecimal(self.y_precision),
            self.device_id,
            self.edge_flags,
            self.source,
            self.flags,
            self.motion_event_id,
        )
    }
}

impl AndroidViewMotionEvent {
    pub const ACTION_DOWN: u32 = 0;
    pub const ACTION_UP: u32 = 1;
    pub const ACTION_MOVE: u32 = 2;
    pub const ACTION_CANCEL: u32 = 3;
    pub const ACTION_POINTER_DOWN: u32 = 5;
    pub const ACTION_POINTER_UP: u32 = 6;

    #[must_use]
    pub const fn pointer_action(index: u32, action: u32) -> u32 {
        (index << 8) | action
    }
}

struct Contact {
    framework_id: u64,
    pointer: AndroidMotionPointer,
}

/// Converts framework-side pointer samples into Android platform-view
/// packets. Keep one converter per embedded view, not per pointer.
#[derive(Default)]
pub struct AndroidViewMotionEventConverter {
    // Native pointer IDs are the slot indices. Lowest vacant IDs are
    // reused; iteration already has the required packet order.
    contacts: Vec<Option<Contact>>,
    down_time_ms: Option<u64>,
    active_count: usize,
}

impl AndroidViewMotionEventConverter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns at most one native packet. Split native moves update every
    /// contact's coordinates but only the last ordered sample sends a packet.
    pub fn push(&mut self, sample: AndroidViewPointerSample) -> Option<AndroidViewMotionEvent> {
        let event = sample.event;
        let existing = self.contacts.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|contact| contact.framework_id == event.pointer)
        });
        let index = match event.phase {
            PointerPhase::Down if existing.is_none() => {
                if self.active_count == 0 {
                    self.down_time_ms = Some(sample.time_ms);
                }
                let index = self
                    .contacts
                    .iter()
                    .position(Option::is_none)
                    .unwrap_or(self.contacts.len());
                if index == self.contacts.len() {
                    self.contacts.push(None);
                }
                self.active_count += 1;
                let (tool_type, _) = android_source(event.kind);
                self.contacts[index] = Some(Contact {
                    framework_id: event.pointer,
                    pointer: pointer_for(index as u32, tool_type, sample),
                });
                index
            }
            PointerPhase::Move | PointerPhase::Up | PointerPhase::Cancel => {
                let index = existing?;
                let contact = self.contacts[index].as_mut().expect("tracked pointer slot");
                contact.pointer =
                    pointer_for(contact.pointer.id, contact.pointer.tool_type, sample);
                index
            }
            _ => return None,
        };
        let order_index = self.contacts[..index].iter().flatten().count();
        let data_flag = sample.platform_data & 0xff;
        let send = match data_flag {
            1 => false, // Synthetic sample from a native batch.
            2 => order_index
                .checked_add(1)
                .is_some_and(|last| last as u64 == sample.platform_data >> 8),
            _ => true,
        };
        use AndroidViewMotionEvent as Motion;
        let result = send.then(|| {
            let action = match event.phase {
                PointerPhase::Down if self.active_count == 1 => Motion::ACTION_DOWN,
                PointerPhase::Up if self.active_count == 1 => Motion::ACTION_UP,
                PointerPhase::Down => {
                    Motion::pointer_action(order_index as u32, Motion::ACTION_POINTER_DOWN)
                }
                PointerPhase::Up => {
                    Motion::pointer_action(order_index as u32, Motion::ACTION_POINTER_UP)
                }
                PointerPhase::Move => Motion::ACTION_MOVE,
                PointerPhase::Cancel => Motion::ACTION_CANCEL,
                _ => unreachable!("only contacts reach packet construction"),
            };
            AndroidViewMotionEvent {
                down_time_ms: self.down_time_ms.expect("nonempty gesture"),
                event_time_ms: sample.time_ms,
                action,
                pointers: self
                    .contacts
                    .iter()
                    .flatten()
                    .map(|contact| contact.pointer)
                    .collect(),
                source: android_source(event.kind).1,
                motion_event_id: sample.motion_event_id,
                meta_state: 0,
                button_state: 0,
                x_precision: 1.0,
                y_precision: 1.0,
                device_id: 0,
                edge_flags: 0,
                flags: 0,
            }
        });
        if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
            self.contacts[index] = None;
            self.active_count -= 1;
            if self.active_count == 0 {
                self.down_time_ms = None;
            }
        }
        result
    }
}

fn pointer_for(id: u32, tool_type: u32, sample: AndroidViewPointerSample) -> AndroidMotionPointer {
    let contact = sample.contact;
    AndroidMotionPointer {
        id,
        tool_type,
        position: sample.event.local_position,
        orientation: contact.orientation,
        pressure: contact.raw_pressure.unwrap_or(1.0),
        size: contact.size,
        tool_major: contact.radius_major,
        tool_minor: contact.radius_minor,
        touch_major: contact.radius_major,
        touch_minor: contact.radius_minor,
    }
}

// Android's MotionEvent tool type and InputDevice source constants.
fn android_source(kind: PointerDeviceKind) -> (u32, u32) {
    match kind {
        PointerDeviceKind::Touch => (1, 4098),
        PointerDeviceKind::Trackpad => (1, 1048584),
        PointerDeviceKind::Mouse => (3, 8194),
        PointerDeviceKind::Stylus => (2, 16386),
        PointerDeviceKind::InvertedStylus => (4, 16386),
        PointerDeviceKind::Unknown => (0, 0),
    }
}
