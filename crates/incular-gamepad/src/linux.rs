//! SDL's mapped GameController API, loaded only for an active subscription.
//! No raw keyboard/input device access, SDL dependency or required linker.
use crate::{Backend, DeviceError, MAX_PADS, Sample, Samples, analog, digital};
use libloading::Library;
use std::{
    collections::BTreeMap,
    ffi::{CStr, c_char, c_int, c_void},
};

const GAME_CONTROLLER: u32 = 0x2000;
type Handle = *mut c_void;

struct Api {
    _library: Library,
    was_init: unsafe extern "C" fn(u32) -> u32,
    init: unsafe extern "C" fn(u32) -> c_int,
    quit: unsafe extern "C" fn(u32),
    joystick_events: unsafe extern "C" fn(c_int) -> c_int,
    controller_events: unsafe extern "C" fn(c_int) -> c_int,
    update: unsafe extern "C" fn(),
    num: unsafe extern "C" fn() -> c_int,
    instance: unsafe extern "C" fn(c_int) -> i32,
    mapped: unsafe extern "C" fn(c_int) -> c_int,
    open: unsafe extern "C" fn(c_int) -> Handle,
    close: unsafe extern "C" fn(Handle),
    name: unsafe extern "C" fn(Handle) -> *const c_char,
    has_button: unsafe extern "C" fn(Handle, c_int) -> c_int,
    button: unsafe extern "C" fn(Handle, c_int) -> u8,
    has_axis: unsafe extern "C" fn(Handle, c_int) -> c_int,
    axis: unsafe extern "C" fn(Handle, c_int) -> i16,
}
impl Api {
    fn load() -> Result<Self, DeviceError> {
        // SAFETY: system SDL2's versioned ABI; each symbol below has its
        // public SDL2 header signature and the library outlives them.
        let library =
            unsafe { Library::new("libSDL2-2.0.so.0") }.map_err(|_| DeviceError::Unsupported)?;
        macro_rules! sym {
            ($name:literal) => {
                // SAFETY: signature supplied by the receiving field above.
                *unsafe { library.get(concat!($name, "\0").as_bytes()) }
                    .map_err(|_| DeviceError::Unsupported)?
            };
        }
        Ok(Self {
            was_init: sym!("SDL_WasInit"),
            init: sym!("SDL_InitSubSystem"),
            quit: sym!("SDL_QuitSubSystem"),
            joystick_events: sym!("SDL_JoystickEventState"),
            controller_events: sym!("SDL_GameControllerEventState"),
            update: sym!("SDL_GameControllerUpdate"),
            num: sym!("SDL_NumJoysticks"),
            instance: sym!("SDL_JoystickGetDeviceInstanceID"),
            mapped: sym!("SDL_IsGameController"),
            open: sym!("SDL_GameControllerOpen"),
            close: sym!("SDL_GameControllerClose"),
            name: sym!("SDL_GameControllerName"),
            has_button: sym!("SDL_GameControllerHasButton"),
            button: sym!("SDL_GameControllerGetButton"),
            has_axis: sym!("SDL_GameControllerHasAxis"),
            axis: sym!("SDL_GameControllerGetAxis"),
            _library: library,
        })
    }
}
struct Source {
    api: Api,
    handles: BTreeMap<i32, Handle>,
}
impl Source {
    fn start() -> Result<Self, DeviceError> {
        let api = Api::load()?;
        // SAFETY: SDL manages its process-wide subsystem. Never change event
        // settings or tear down a joystick subsystem already used by the app.
        unsafe {
            if (api.was_init)(0) != 0 {
                return Err(DeviceError::Busy);
            }
            if (api.init)(GAME_CONTROLLER) != 0 {
                return Err(DeviceError::Unavailable);
            }
            (api.joystick_events)(0);
            (api.controller_events)(0);
        }
        Ok(Self {
            api,
            handles: BTreeMap::new(),
        })
    }
}
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    Ok(Box::new(Source::start()?))
}
fn signed(value: i16) -> f32 {
    f32::from(value) / if value < 0 { 32768. } else { 32767. }
}
impl Backend for Source {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        let api = &self.api;
        // SAFETY: all handles were opened by this source and are used on
        // its UI thread; SDL updates the joystick state before queries.
        unsafe {
            (api.update)();
            let count = (api.num)();
            if count < 0 {
                return Err(DeviceError::Unavailable);
            }
            let mut samples = Samples::default();
            let mut seen = Vec::new();
            for index in 0..count.min(MAX_PADS as i32) {
                let id = (api.instance)(index);
                if id < 0 {
                    continue;
                }
                if (api.mapped)(index) == 0 {
                    samples.unmapped += 1;
                    continue;
                }
                let handle = *self.handles.entry(id).or_insert_with(|| (api.open)(index));
                if handle.is_null() {
                    self.handles.remove(&id);
                    samples.unmapped += 1;
                    continue;
                }
                seen.push(id);
                let name = (api.name)(handle);
                let name = if name.is_null() {
                    "Game controller".into()
                } else {
                    CStr::from_ptr(name).to_string_lossy().into_owned()
                };
                let mut pad = Sample::new(id as u64, name);
                // SDL positions (A,B,X,Y, BACK, GUIDE, START, sticks,
                // shoulders and D-pad) translated to W3C standard indices.
                for (i, control) in [0, 1, 2, 3, 9, 10, -1, -1, 4, 6, 7, 8, 11, 12, 13, 14, 5]
                    .into_iter()
                    .enumerate()
                {
                    if control >= 0 && (api.has_button)(handle, control) != 0 {
                        pad.buttons[i] = digital((api.button)(handle, control) != 0);
                    }
                }
                for i in 0..4 {
                    if (api.has_axis)(handle, i) != 0 {
                        pad.axes[i as usize] = Some(signed((api.axis)(handle, i)));
                    }
                }
                for (i, axis) in [(6, 4), (7, 5)] {
                    if (api.has_axis)(handle, axis) != 0 {
                        pad.buttons[i] = analog(f32::from((api.axis)(handle, axis)) / 32767.);
                    }
                }
                samples.pads.push(pad);
            }
            self.handles.retain(|id, handle| {
                if seen.contains(id) {
                    true
                } else {
                    (api.close)(*handle);
                    false
                }
            });
            Ok(samples)
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: only our non-null live handles and our subsystem lease.
        unsafe {
            for (_, handle) in std::mem::take(&mut self.handles) {
                (self.api.close)(handle);
            }
            (self.api.quit)(GAME_CONTROLLER);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/linux.rs"]
mod tests;
