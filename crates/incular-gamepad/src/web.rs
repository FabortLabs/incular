use crate::{Backend, ButtonState, DeviceError, MAX_PADS, Sample, Samples};
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use web_sys::{Gamepad, GamepadButton};

#[derive(Default)]
struct Source {
    previous: BTreeMap<u32, (String, u64)>,
    next: u64,
}
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    Ok(Box::new(Source::default()))
}
impl Backend for Source {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        let window = web_sys::window().ok_or(DeviceError::Unsupported)?;
        // The host visibility notification can lag the DOM event.
        if window.document().is_none_or(|doc| doc.hidden()) {
            return Err(DeviceError::Unavailable);
        }
        let gamepads = window
            .navigator()
            .get_gamepads()
            .map_err(|_| DeviceError::Unsupported)?;
        let mut result = Samples::default();
        let mut current = BTreeMap::new();
        for value in gamepads.iter().take(MAX_PADS) {
            let Ok(gamepad) = value.dyn_into::<Gamepad>() else {
                continue;
            };
            if !gamepad.connected() {
                continue;
            }
            if js_sys::Reflect::get(gamepad.as_ref(), &"mapping".into())
                .ok()
                .and_then(|v| v.as_string())
                .as_deref()
                != Some("standard")
            {
                result.unmapped += 1;
                continue;
            }
            let index = gamepad.index();
            let name = gamepad.id();
            let key = self
                .previous
                .get(&index)
                .filter(|(prior, _)| *prior == name)
                .map_or_else(
                    || {
                        self.next += 1;
                        self.next
                    },
                    |(_, key)| *key,
                );
            current.insert(index, (name.clone(), key));
            let mut sample = Sample::new(key, name);
            for (i, button) in gamepad.buttons().iter().take(17).enumerate() {
                if let Ok(button) = button.dyn_into::<GamepadButton>() {
                    sample.buttons[i] = Some(ButtonState {
                        value: button.value() as f32,
                        pressed: button.pressed(),
                    });
                }
            }
            for (i, value) in gamepad.axes().iter().take(4).enumerate() {
                sample.axes[i] = value.as_f64().map(|v| v as f32);
            }
            result.pads.push(sample);
        }
        self.previous = current;
        Ok(result)
    }
}
