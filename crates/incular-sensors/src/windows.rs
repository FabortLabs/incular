//! WinRT sensors. Device discovery/registration do not block the UI thread.
use crate::{Emitter, North, Request, Sensor, SensorError, Value, Vector3, normalize};
use incular_platform::device::spawn_blocking;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
};
use windows::{Devices::Sensors::*, Foundation::TypedEventHandler, core::Ref};

type Stop = Box<dyn FnOnce() + Send>;
type Sources = HashMap<u64, (Sensor, Stop)>;
static ACTIVE: LazyLock<Mutex<Sources>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn answer(request: Request) {
    match request {
        Request::Authorize(control) => control.authorize(),
        Request::Start(emitter) => {
            drop(spawn_blocking(move || {
                if emitter.is_current()
                    && let Err(error) = start(emitter.clone())
                {
                    emitter.fail(error);
                }
                Ok(())
            }));
        }
        Request::Stop(id) => {
            drop(spawn_blocking(move || {
                stop(id);
                Ok(())
            }));
        }
    }
}

fn error(error: windows::core::Error) -> SensorError {
    if error.code().0 as u32 == 0x80070005 {
        SensorError::PermissionDenied
    } else {
        SensorError::Unavailable
    }
}
fn absent(error: windows::core::Error) -> SensorError {
    if error.code().0 as u32 == 0x80070005 {
        SensorError::PermissionDenied
    } else {
        SensorError::Unsupported
    }
}

// Serialize native registration and cleanup, including interval restoration.
// A new epoch always retires the old source of the same kind first, even
// when host dispatch delivered Start ahead of the old Stop.
fn retire_previous(active: &mut Sources, emitter: &Emitter) {
    let old = active
        .iter()
        .find_map(|(&id, (kind, _))| (*kind == emitter.sensor()).then_some(id));
    if let Some(id) = old
        && let Some((_, cleanup)) = active.remove(&id)
    {
        cleanup();
    }
}

fn keep(active: &mut Sources, emitter: &Emitter, cleanup: impl FnOnce() + Send + 'static) {
    if emitter.is_current() {
        active.insert(emitter.id(), (emitter.sensor(), Box::new(cleanup)));
    } else {
        cleanup();
    }
}

fn stop(id: u64) {
    let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, cleanup)) = active.remove(&id) {
        cleanup();
    }
}

macro_rules! start_sensor {
    ($active:expr, $emitter:expr, $sensor:ident, $args:ident, $reading:ident : $reading_type:ty, $value:expr) => {{
        let sensor = $sensor::GetDefault().map_err(absent)?;
        let previous = sensor.ReportInterval().map_err(error)?;
        let interval = sensor.MinimumReportInterval().map_err(error)?.max(20);
        sensor.SetReportInterval(interval).map_err(error)?;
        let target = $emitter.clone();
        let handler = TypedEventHandler::new(move |_, args: Ref<'_, $args>| {
            if let Some(reading) = args.as_ref().and_then(|args| args.Reading().ok()) {
                let sample =
                    |$reading: $reading_type| -> windows::core::Result<Value> { Ok($value) };
                if let Ok(value) = sample(reading) {
                    target.send(value);
                }
            }
            Ok(())
        });
        let token = match sensor.ReadingChanged(&handler) {
            Ok(token) => token,
            Err(failure) => {
                let _ = sensor.SetReportInterval(previous);
                return Err(error(failure));
            }
        };
        keep($active, &$emitter, move || {
            let _ = sensor.RemoveReadingChanged(token);
            // Avoid changing an interval set by somebody else in the meantime.
            if sensor.ReportInterval().ok() == Some(interval) {
                let _ = sensor.SetReportInterval(previous);
            }
        });
        Ok(())
    }};
}

fn start(emitter: Emitter) -> Result<(), SensorError> {
    // Async WinRT discovery may complete inline; do not call it under ACTIVE.
    if emitter.sensor() == Sensor::Steps {
        let pending = Pedometer::GetDefaultAsync().map_err(absent)?;
        let target = emitter.clone();
        pending
            .when(move |result| {
                if target.is_current() {
                    match result
                        .map_err(absent)
                        .and_then(|sensor| start_steps(sensor, target.clone()))
                    {
                        Ok(()) => {}
                        Err(error) => target.fail(error),
                    }
                }
            })
            .map_err(error)?;
        return Ok(());
    }
    let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if !emitter.is_current() {
        return Ok(());
    }
    retire_previous(&mut active, &emitter);
    match emitter.sensor() {
        Sensor::Accelerometer => {
            start_sensor!(&mut active, emitter, Accelerometer, AccelerometerReadingChangedEventArgs, r: AccelerometerReading,
            Value::Acceleration(normalize::acceleration_from_negative_g(Vector3::new(r.AccelerationX()?,r.AccelerationY()?,r.AccelerationZ()?))))
        }
        Sensor::Gyroscope => {
            start_sensor!(&mut active, emitter, Gyrometer, GyrometerReadingChangedEventArgs, r: GyrometerReading,
            Value::Rotation(normalize::rotation_from_degrees(Vector3::new(r.AngularVelocityX()?,r.AngularVelocityY()?,r.AngularVelocityZ()?))))
        }
        Sensor::Magnetometer => {
            start_sensor!(&mut active, emitter, Magnetometer, MagnetometerReadingChangedEventArgs, r: MagnetometerReading,
            Value::MagneticField(Vector3::new(f64::from(r.MagneticFieldX()?),f64::from(r.MagneticFieldY()?),f64::from(r.MagneticFieldZ()?))))
        }
        Sensor::Compass => {
            start_sensor!(&mut active, emitter, Compass, CompassReadingChangedEventArgs, r: CompassReading,
            Value::Heading { degrees: r.HeadingMagneticNorth()?, north: North::Magnetic })
        }
        Sensor::Barometer => {
            start_sensor!(&mut active, emitter, Barometer, BarometerReadingChangedEventArgs, r: BarometerReading,
            Value::Pressure(r.StationPressureInHectopascals()?))
        }
        Sensor::Steps => unreachable!("steps discovery handled independently"),
    }
}

fn start_steps(sensor: Pedometer, emitter: Emitter) -> Result<(), SensorError> {
    let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
    if !emitter.is_current() {
        return Ok(());
    }
    retire_previous(&mut active, &emitter);
    let previous = sensor.ReportInterval().map_err(error)?;
    let interval = sensor.MinimumReportInterval().map_err(error)?.max(1000);
    sensor.SetReportInterval(interval).map_err(error)?;
    let target = emitter.clone();
    let sampling = Mutex::new(());
    let handler = TypedEventHandler::new(
        move |sender: Ref<'_, Pedometer>, _: Ref<'_, PedometerReadingChangedEventArgs>| {
            let _sample = sampling.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(sensor) = sender.as_ref()
                && let Ok(count) = count_steps(sensor)
            {
                target.counter(count);
            }
            Ok(())
        },
    );
    let token = match sensor.ReadingChanged(&handler) {
        Ok(token) => token,
        Err(failure) => {
            let _ = sensor.SetReportInterval(previous);
            return Err(error(failure));
        }
    };
    keep(&mut active, &emitter, move || {
        let _ = sensor.RemoveReadingChanged(token);
        if sensor.ReportInterval().ok() == Some(interval) {
            let _ = sensor.SetReportInterval(previous);
        }
    });
    Ok(())
}

fn count_steps(sensor: &Pedometer) -> windows::core::Result<u64> {
    let readings = sensor.GetCurrentReadings()?;
    let mut count = 0_u64;
    let mut found = false;
    for kind in [
        PedometerStepKind::Unknown,
        PedometerStepKind::Walking,
        PedometerStepKind::Running,
    ] {
        if readings.HasKey(kind)? {
            let steps = readings.Lookup(kind)?.CumulativeSteps()?;
            if steps < 0 {
                return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80070057_u32 as i32,
                )));
            }
            count = count.saturating_add(steps as u64);
            found = true;
        }
    }
    if found {
        Ok(count)
    } else {
        Err(windows::core::Error::from_hresult(windows::core::HRESULT(
            0x80070490_u32 as i32,
        )))
    }
}
