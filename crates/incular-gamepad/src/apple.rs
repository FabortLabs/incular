//! GameController extended profiles have standard positional controls on
//! macOS and iOS. Optional buttons are checked before sending selectors.
use crate::{Backend, ButtonState, DeviceError, MAX_PADS, Sample, Samples};
use objc2::{MainThreadMarker, class, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_foundation::{NSArray, NSString};

#[link(name = "GameController", kind = "framework")]
unsafe extern "C" {}
struct Source {
    previous: Vec<Retained<AnyObject>>,
}
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    if MainThreadMarker::new().is_none() {
        return Err(DeviceError::Unavailable);
    }
    Ok(Box::new(Source {
        previous: Vec::new(),
    }))
}
fn button(input: Option<Retained<AnyObject>>) -> Option<ButtonState> {
    let input = input?;
    // SAFETY: receivers are GCControllerButtonInput objects.
    unsafe {
        Some(ButtonState {
            value: msg_send![&*input, value],
            pressed: msg_send![&*input, isPressed],
        })
    }
}
fn axis(input: Option<Retained<AnyObject>>) -> Option<f32> {
    // SAFETY: receiver is a GCControllerAxisInput.
    input.map(|input| unsafe { msg_send![&*input, value] })
}
impl Backend for Source {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        let mut result = Samples::default();
        let mut current = Vec::new();
        // SAFETY: the linked public GameController selectors are used on the
        // main thread with their declared object, float and BOOL return types.
        unsafe {
            let controllers: Retained<NSArray<AnyObject>> =
                msg_send![class!(GCController), controllers];
            for controller in controllers.iter().take(MAX_PADS) {
                let profile: Option<Retained<AnyObject>> = msg_send![&*controller, extendedGamepad];
                let Some(profile) = profile else {
                    result.unmapped += 1;
                    continue;
                };
                let name: Option<Retained<NSString>> = msg_send![&*controller, vendorName];
                let mut pad = Sample::new(
                    Retained::as_ptr(&controller) as usize as u64,
                    name.map_or_else(|| "Game controller".into(), |name| name.to_string()),
                );
                macro_rules! control { ($selector:ident) => {{
                    let responds: bool = msg_send![&*profile, respondsToSelector: sel!($selector)];
                    if responds { button(msg_send![&*profile, $selector]) } else { None }
                }}; }
                pad.buttons[0] = control!(buttonA);
                pad.buttons[1] = control!(buttonB);
                pad.buttons[2] = control!(buttonX);
                pad.buttons[3] = control!(buttonY);
                pad.buttons[4] = control!(leftShoulder);
                pad.buttons[5] = control!(rightShoulder);
                pad.buttons[6] = control!(leftTrigger);
                pad.buttons[7] = control!(rightTrigger);
                pad.buttons[8] = control!(buttonOptions);
                pad.buttons[9] = control!(buttonMenu);
                pad.buttons[10] = control!(leftThumbstickButton);
                pad.buttons[11] = control!(rightThumbstickButton);
                pad.buttons[16] = control!(buttonHome);
                let dpad: Retained<AnyObject> = msg_send![&*profile, dpad];
                pad.buttons[12] = button(msg_send![&*dpad, up]);
                pad.buttons[13] = button(msg_send![&*dpad, down]);
                pad.buttons[14] = button(msg_send![&*dpad, left]);
                pad.buttons[15] = button(msg_send![&*dpad, right]);
                let left: Retained<AnyObject> = msg_send![&*profile, leftThumbstick];
                let right: Retained<AnyObject> = msg_send![&*profile, rightThumbstick];
                pad.axes = [
                    axis(msg_send![&*left, xAxis]),
                    axis(msg_send![&*left, yAxis]).map(|v| -v),
                    axis(msg_send![&*right, xAxis]),
                    axis(msg_send![&*right, yAxis]).map(|v| -v),
                ];
                result.pads.push(pad);
                current.push(controller);
            }
        }
        self.previous = current;
        Ok(result)
    }
}
