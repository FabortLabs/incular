//! Native CoreMotion and magnetic heading. All manager ownership is on the
//! main thread; pedometer callback data is safe to publish from its own queue.
use crate::{Emitter, North, Request, Sensor, SensorError, Value, Vector3, normalize};
use block2::RcBlock;
use incular_platform::device::post_to_ui_thread;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_location::{CLHeading, CLLocationManager, CLLocationManagerDelegate};
use objc2_core_motion::{
    CMAccelerometerData, CMAltimeter, CMAltitudeData, CMAuthorizationStatus, CMError, CMGyroData,
    CMMagnetometerData, CMMotionManager, CMPedometer, CMPedometerData,
};
use objc2_foundation::{MainThreadMarker, NSBundle, NSDate, NSError, NSOperationQueue, NSString};
use std::{cell::RefCell, collections::HashMap};

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "IncularSensorsHeadingDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Emitter]
    struct HeadingDelegate;
    unsafe impl NSObjectProtocol for HeadingDelegate {}
    unsafe impl CLLocationManagerDelegate for HeadingDelegate {
        #[unsafe(method(locationManager:didUpdateHeading:))]
        fn heading(&self, _manager: &CLLocationManager, heading: &CLHeading) {
            // SAFETY: CoreLocation passes a live heading object in its delegate.
            let (degrees, accuracy) =
                unsafe { (heading.magneticHeading(), heading.headingAccuracy()) };
            if accuracy.is_finite() && accuracy >= 0.0 && (0.0..360.0).contains(&degrees) {
                self.ivars().send(Value::Heading {
                    degrees,
                    north: North::Magnetic,
                });
            }
        }
        #[unsafe(method(locationManager:didFailWithError:))]
        fn failed(&self, _manager: &CLLocationManager, _error: &NSError) {
            self.ivars().fail(SensorError::Unavailable);
        }
    }
);

enum Active {
    Motion(Sensor),
    Pressure(Retained<CMAltimeter>),
    Steps(Retained<CMPedometer>),
    Heading(Retained<CLLocationManager>, Retained<HeadingDelegate>),
}
thread_local! {
    static MOTION: RefCell<Option<Retained<CMMotionManager>>> = const { RefCell::new(None) };
    static ACTIVE: RefCell<HashMap<u64, Active>> = RefCell::default();
}

fn declared() -> bool {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("NSMotionUsageDescription"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .is_some_and(|text| !text.to_string().trim().is_empty())
}

pub(crate) fn answer(request: Request) {
    post_to_ui_thread(move || match request {
        Request::Authorize(control) => {
            if control.sensor() != Sensor::Compass && !declared() {
                control.fail(SensorError::NotDeclared(
                    "motion in [permissions] of Incular.toml",
                ));
            } else {
                control.authorize();
            }
        }
        Request::Start(emitter) => start(emitter),
        Request::Stop(id) => stop(id),
    });
}

fn denied(status: CMAuthorizationStatus) -> bool {
    matches!(
        status,
        CMAuthorizationStatus::Denied | CMAuthorizationStatus::Restricted
    )
}

fn motion() -> Retained<CMMotionManager> {
    MOTION.with_borrow_mut(|manager| {
        // SAFETY: create and retain the sole app motion manager on its UI thread.
        manager
            .get_or_insert_with(|| unsafe { CMMotionManager::new() })
            .clone()
    })
}
fn failure(emitter: &Emitter, error: &NSError) {
    let code = error.code();
    emitter.fail(
        if code == CMError::NotAuthorized.0 as isize
            || code == CMError::MotionActivityNotAuthorized.0 as isize
        {
            SensorError::PermissionDenied
        } else if code == CMError::NotAvailable.0 as isize {
            SensorError::Unsupported
        } else {
            SensorError::Unavailable
        },
    );
}

fn start(emitter: Emitter) {
    if !emitter.is_current() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return emitter.fail(SensorError::Unavailable);
    };
    let id = emitter.id();
    let superseded = ACTIVE.with_borrow(|active| {
        active.iter().find_map(|(&id, source)| {
            matches!(source, Active::Motion(kind) if *kind == emitter.sensor()).then_some(id)
        })
    });
    if let Some(old) = superseded {
        stop(old);
    }
    // SAFETY: all manager configuration/start calls are on the main thread.
    // CoreMotion copies its blocks; callback pointers are live for the call,
    // and the emitter checks its epoch before publishing.
    let result = unsafe {
        match emitter.sensor() {
            Sensor::Accelerometer => {
                let manager = motion();
                if !manager.isAccelerometerAvailable() {
                    return emitter.fail(SensorError::Unsupported);
                }
                manager.setAccelerometerUpdateInterval(0.02);
                let sample = emitter.clone();
                let handler: RcBlock<dyn Fn(*mut CMAccelerometerData, *mut NSError)> =
                    RcBlock::new(move |data: *mut CMAccelerometerData, error: *mut NSError| {
                        if let Some(error) = error.as_ref() {
                            return failure(&sample, error);
                        }
                        if let Some(data) = data.as_ref() {
                            let a = data.acceleration();
                            sample.send(Value::Acceleration(
                                normalize::acceleration_from_negative_g(Vector3::new(
                                    a.x, a.y, a.z,
                                )),
                            ));
                        }
                    });
                manager.startAccelerometerUpdatesToQueue_withHandler(
                    &NSOperationQueue::mainQueue(),
                    RcBlock::as_ptr(&handler),
                );
                Active::Motion(Sensor::Accelerometer)
            }
            Sensor::Gyroscope => {
                let manager = motion();
                if !manager.isGyroAvailable() {
                    return emitter.fail(SensorError::Unsupported);
                }
                manager.setGyroUpdateInterval(0.02);
                let sample = emitter.clone();
                let handler: RcBlock<dyn Fn(*mut CMGyroData, *mut NSError)> =
                    RcBlock::new(move |data: *mut CMGyroData, error: *mut NSError| {
                        if let Some(error) = error.as_ref() {
                            return failure(&sample, error);
                        }
                        if let Some(data) = data.as_ref() {
                            let v = data.rotationRate();
                            sample.send(Value::Rotation(Vector3::new(v.x, v.y, v.z)));
                        }
                    });
                manager.startGyroUpdatesToQueue_withHandler(
                    &NSOperationQueue::mainQueue(),
                    RcBlock::as_ptr(&handler),
                );
                Active::Motion(Sensor::Gyroscope)
            }
            Sensor::Magnetometer => {
                let manager = motion();
                if !manager.isMagnetometerAvailable() {
                    return emitter.fail(SensorError::Unsupported);
                }
                manager.setMagnetometerUpdateInterval(0.02);
                let sample = emitter.clone();
                let handler: RcBlock<dyn Fn(*mut CMMagnetometerData, *mut NSError)> =
                    RcBlock::new(move |data: *mut CMMagnetometerData, error: *mut NSError| {
                        if let Some(error) = error.as_ref() {
                            return failure(&sample, error);
                        }
                        if let Some(data) = data.as_ref() {
                            let v = data.magneticField();
                            sample.send(Value::MagneticField(Vector3::new(v.x, v.y, v.z)));
                        }
                    });
                manager.startMagnetometerUpdatesToQueue_withHandler(
                    &NSOperationQueue::mainQueue(),
                    RcBlock::as_ptr(&handler),
                );
                Active::Motion(Sensor::Magnetometer)
            }
            Sensor::Barometer => {
                if !CMAltimeter::isRelativeAltitudeAvailable() {
                    return emitter.fail(SensorError::Unsupported);
                }
                if denied(CMAltimeter::authorizationStatus()) {
                    return emitter.fail(SensorError::PermissionDenied);
                }
                let manager = CMAltimeter::new();
                let sample = emitter.clone();
                let handler: RcBlock<dyn Fn(*mut CMAltitudeData, *mut NSError)> =
                    RcBlock::new(move |data: *mut CMAltitudeData, error: *mut NSError| {
                        if let Some(error) = error.as_ref() {
                            return failure(&sample, error);
                        }
                        if let Some(data) = data.as_ref() {
                            sample.send(Value::Pressure(data.pressure().doubleValue() * 10.0));
                        }
                    });
                manager.startRelativeAltitudeUpdatesToQueue_withHandler(
                    &NSOperationQueue::mainQueue(),
                    RcBlock::as_ptr(&handler),
                );
                Active::Pressure(manager)
            }
            Sensor::Steps => {
                if !CMPedometer::isStepCountingAvailable() {
                    return emitter.fail(SensorError::Unsupported);
                }
                if denied(CMPedometer::authorizationStatus()) {
                    return emitter.fail(SensorError::PermissionDenied);
                }
                let manager = CMPedometer::new();
                let sample = emitter.clone();
                let handler: RcBlock<dyn Fn(*mut CMPedometerData, *mut NSError)> =
                    RcBlock::new(move |data: *mut CMPedometerData, error: *mut NSError| {
                        if let Some(error) = error.as_ref() {
                            return failure(&sample, error);
                        }
                        if let Some(data) = data.as_ref() {
                            let steps = data.numberOfSteps().longLongValue();
                            if steps >= 0 {
                                sample.counter(steps as u64);
                            }
                        }
                    });
                manager.startPedometerUpdatesFromDate_withHandler(
                    &NSDate::now(),
                    RcBlock::as_ptr(&handler),
                );
                Active::Steps(manager)
            }
            Sensor::Compass => {
                if !CLLocationManager::headingAvailable_class() {
                    return emitter.fail(SensorError::Unsupported);
                }
                let manager = CLLocationManager::new();
                let delegate: Retained<HeadingDelegate> = msg_send![
                    super(HeadingDelegate::alloc(mtm).set_ivars(emitter.clone())),
                    init
                ];
                manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                manager.startUpdatingHeading();
                Active::Heading(manager, delegate)
            }
        }
    };
    ACTIVE.with_borrow_mut(|active| {
        active.insert(id, result);
    });
    if !emitter.is_current() {
        stop(id);
    }
}

fn stop(id: u64) {
    let old = ACTIVE.with_borrow_mut(|active| active.remove(&id));
    // SAFETY: stop routines are on the main thread, with retained managers.
    unsafe {
        match old {
            Some(Active::Motion(kind)) => {
                // A new epoch can start before the previous stop is dispatched.
                // The shared manager now belongs to that epoch, not this one.
                if ACTIVE.with_borrow(|active| {
                    active
                        .values()
                        .any(|entry| matches!(entry, Active::Motion(current) if *current == kind))
                }) {
                    return;
                }
                let manager = motion();
                match kind {
                    Sensor::Accelerometer => manager.stopAccelerometerUpdates(),
                    Sensor::Gyroscope => manager.stopGyroUpdates(),
                    Sensor::Magnetometer => manager.stopMagnetometerUpdates(),
                    _ => {}
                }
            }
            Some(Active::Pressure(manager)) => manager.stopRelativeAltitudeUpdates(),
            Some(Active::Steps(manager)) => manager.stopPedometerUpdates(),
            Some(Active::Heading(manager, _delegate)) => {
                manager.stopUpdatingHeading();
                manager.setDelegate(None);
            }
            None => {}
        }
    }
}
