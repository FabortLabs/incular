//! Core Location on iOS and macOS. All of it runs on the main thread, whose run
//! loop calls the delegates.

use crate::{LocationRequest, Position, PositionSender};
use incular_core::time::{Duration, SystemTime, UNIX_EPOCH};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
    permissions::Permission,
};
use objc2::{
    AnyThread, DefinedClass as _, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_location::{
    CLAccuracyAuthorization, CLError, CLLocation, CLLocationManager, CLLocationManagerDelegate,
    kCLLocationAccuracyBest, kCLLocationAccuracyKilometer,
};
use objc2_foundation::{NSArray, NSError};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// Core Location first repeats what it knew before. Older than this is left
/// out.
const MAXIMUM_AGE: Duration = Duration::from_secs(10);

/// The manager holds its delegate weakly.
struct Watch {
    manager: Retained<CLLocationManager>,
    _delegate: Retained<Delegate>,
    positions: PositionSender,
    once: bool,
}

thread_local! {
    static WATCHES: RefCell<HashMap<u64, Watch>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "IncularLocationDelegate"]
    #[ivars = u64]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CLLocationManagerDelegate for Delegate {
        #[unsafe(method(locationManager:didUpdateLocations:))]
        fn updated(&self, manager: &CLLocationManager, locations: &NSArray<CLLocation>) {
            // SAFETY: a plain getter.
            let accuracy = unsafe { manager.accuracyAuthorization() };
            let limited = accuracy == CLAccuracyAuthorization::ReducedAccuracy;
            WATCHES.with_borrow(|watches| {
                if let Some(watch) = watches.get(self.ivars()) {
                    let positions = locations
                        .iter()
                        .filter_map(|location| read(&location, limited));
                    positions.for_each(|position| watch.positions.send(position));
                }
            });
        }

        #[unsafe(method(locationManager:didFailWithError:))]
        fn failed(&self, _manager: &CLLocationManager, error: &NSError) {
            failed(*self.ivars(), error);
        }
    }
);

impl Delegate {
    fn new(id: u64) -> Retained<Self> {
        let this = Self::alloc().set_ivars(id);
        // SAFETY: `NSObject`'s initializer.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) const fn support() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn start(request: LocationRequest, _limited: bool) {
    post_to_ui_thread(move || {
        let id = NEXT.replace(NEXT.get() + 1);
        let delegate = Delegate::new(id);
        // SAFETY: plain calls on the main thread. `WATCHES` keeps the delegate
        // for as long as the manager.
        let manager = unsafe {
            let manager = CLLocationManager::new();
            manager.setDesiredAccuracy(if request.options.is_approximate() {
                kCLLocationAccuracyKilometer
            } else {
                kCLLocationAccuracyBest
            });
            // 0 reports every movement too.
            manager.setDistanceFilter(request.options.meters());
            manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            manager
        };
        request
            .positions
            .on_stop(move || post_to_ui_thread(move || drop(stop(id))));
        let watch = Watch {
            manager: manager.clone(),
            _delegate: delegate,
            positions: request.positions,
            once: request.once,
        };
        WATCHES.with_borrow_mut(|watches| watches.insert(id, watch));
        // SAFETY: plain calls on the main thread.
        unsafe {
            if request.once {
                // Waits for an exact position, or for the best one it can get.
                manager.requestLocation();
            } else {
                manager.startUpdatingLocation();
            }
        }
    });
}

fn stop(id: u64) -> Option<Watch> {
    let watch = WATCHES.with_borrow_mut(|watches| watches.remove(&id))?;
    // SAFETY: plain calls on the main thread.
    unsafe {
        watch.manager.stopUpdatingLocation();
        watch.manager.setDelegate(None);
    }
    Some(watch)
}

fn failed(id: u64, error: &NSError) {
    let is_denied = error.code() == CLError::Denied.0;
    let once = WATCHES.with_borrow(|watches| watches.get(&id).is_some_and(|watch| watch.once));
    // Core Location goes on looking after any other error.
    if !is_denied && !once {
        return;
    }
    // Released at the end: the manager still uses the delegate that called.
    if let Some(Watch {
        manager: _manager,
        _delegate,
        positions,
        ..
    }) = stop(id)
    {
        positions.fail(if is_denied {
            DeviceError::PermissionDenied {
                permission: Permission::Location,
                can_ask_again: false,
            }
        } else {
            DeviceError::Unavailable
        });
    }
}

/// `None` for an old or invalid one. Negative numbers say that something is
/// not known.
fn read(location: &CLLocation, limited: bool) -> Option<Position> {
    let known = |value: f64| (value >= 0.0).then_some(value);
    // SAFETY: plain getters.
    unsafe {
        let place = location.coordinate();
        let accuracy = known(location.horizontalAccuracy())?;
        let seconds = location.timestamp().timeIntervalSince1970();
        let time = UNIX_EPOCH + Duration::try_from_secs_f64(seconds).ok()?;
        if SystemTime::now()
            .duration_since(time)
            .is_ok_and(|age| age > MAXIMUM_AGE)
        {
            return None;
        }
        let mut position = Position::new(place.latitude, place.longitude, accuracy);
        position.is_approximate |= limited;
        position.altitude_accuracy = known(location.verticalAccuracy());
        position.altitude = position.altitude_accuracy.map(|_| location.altitude());
        position.heading = known(location.course());
        position.speed = known(location.speed());
        position.time = time;
        Some(position)
    }
}
