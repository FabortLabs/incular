# incular-bluetooth

| Contract | Status |
| --- | --- |
| Ownership | Finding, connecting to and talking with Bluetooth Low Energy devices, with fakes for tests. |
| Support | Android 8.0+, iOS, macOS, Windows 10 1709+ and Linux with BlueZ. The web in browsers based on Chromium, over HTTPS. |
| API class | application; reached as `incular::bluetooth`. |

Talks to Bluetooth Low Energy devices, such as sensors, watches and lamps, with
one API on Android, iOS, macOS, Windows, Linux and the web. Apps reach it as
`incular::bluetooth` with the `bluetooth` feature of `incular`.

```rust,no_run
use incular_bluetooth::{self as bluetooth, DeviceId, ScanFilter, Uuid};
use incular_platform::{CapabilitySupport, device::DeviceError};

const HEART_RATE: Uuid = Uuid::short(0x180D);
const MEASUREMENT: Uuid = Uuid::short(0x2A37);

async fn find_monitor() -> Result<Option<DeviceId>, DeviceError> {
    let monitors = ScanFilter::new().service(HEART_RATE);
    // Browsers let the user pick, and show the page nothing else.
    if bluetooth::capabilities().choose == CapabilitySupport::Supported {
        let chosen = bluetooth::choose(monitors).await?;
        return Ok(chosen.map(|device| device.id));
    }
    let found = bluetooth::scan(monitors).try_next().await?;
    Ok(found.map(|device| device.id))
}

async fn print_heart_rate(monitor: &DeviceId) -> Result<(), DeviceError> {
    let monitor = bluetooth::connect(monitor).await?;
    let mut changes = monitor.subscribe(monitor.characteristic(HEART_RATE, MEASUREMENT)?);
    while let Some(value) = changes.try_next().await? {
        println!("{:?}", value.get(1));
    }
    Ok(())
}
```

Dropping the stream of a scan turns the radio off, dropping a subscription tells
the device to stop, and dropping a `Connection` disconnects.

| System | Through | Finds devices with | Asks the user |
| --- | --- | --- | --- |
| Android | `BluetoothLeScanner`, `BluetoothGatt` | `scan` | yes; before Android 12 for the location, which must also be on |
| iOS, macOS | Core Bluetooth | `scan` | yes |
| Windows | `BluetoothLEAdvertisementWatcher`, `GattSession` | `scan` | no |
| Linux | BlueZ, over D-Bus | `scan` | no |
| Web | Web Bluetooth, in Chromium | `choose`, in a click handler | the user picks each device |

## Limits

- The app is always the side that connects. It cannot advertise itself.
- Descriptors, bonding and Bluetooth Classic are not covered. The systems pair
  by themselves when a device asks for it, except Windows, where the user pairs
  it in the settings first.
- An app has one connection to a device. A second one answers `Busy`.
- A `DeviceId` can be saved, but it means something to one system only: on iOS
  and macOS to one app, in a browser until the page closes. Android may have to
  hear a device once in a scan before it connects to a saved id.
- Android hears only advertisements of the old kind, not the extended ones of
  Bluetooth 5.
- In the background iOS reports each device once in a scan.
- When a device swaps its services, iOS and macOS end the connection, and the
  app connects again. The other systems do not tell.
- A browser takes 20 bytes at a time in `write_without_response`, since it does
  not tell how many fit.
- Linux answers `Busy` to `subscribe` while another program is subscribed.
- After a crash of the app Linux keeps the device connected. The next run takes
  that for the connection of another program, and leaves it on.

## Inside

- `scan` and `connection` hold what the systems have in common: they add up
  advertisements that come in parts, leave out repetitions, queue operations and
  count subscriptions. A system's file only starts things and reports back.
- `android.rs`, `apple.rs`, `linux.rs`, `web.rs` and `windows.rs` answer the
  requests that a `DeviceHost` of `incular-platform` passes on, or that a test's
  `fake` answers.
- `record` reads raw advertisements, for Android and Windows.
- `android/` is the Kotlin half, which `cargo incular` adds to the app.

`tests/bluez.rs` plays BlueZ on a bus of its own, so the Linux half is tested
without a radio. For the web, Chromium's `BluetoothEmulation` in the DevTools
protocol plays a device.
