// Exercise the live SDL virtual controller path, not a mocked mapping.
use super::*;
use crate::{Axis, Button, Event, session::State};

#[test]
fn virtual_standard_controller_round_trip() {
    let Ok(mut source) = Source::start() else {
        if std::env::var_os("INCULAR_REQUIRE_SDL_GAMEPAD").is_some() {
            panic!("SDL2 game controller backend required by this fixture");
        }
        return;
    };
    // SAFETY: SDL2 2.0.14+ public virtual joystick ABI. The virtual device
    // belongs only to this test and is detached before leaving the source.
    unsafe {
        let library = &source.api._library;
        let attach: libloading::Symbol<unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> c_int> =
            library.get(b"SDL_JoystickAttachVirtual\0").unwrap();
        let detach: libloading::Symbol<unsafe extern "C" fn(c_int) -> c_int> =
            library.get(b"SDL_JoystickDetachVirtual\0").unwrap();
        let joystick: libloading::Symbol<unsafe extern "C" fn(Handle) -> Handle> =
            library.get(b"SDL_GameControllerGetJoystick\0").unwrap();
        let set_button: libloading::Symbol<unsafe extern "C" fn(Handle, c_int, u8) -> c_int> =
            library.get(b"SDL_JoystickSetVirtualButton\0").unwrap();
        let set_axis: libloading::Symbol<unsafe extern "C" fn(Handle, c_int, i16) -> c_int> =
            library.get(b"SDL_JoystickSetVirtualAxis\0").unwrap();
        let index = attach(1, 6, 15, 1);
        assert!(index >= 0);
        let id = (source.api.instance)(index);
        // Symbols hold no borrow of the source after copying function pointers.
        let detach = *detach;
        let joystick = *joystick;
        let set_button = *set_button;
        let set_axis = *set_axis;
        let mut state = State::default();
        let first = state.update(source.poll().unwrap());
        let pad = first
            .pads
            .iter()
            .find(|p| p.name.contains("Virtual"))
            .expect("mapped virtual gamepad");
        let key = pad.id;
        assert!(first.events.contains(&Event::Connected(key)));
        let handle = joystick(source.handles[&id]);
        assert!(!handle.is_null());
        assert_eq!(set_button(handle, 0, 1), 0);
        assert_eq!(set_axis(handle, 0, 32767), 0);
        assert_eq!(set_axis(handle, 1, -32768), 0);
        let next = state.update(source.poll().unwrap());
        let pad = next.pads.iter().find(|p| p.id == key).unwrap();
        assert_eq!(pad.axis(Axis::LeftX), Some(1.));
        assert_eq!(pad.axis(Axis::LeftY), Some(-1.));
        assert!(pad.button(Button::South).unwrap().pressed);
        assert!(next.events.contains(&Event::Pressed(key, Button::South)));
        assert_eq!(detach(index), 0);
        let last = state.update(source.poll().unwrap());
        assert!(last.events.contains(&Event::Disconnected(key)));
    }
    drop(source);
    assert!(
        Source::start().is_ok(),
        "SDL subsystem must be released on drop"
    );
}
