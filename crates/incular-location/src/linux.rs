//! The desktop portal's location, which comes from GeoClue and also reaches
//! apps in a sandbox.

use crate::{LocationRequest, Position};
use ashpd::{
    PortalError,
    desktop::{
        ResponseError,
        location::{Accuracy, CreateSessionOptions, Location, LocationProxy, StartOptions},
    },
    zbus,
};
use futures_util::StreamExt as _;
use incular_core::time::UNIX_EPOCH;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn},
    permissions::Permission,
};
use std::{convert::Infallible, sync::Arc};
use tokio::sync::Notify;

pub(crate) const fn support() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn start(request: LocationRequest, _limited: bool) {
    drop(spawn(async move {
        let stopped = Arc::new(Notify::new());
        let stop = stopped.clone();
        request.positions.on_stop(move || stop.notify_one());
        tokio::select! {
            result = follow(&request) => {
                let Err(error) = result;
                request.positions.fail(device_error(error));
            }
            // The session ends with its connection to the portal.
            () = stopped.notified() => {}
        }
        Ok(())
    }));
}

/// Reports positions until the portal fails.
async fn follow(request: &LocationRequest) -> ashpd::Result<Infallible> {
    let options = CreateSessionOptions::default()
        .set_accuracy(if request.options.is_approximate() {
            Accuracy::Neighborhood
        } else {
            Accuracy::Exact
        })
        .set_distance_threshold(request.options.meters() as u32);
    // A connection of its own. The portal reports only to it, and stops the
    // search when it closes, whatever happened.
    let portal = LocationProxy::with_connection(zbus::Connection::session().await?).await?;
    let session = portal.create_session(options).await?;
    // Before the start, which may report at once.
    let mut locations = portal.receive_location_updated().await?;
    let mut closed = session.receive_closed().await?;
    portal
        .start(&session, None, StartOptions::default())
        .await?
        .response()?;
    loop {
        tokio::select! {
            Some(location) = locations.next() => request.positions.send(read(&location)),
            _ = closed.next() => return Err(ashpd::Error::NoResponse),
        }
    }
}

fn read(location: &Location) -> Position {
    let mut position = Position::new(
        location.latitude(),
        location.longitude(),
        location.accuracy(),
    );
    position.altitude = location.altitude();
    position.heading = location.heading();
    position.speed = location.speed();
    position.time = UNIX_EPOCH + location.timestamp();
    position
}

fn device_error(error: ashpd::Error) -> DeviceError {
    match error {
        // The user closed the portal's question, or an earlier answer was no.
        ashpd::Error::Response(ResponseError::Cancelled)
        | ashpd::Error::Portal(PortalError::Cancelled(_) | PortalError::NotAllowed(_)) => {
            DeviceError::PermissionDenied {
                permission: Permission::Location,
                can_ask_again: true,
            }
        }
        // Turned off in the settings, or there is no portal or GeoClue.
        _ => DeviceError::Unavailable,
    }
}
