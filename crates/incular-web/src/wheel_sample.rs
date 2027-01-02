//! Pure normalization of the browser's raw wheel data.
//!
//! Keep the classification on the *unscaled* DOM deltas. In particular,
//! Winit's LineDelta/PixelDelta cannot recover the deprecated wheelDelta
//! values or distinguish a pinch from a physically held Control key.

use incular_core::{Modifiers, Offset, PointerDeviceKind, PointerScrollEvent};

#[derive(Clone, Copy, Debug)]
pub(super) struct WheelSample {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) wheel_x: Option<f64>,
    pub(super) wheel_y: Option<f64>,
    pub(super) timestamp_ms: Option<f64>,
    pub(super) mode: u32,
    pub(super) position: Offset,
    pub(super) modifiers: Modifiers,
}

#[derive(Clone, Copy)]
pub(super) struct WheelView {
    pub(super) firefox: bool,
    pub(super) macos: bool,
    pub(super) physical_width: f64,
    pub(super) physical_height: f64,
    pub(super) device_pixel_ratio: f64,
    pub(super) line_height: f64,
}

#[derive(Default)]
pub(super) struct WheelHistory {
    previous: Option<(WheelSample, bool)>,
}

/// Physical Control keys are separate: releasing one does not release the
/// other, and a browser's synthetic pinch ctrlKey never changes this state.
#[derive(Default)]
pub(super) struct PhysicalControl {
    left: bool,
    right: bool,
}

impl PhysicalControl {
    pub(super) fn key(&mut self, code: &str, down: bool) {
        match code {
            "ControlLeft" => self.left = down,
            "ControlRight" => self.right = down,
            _ => {}
        }
    }

    pub(super) const fn pressed(&self) -> bool {
        self.left || self.right
    }
}

impl WheelHistory {
    /// Flutter 3.50.0 (ab291203), pointer_binding.dart _isTrackpadEvent:
    /// reject the accelerated mouse wheel convention, then disambiguate
    /// 120-multiple steps using the previous delta and rapid-event history.
    fn is_trackpad(&self, sample: WheelSample, firefox: bool) -> bool {
        if firefox {
            // Firefox restricts legacy wheelDelta metadata.
            return false;
        }
        let accelerated = |delta: f64, wheel: Option<f64>| {
            wheel.is_some_and(|wheel| (wheel + 3. * delta).abs() > 1.)
        };
        if accelerated(sample.x, sample.wheel_x) || accelerated(sample.y, sample.wheel_y) {
            return false;
        }
        let multiple = |value: f64| value % 120. == 0.;
        if (multiple(sample.x) && multiple(sample.y))
            || (multiple(sample.wheel_x.unwrap_or(1.)) && multiple(sample.wheel_y.unwrap_or(1.)))
        {
            let Some((last, last_trackpad)) = self.previous else {
                return false;
            };
            let dx = (sample.x - last.x).abs();
            let dy = (sample.y - last.y).abs();
            if (dx == 0. && dy == 0.) || !(dx < 20. && dy < 20.) {
                return last_trackpad
                    && sample
                        .timestamp_ms
                        .zip(last.timestamp_ms)
                        .is_some_and(|(now, then)| now - then < 50.);
            }
        }
        true
    }

    /// Normalize exactly the units of Flutter's web pointer data, then
    /// convert its physical scroll distance into shared logical pixels.
    /// A synthetic Control wheel carries only an exponential scale signal.
    pub(super) fn normalize(
        &mut self,
        sample: WheelSample,
        view: WheelView,
        physical_ctrl: bool,
    ) -> Option<PointerScrollEvent> {
        if !sample.x.is_finite()
            || !sample.y.is_finite()
            || !view.device_pixel_ratio.is_finite()
            || view.device_pixel_ratio <= 0.
        {
            return None;
        }
        let trackpad = self.is_trackpad(sample, view.firefox);
        let kind = if trackpad {
            PointerDeviceKind::Trackpad
        } else {
            PointerDeviceKind::Mouse
        };
        let mut x = sample.x;
        let mut y = sample.y;
        // macOS has already swapped mouse axes for Shift. Restore the
        // original axes; ScrollBehavior applies its own relevant modifiers.
        if view.macos && !trackpad && sample.modifiers.shift() {
            std::mem::swap(&mut x, &mut y);
        }
        match sample.mode {
            0 => {
                if view.macos {
                    x *= view.device_pixel_ratio;
                    y *= view.device_pixel_ratio;
                }
            }
            1 => {
                x *= view.line_height;
                y *= view.line_height;
            }
            2 => {
                x *= view.physical_width;
                y *= view.physical_height;
            }
            _ => return None,
        }
        let pinch = sample.modifiers.ctrl() && !physical_ctrl;
        let mut result = PointerScrollEvent::new(
            sample.position,
            if pinch {
                Offset::ZERO
            } else {
                Offset::new(
                    (x / view.device_pixel_ratio) as f32,
                    (y / view.device_pixel_ratio) as f32,
                )
            },
            kind,
        );
        let mut modifiers = sample.modifiers;
        if pinch {
            // Do not turn a browser-generated Control bit into keyboard state.
            modifiers.remove(Modifiers::CONTROL);
            result.scale = Some((-y / 200.).exp() as f32);
        }
        result.modifiers = Some(modifiers);
        if !result.is_valid() {
            return None;
        }
        self.previous = Some((sample, trackpad));
        Some(result)
    }
}
