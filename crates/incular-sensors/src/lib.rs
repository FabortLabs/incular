//! Motion, magnetic field, pressure, and step readings. No sensor is enabled
//! until an application subscribes. Each stream retains only its newest sample.
//! It pauses while the application is hidden and resumes with a new epoch.
use futures_core::{FusedStream, Stream};
use incular_core::time::Instant;
use incular_platform::device::{
    DeviceHost, FakeHost,
    visibility::{self, Visibility, VisibilityObserver},
};
use std::{
    future::poll_fn,
    pin::Pin,
    sync::{
        Arc, Mutex, Once, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "apple.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Sensor {
    Accelerometer,
    Gyroscope,
    Magnetometer,
    Compass,
    Barometer,
    Steps,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
impl Vector3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

/// A heading is clockwise from the indicated north reference, in [0, 360).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum North {
    Magnetic,
    True,
    AbsoluteUnspecified,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// Proper acceleration in m/s², including gravity: +9.80665 z at rest face-up.
    Acceleration(Vector3),
    /// Right-handed rotation about the device axes, radians per second.
    Rotation(Vector3),
    /// Magnetic flux density in microtesla.
    MagneticField(Vector3),
    Heading {
        degrees: f64,
        north: North,
    },
    /// Ambient air pressure in hectopascals.
    Pressure(f64),
    /// Steps observed since the first counter reading, excluding hidden epochs.
    Steps(u64),
}
impl Value {
    fn sensor(self) -> Sensor {
        match self {
            Self::Acceleration(_) => Sensor::Accelerometer,
            Self::Rotation(_) => Sensor::Gyroscope,
            Self::MagneticField(_) => Sensor::Magnetometer,
            Self::Heading { .. } => Sensor::Compass,
            Self::Pressure(_) => Sensor::Barometer,
            Self::Steps(_) => Sensor::Steps,
        }
    }
    fn valid(self) -> Option<Self> {
        match self {
            Self::Acceleration(v) | Self::Rotation(v) | Self::MagneticField(v) if !v.finite() => {
                None
            }
            Self::Heading { degrees, north } if degrees.is_finite() && degrees >= 0.0 => {
                Some(Self::Heading {
                    degrees: degrees.rem_euclid(360.0),
                    north,
                })
            }
            Self::Heading { .. } => None,
            Self::Pressure(p) if !p.is_finite() || p <= 0.0 => None,
            other => Some(other),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub value: Value,
    /// Monotonic elapsed time since subscription, at receipt of the reading.
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SensorError {
    #[error("this sensor is unsupported on this system or absent from this device")]
    Unsupported,
    #[error("this sensor already has a subscription")]
    Busy,
    #[error("the sensor is temporarily unavailable")]
    Unavailable,
    #[error("motion permission was denied")]
    PermissionDenied,
    #[error("motion permission needs a visible user action")]
    NeedsUserGesture,
    #[error("motion permission is not declared: {0}")]
    NotDeclared(&'static str),
    #[error("the sensor stopped")]
    Stopped,
}

/// Standard gravity used to convert platform g readings.
pub const STANDARD_GRAVITY: f64 = 9.80665;

/// Conversions for hosts and parity fixtures.
#[doc(hidden)]
pub mod normalize {
    use super::{STANDARD_GRAVITY, Vector3};
    /// Apple/Windows sensors report -1g on a stationary face-up device.
    pub fn acceleration_from_negative_g(v: Vector3) -> Vector3 {
        Vector3::new(
            -v.x * STANDARD_GRAVITY,
            -v.y * STANDARD_GRAVITY,
            -v.z * STANDARD_GRAVITY,
        )
    }
    pub fn rotation_from_degrees(v: Vector3) -> Vector3 {
        Vector3::new(v.x.to_radians(), v.y.to_radians(), v.z.to_radians())
    }
    /// W3C Z-X'-Y'' intrinsic rotation, projection of the device's +Y
    /// (top edge) in the horizontal Earth frame (X east, Y north).
    pub fn absolute_heading(alpha: f64, beta: f64, gamma: f64) -> Option<f64> {
        if !alpha.is_finite() || !beta.is_finite() || !gamma.is_finite() {
            return None;
        }
        let (sa, ca) = alpha.to_radians().sin_cos();
        let cb = beta.to_radians().cos();
        let (east, north) = (-sa * cb, ca * cb);
        (east.hypot(north) >= 1e-6).then(|| east.atan2(north).to_degrees().rem_euclid(360.0))
    }
}

struct Inner {
    visibility: Visibility,
    authorized: bool,
    leased: bool,
    closed: bool,
    active: Option<u64>,
    sample: Option<Reading>,
    error: Option<SensorError>,
    lost: u64,
    waker: Option<Waker>,
    counter: Option<u64>,
    steps: u64,
}
struct Shared {
    kind: Sensor,
    started: Instant,
    inner: Mutex<Inner>,
}
impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
static LEASES: Mutex<[bool; 6]> = Mutex::new([false; 6]);
fn acquire(kind: Sensor) -> bool {
    let mut leases = LEASES.lock().unwrap_or_else(PoisonError::into_inner);
    if leases[kind as usize] {
        return false;
    }
    leases[kind as usize] = true;
    true
}
fn release(kind: Sensor) {
    LEASES.lock().unwrap_or_else(PoisonError::into_inner)[kind as usize] = false;
}
static NEXT: AtomicU64 = AtomicU64::new(1);
static HOST: DeviceHost<Request> = DeviceHost::new();
static INSTALL: Once = Once::new();

/// A bounded stream of readings while the application is visible. Dropping it
/// stops the sensor. Hidden periods clear undelivered samples and pause the
/// native sensor; showing the app starts a fresh epoch with the same consent.
#[must_use = "keep the stream while reading the sensor"]
pub struct SensorStream {
    shared: Arc<Shared>,
    _visibility: VisibilityObserver,
}
impl SensorStream {
    pub async fn try_next(&mut self) -> Result<Option<Reading>, SensorError> {
        poll_fn(|cx| Pin::new(&mut *self).poll_next(cx))
            .await
            .transpose()
    }
    #[must_use]
    pub fn lost(&self) -> u64 {
        self.shared.lock().lost
    }
}
impl Stream for SensorStream {
    type Item = Result<Reading, SensorError>;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut state = self.shared.lock();
        if let Some(error) = state.error.take() {
            return Poll::Ready(Some(Err(error)));
        }
        if state.closed {
            return Poll::Ready(None);
        }
        if let Some(sample) = state.sample.take() {
            return Poll::Ready(Some(Ok(sample)));
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}
impl FusedStream for SensorStream {
    fn is_terminated(&self) -> bool {
        let state = self.shared.lock();
        state.closed && state.error.is_none()
    }
}
impl Drop for SensorStream {
    fn drop(&mut self) {
        Control(self.shared.clone()).close(None);
    }
}
impl std::fmt::Debug for SensorStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SensorStream")
            .field("kind", &self.shared.kind)
            .finish_non_exhaustive()
    }
}

/// Starts a sensor subscription. Call from a user's action on browsers where
/// motion permissions need a gesture; native permission prompts are only
/// requested when starting the corresponding sensor.
pub fn subscribe(kind: Sensor) -> SensorStream {
    INSTALL.call_once(|| HOST.install(system::answer));
    let leased = acquire(kind);
    let shared = Arc::new(Shared {
        kind,
        started: Instant::now(),
        inner: Mutex::new(Inner {
            visibility: Visibility {
                visible: false,
                revision: 0,
            },
            authorized: false,
            leased,
            closed: !leased,
            active: None,
            sample: None,
            error: (!leased).then_some(SensorError::Busy),
            lost: 0,
            waker: None,
            counter: None,
            steps: 0,
        }),
    });
    let weak = Arc::downgrade(&shared);
    let visibility = visibility::observe_app_visibility(move |state| {
        if let Some(shared) = weak.upgrade() {
            Control(shared).visibility(state);
        }
    });
    if leased {
        HOST.send(Request::Authorize(Control(shared.clone())));
    }
    SensorStream {
        shared,
        _visibility: visibility,
    }
}

/// Host authorization/control handle.
#[derive(Clone)]
pub struct Control(Arc<Shared>);
impl Control {
    #[must_use]
    pub fn sensor(&self) -> Sensor {
        self.0.kind
    }
    pub fn authorize(&self) {
        let start = {
            let mut state = self.0.lock();
            if state.closed {
                return;
            }
            state.authorized = true;
            self.start_if_visible(&mut state)
        };
        if let Some(emitter) = start {
            HOST.send(Request::Start(emitter));
        }
    }
    pub fn fail(&self, error: SensorError) {
        self.close(Some(error));
    }
    fn start_if_visible(&self, state: &mut Inner) -> Option<Emitter> {
        if state.closed || !state.authorized || !state.visibility.visible || state.active.is_some()
        {
            return None;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        state.active = Some(id);
        Some(Emitter {
            control: self.clone(),
            id,
        })
    }
    fn visibility(&self, value: Visibility) {
        let (stop, start) = {
            let mut state = self.0.lock();
            if state.closed || value.revision < state.visibility.revision {
                return;
            }
            state.visibility = value;
            if value.visible {
                (None, self.start_if_visible(&mut state))
            } else {
                state.sample = None;
                state.counter = None;
                (state.active.take(), None)
            }
        };
        if let Some(id) = stop {
            HOST.send(Request::Stop(id));
        }
        if let Some(emitter) = start {
            HOST.send(Request::Start(emitter));
        }
    }
    fn close(&self, error: Option<SensorError>) {
        let (stop, wake, leased) = {
            let mut state = self.0.lock();
            if state.closed {
                return;
            }
            state.closed = true;
            state.sample = None;
            state.error = error;
            (
                state.active.take(),
                state.waker.take(),
                std::mem::take(&mut state.leased),
            )
        };
        if let Some(id) = stop {
            HOST.send(Request::Stop(id));
        }
        if leased {
            release(self.sensor());
        }
        if let Some(waker) = wake {
            waker.wake();
        }
    }
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.0.lock().closed
    }
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.0.lock().visibility.visible
    }
}
impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SensorControl")
            .field("kind", &self.sensor())
            .finish_non_exhaustive()
    }
}

/// One native subscription epoch. A late callback from an older epoch is
/// ignored, including a late start or failure after the app was hidden.
#[derive(Clone, Debug)]
pub struct Emitter {
    control: Control,
    id: u64,
}
impl Emitter {
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }
    #[must_use]
    pub fn sensor(&self) -> Sensor {
        self.control.sensor()
    }
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.control.0.lock().active == Some(self.id)
    }
    pub fn send(&self, value: Value) {
        self.publish(value, false);
    }
    /// Hosts pass an actual cumulative counter, not a synthesized step estimate.
    pub fn counter(&self, count: u64) {
        self.publish(Value::Steps(count), true);
    }
    fn publish(&self, value: Value, counter: bool) {
        let Some(mut value) = value.valid() else {
            return;
        };
        if value.sensor() != self.sensor() {
            return;
        }
        let wake = {
            let mut state = self.control.0.lock();
            if state.active != Some(self.id) {
                return;
            }
            if counter && let Value::Steps(count) = value {
                if let Some(previous) = state.counter {
                    state.steps = state.steps.saturating_add(count.saturating_sub(previous));
                }
                state.counter = Some(count);
                value = Value::Steps(state.steps);
            }
            if state
                .sample
                .replace(Reading {
                    value,
                    elapsed: self.control.0.started.elapsed(),
                })
                .is_some()
            {
                state.lost = state.lost.saturating_add(1);
            }
            state.waker.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }
    pub fn fail(&self, error: SensorError) {
        let (stop, wake, leased) = {
            let mut state = self.control.0.lock();
            if state.active != Some(self.id) {
                return;
            }
            state.closed = true;
            state.sample = None;
            state.error = Some(error);
            (
                state.active.take(),
                state.waker.take(),
                std::mem::take(&mut state.leased),
            )
        };
        if let Some(id) = stop {
            HOST.send(Request::Stop(id));
        }
        if leased {
            release(self.sensor());
        }
        if let Some(waker) = wake {
            waker.wake();
        }
    }
}

/// What the device host answers; fakes use the same authorization and epoch
/// lifecycle as the real platform.
#[derive(Clone, Debug)]
pub enum Request {
    Authorize(Control),
    Start(Emitter),
    Stop(u64),
}
pub fn fake(host: impl Fn(Request) + Send + Sync + 'static) -> FakeHost {
    INSTALL.call_once(|| HOST.install(system::answer));
    HOST.fake(host)
}
