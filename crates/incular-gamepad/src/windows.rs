use crate::{Backend, DeviceError, MAX_PADS, Sample, Samples, analog, digital};
use windows::Gaming::Input::{Gamepad, GamepadButtons as B, RawGameController};
use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
use windows::core::{IUnknown, Interface};

struct Source {
    previous: Vec<(IUnknown, String)>,
    apartment: bool,
}
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    // SAFETY: this backend is UI-thread local; a successful initialization
    // (including S_FALSE) is balanced on that same thread at drop.
    let apartment = match unsafe { RoInitialize(RO_INIT_SINGLETHREADED) } {
        Ok(()) => true,
        // The app may already use an MTA. Do not change its apartment or
        // uninitialize one we did not initialize.
        Err(error) if error.code().0 as u32 == 0x80010106 => false,
        Err(_) => return Err(DeviceError::Unavailable),
    };
    Ok(Box::new(Source {
        previous: Vec::new(),
        apartment,
    }))
}
impl Backend for Source {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        let list = Gamepad::Gamepads().map_err(|_| DeviceError::Unavailable)?;
        let mut result = Samples::default();
        let mut current = Vec::new();
        for pad in list.into_iter().take(MAX_PADS) {
            let reading = pad
                .GetCurrentReading()
                .map_err(|_| DeviceError::Unavailable)?;
            // The current and previous vectors retain the native identity so
            // a removed object's address cannot be recycled during this poll.
            let identity = pad
                .cast::<IUnknown>()
                .map_err(|_| DeviceError::Unavailable)?;
            let name = self
                .previous
                .iter()
                .find(|(old, _)| old.as_raw() == identity.as_raw())
                .map_or_else(
                    || {
                        RawGameController::FromGameController(&pad)
                            .and_then(|raw| raw.DisplayName())
                            .map_or_else(
                                |_| "Game controller".into(),
                                |name| name.to_string_lossy(),
                            )
                    },
                    |(_, name)| name.clone(),
                );
            let mut sample = Sample::new(identity.as_raw() as usize as u64, name.clone());
            for (i, button) in [
                (0, B::A),
                (1, B::B),
                (2, B::X),
                (3, B::Y),
                (4, B::LeftShoulder),
                (5, B::RightShoulder),
                (8, B::View),
                (9, B::Menu),
                (10, B::LeftThumbstick),
                (11, B::RightThumbstick),
                (12, B::DPadUp),
                (13, B::DPadDown),
                (14, B::DPadLeft),
                (15, B::DPadRight),
            ] {
                sample.buttons[i] = digital(reading.Buttons.contains(button));
            }
            sample.buttons[6] = analog(reading.LeftTrigger as f32);
            sample.buttons[7] = analog(reading.RightTrigger as f32);
            sample.axes = [
                Some(reading.LeftThumbstickX as f32),
                Some(-reading.LeftThumbstickY as f32),
                Some(reading.RightThumbstickX as f32),
                Some(-reading.RightThumbstickY as f32),
            ];
            result.pads.push(sample);
            current.push((identity, name));
        }
        self.previous = current;
        Ok(result)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.previous.clear();
        if self.apartment {
            // SAFETY: balances our successful RoInitialize on this thread.
            unsafe { RoUninitialize() };
        }
    }
}
