//! The browser's geolocation.

use crate::{LocationRequest, Position, PositionSender};
use incular_core::time::{Duration, UNIX_EPOCH};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn},
    permissions::Permission,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use wasm_bindgen::{JsCast as _, prelude::Closure};
use web_sys::{Geolocation, PositionError, PositionOptions};

/// How old, in milliseconds, the first position may be.
const MAXIMUM_AGE: u32 = 10_000;

struct Watch {
    geolocation: Geolocation,
    browser_id: i32,
    _found: Closure<dyn Fn(web_sys::Position)>,
    _failed: Closure<dyn Fn(PositionError)>,
    positions: PositionSender,
    has_position: Cell<bool>,
}

thread_local! {
    static WATCHES: RefCell<HashMap<u32, Watch>> = RefCell::default();
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

fn geolocation() -> Option<Geolocation> {
    web_sys::window()
        .filter(web_sys::Window::is_secure_context)?
        .navigator()
        .geolocation()
        .ok()
}

/// Browsers have it only for pages that come over HTTPS or from localhost.
pub(crate) fn support() -> CapabilitySupport {
    CapabilitySupport::from_supported(geolocation().is_some())
}

pub(crate) fn start(request: LocationRequest, _limited: bool) {
    let Some(geolocation) = geolocation() else {
        return request.positions.fail(DeviceError::Unsupported);
    };
    let id = NEXT.replace(NEXT.get().wrapping_add(1));
    let found = Closure::new(move |position| found(id, &position));
    let failed = Closure::new(move |error: PositionError| failed(id, &error));
    let options = PositionOptions::new();
    options.set_enable_high_accuracy(!request.options.is_approximate());
    options.set_maximum_age(MAXIMUM_AGE);
    let watched = geolocation.watch_position_with_error_callback_and_options(
        found.as_ref().unchecked_ref(),
        Some(failed.as_ref().unchecked_ref()),
        &options,
    );
    let Ok(browser_id) = watched else {
        return request.positions.fail(DeviceError::Unavailable);
    };
    request.positions.on_stop(move || {
        // Later, because the app may stop from within `found`.
        drop(spawn(async move {
            stop(id);
            Ok(())
        }));
    });
    // The browser calls back later, never from within the call above.
    let watch = Watch {
        geolocation,
        browser_id,
        _found: found,
        _failed: failed,
        positions: request.positions,
        has_position: Cell::new(false),
    };
    WATCHES.with_borrow_mut(|watches| watches.insert(id, watch));
}

fn stop(id: u32) -> Option<Watch> {
    let watch = WATCHES.with_borrow_mut(|watches| watches.remove(&id))?;
    watch.geolocation.clear_watch(watch.browser_id);
    Some(watch)
}

fn found(id: u32, position: &web_sys::Position) {
    let coordinates = position.coords();
    let mut read = Position::new(
        coordinates.latitude(),
        coordinates.longitude(),
        coordinates.accuracy(),
    );
    read.altitude = coordinates.altitude();
    read.altitude_accuracy = coordinates.altitude_accuracy();
    // Not a number while the device stands still.
    read.heading = coordinates.heading().filter(|heading| heading.is_finite());
    read.speed = coordinates.speed();
    read.time = UNIX_EPOCH + Duration::from_millis(position.timestamp() as u64);
    WATCHES.with_borrow(|watches| {
        if let Some(watch) = watches.get(&id) {
            watch.has_position.set(true);
            watch.positions.send(read);
        }
    });
}

fn failed(id: u32, error: &PositionError) {
    let is_denied = error.code() == PositionError::PERMISSION_DENIED;
    // A browser that lost the position goes on looking. One that never had it
    // is most likely on a computer that has no way to tell.
    let goes_on = !is_denied
        && WATCHES.with_borrow(|watches| {
            watches
                .get(&id)
                .is_some_and(|watch| watch.has_position.get())
        });
    if goes_on {
        return;
    }
    if let Some(watch) = stop(id) {
        watch.positions.fail(if is_denied {
            DeviceError::PermissionDenied {
                permission: Permission::Location,
                can_ask_again: false,
            }
        } else {
            DeviceError::Unavailable
        });
    }
}
