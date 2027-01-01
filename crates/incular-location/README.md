# incular-location

| Contract | Status |
| --- | --- |
| Ownership | The device's position, once and as it moves, with fakes for tests. |
| Support | Android 8.0+, iOS, macOS, Windows, and Linux with the desktop portal. The web over HTTPS. |
| API class | application; reached as `incular::location`. |

Tells where the device is, with one call on Android, iOS, macOS, Windows, Linux
and the web. Apps reach it as `incular::location` with the `location` feature of
`incular`.

```rust
use incular_location as location;
use incular_platform::device::DeviceError;

async fn walk() -> Result<(), DeviceError> {
    let start = location::current().await?;
    let mut positions = location::positions();
    while let Some(position) = positions.try_next().await? {
        println!("{:.0} m from the start", position.distance_to(&start));
    }
    Ok(())
}
```

Both ask for the location permission first, if the user never answered. They run
while the app is in use; there is no location in the background. Dropping the
answer or the stream stops the search.

`Position::is_approximate` says that only the part of town is known, because the
user allowed no more or the device has no better source. `accuracy` is the radius
in meters.

| System | Source |
| --- | --- |
| Android | `LocationManager`: the fused provider from Android 12 on, before that satellites and the network. Needs no Google Play |
| iOS, macOS | `CLLocationManager` |
| Windows | `Geolocator` |
| Linux | the desktop portal, which asks GeoClue |
| Web | `navigator.geolocation` |

## Inside

- `system` is one file per platform. It gets a `LocationRequest` after the user
  allowed the location, and sends positions until the app stops listening. A
  test's `fake` gets the same request and asks nobody.
- `PositionSender` leaves out positions that `LocationOptions::every_meters`
  does not want, because not every system can.
- `android/` is the Kotlin half, which `cargo incular` adds to the app.
