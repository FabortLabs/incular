//! Windows' `Geolocator`.

use crate::{LocationRequest, Position, PositionSender};
use incular_core::time::{Duration, UNIX_EPOCH};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn_blocking},
};
use std::sync::{Mutex, PoisonError};
use windows::{
    Devices::Geolocation::{
        Geocoordinate, Geolocator, PositionAccuracy, PositionSource, PositionStatus,
    },
    Foundation::TypedEventHandler,
    core::{Ref, Result},
};

/// Milliseconds between two looks, as Windows reports by time or by distance.
const INTERVAL: u32 = 1_000;

pub(crate) const fn support() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn start(request: LocationRequest, _limited: bool) {
    // The service may take a moment to start.
    drop(spawn_blocking(move || {
        let LocationRequest {
            options, positions, ..
        } = request;
        let sender = std::sync::Arc::new(Mutex::new(Some(positions)));
        if let Err(error) = watch(&sender, options.is_approximate())
            && let Some(positions) = take(&sender)
        {
            positions.fail(DeviceError::Platform {
                code: i64::from(error.code().0),
                message: error.message(),
            });
        }
        Ok(())
    }));
}

/// Taken by an error, which ends the app's stream.
type Shared = std::sync::Arc<Mutex<Option<PositionSender>>>;

fn take(sender: &Shared) -> Option<PositionSender> {
    sender.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn watch(sender: &Shared, is_approximate: bool) -> Result<()> {
    let geolocator = Geolocator::new()?;
    geolocator.SetDesiredAccuracy(if is_approximate {
        PositionAccuracy::Default
    } else {
        PositionAccuracy::High
    })?;
    geolocator.SetReportInterval(INTERVAL)?;
    let status_sender = sender.clone();
    let status = geolocator.StatusChanged(&TypedEventHandler::new(
        move |_, arguments: Ref<'_, windows::Devices::Geolocation::StatusChangedEventArgs>| {
            let status = arguments.ok()?.Status()?;
            // Turned off for all apps or for this one, or without any source.
            if matches!(
                status,
                PositionStatus::Disabled | PositionStatus::NotAvailable
            ) && let Some(positions) = take(&status_sender)
            {
                positions.fail(DeviceError::Unavailable);
            }
            Ok(())
        },
    ))?;
    let position_sender = sender.clone();
    let position = geolocator.PositionChanged(&TypedEventHandler::new(
        move |_, arguments: Ref<'_, windows::Devices::Geolocation::PositionChangedEventArgs>| {
            let position = read(&arguments.ok()?.Position()?.Coordinate()?)?;
            let sender = position_sender
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(sender) = &*sender {
                sender.send(position);
            }
            Ok(())
        },
    ))?;
    let stop = move || {
        // Windows waits for a handler that runs, which may be what called this.
        drop(spawn_blocking(move || {
            // They fail only when there is no such handler.
            let _ = geolocator.RemoveStatusChanged(status);
            let _ = geolocator.RemovePositionChanged(position);
            Ok(())
        }));
    };
    match &*sender.lock().unwrap_or_else(PoisonError::into_inner) {
        Some(sender) => sender.on_stop(stop),
        None => stop(),
    }
    Ok(())
}

fn read(coordinate: &Geocoordinate) -> Result<Position> {
    let place = coordinate.Point()?.Position()?;
    let mut position = Position::new(place.Latitude, place.Longitude, coordinate.Accuracy()?);
    position.is_approximate |= coordinate.PositionSource().is_ok_and(|source| {
        matches!(
            source,
            // A place the user typed in, or blurred for the app.
            PositionSource::IPAddress | PositionSource::Default | PositionSource::Obfuscated
        )
    });
    // Without a value, Windows gives null, which is an error here.
    let value = |value: Result<windows::Foundation::IReference<f64>>| {
        value.and_then(|value| value.Value()).ok()
    };
    position.altitude_accuracy = value(coordinate.AltitudeAccuracy());
    position.altitude = position.altitude_accuracy.map(|_| place.Altitude);
    position.heading = value(coordinate.Heading()).filter(|heading| heading.is_finite());
    position.speed = value(coordinate.Speed()).filter(|speed| speed.is_finite());
    position.time = time(coordinate.Timestamp()?.UniversalTime);
    Ok(position)
}

/// From steps of 100 nanoseconds since 1601.
fn time(steps: i64) -> incular_core::time::SystemTime {
    const UNIX_EPOCH_STEPS: i64 = 116_444_736_000_000_000;

    let steps = u64::try_from(steps - UNIX_EPOCH_STEPS).unwrap_or_default();
    UNIX_EPOCH + Duration::from_micros(steps / 10)
}
