//! A place on the earth, and how well the device knows it.

use incular_core::time::SystemTime;

/// From this radius on, in meters, a position names a part of town and not a
/// place in it. Android and iOS report a few kilometers when the user allows
/// only the approximate location.
const APPROXIMATE: f64 = 1_000.0;

/// Where the device was at [`time`](Self::time).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Position {
    /// Degrees north of the equator, from -90 to 90.
    pub latitude: f64,
    /// Degrees east of Greenwich, from -180 to 180.
    pub longitude: f64,
    /// The radius in meters of the circle the device is probably in. Draw it on
    /// a map, rather than only its middle.
    pub accuracy: f64,
    /// Only the part of town is known: the user allowed no more, or the device
    /// has no better source. Say so to the user, and do not measure a way by
    /// such positions.
    ///
    /// `permissions::status(Permission::Location)` tells which one it is, where
    /// the system does. It is `Limited` if the user can allow more.
    pub is_approximate: bool,
    /// Meters above sea level, or on some systems above the ellipsoid that GPS
    /// calculates with, which differs by up to 100 meters.
    pub altitude: Option<f64>,
    /// How many meters [`altitude`](Self::altitude) may be off.
    pub altitude_accuracy: Option<f64>,
    /// Where the device moves, in degrees clockwise from north. `None` while it
    /// stands still.
    pub heading: Option<f64>,
    /// Meters a second.
    pub speed: Option<f64>,
    /// When the system measured it.
    pub time: SystemTime,
}

impl Position {
    /// A position measured now, for hosts and tests. Set the other fields
    /// afterwards.
    #[must_use]
    pub fn new(latitude: f64, longitude: f64, accuracy: f64) -> Self {
        Self {
            latitude,
            longitude,
            accuracy,
            is_approximate: accuracy >= APPROXIMATE,
            altitude: None,
            altitude_accuracy: None,
            heading: None,
            speed: None,
            time: SystemTime::now(),
        }
    }

    /// Meters to `other` in a straight line over the ground, which can be off
    /// by half a percent: this takes the earth for a ball.
    #[must_use]
    pub fn distance_to(&self, other: &Self) -> f64 {
        const EARTH_RADIUS: f64 = 6_371_008.8;

        let (from, to) = (self.latitude.to_radians(), other.latitude.to_radians());
        let north = ((to - from) / 2.0).sin();
        let east = ((other.longitude - self.longitude).to_radians() / 2.0).sin();
        let chord = north * north + from.cos() * to.cos() * east * east;
        2.0 * EARTH_RADIUS * chord.sqrt().min(1.0).asin()
    }
}
