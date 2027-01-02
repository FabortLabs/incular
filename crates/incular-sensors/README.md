# incular-sensors

| Contract | Status |
| --- | --- |
| Ownership | Motion, heading, ambient pressure and step streams with hardware availability and app visibility. |
| Support | Android, iOS, Windows and browser motion/orientation when supported; macOS and Linux return Unsupported. |
| API class | application; reached as `incular::sensors`. |

Opt-in motion and environmental sensors. Enable the facade's `sensors` feature
and use `incular::sensors::subscribe(Sensor::Accelerometer)`. Poll the
`SensorStream` or use `try_next().await`. No sensor is active unless a stream
is subscribed and the application is visible. One subscription per sensor kind;
share its readings in your app to serve multiple consumers. Only the latest
reading is retained. Stale callbacks from earlier visibility epochs are ignored.
Dropping a subscription turns off its source. Hiding pauses it and clears any
undelivered reading; showing starts a fresh sensor epoch, retaining authorization.

In Android and iOS applications, set `motion = "Why the app uses motion data"` under
`[permissions]` in `Incular.toml` (Android activity recognition for step
counting, iOS NSMotionUsageDescription). Browser motion permission may require
a click; call subscribe directly in the handler. No background collection,
persistent history, or guessed measurements.

| Sensor | Unit |
| --- | --- |
| Accelerometer | proper acceleration including gravity, m/s²; face-up stationary +9.80665 z |
| Gyroscope | right-handed radians/s |
| Magnetometer | µT |
| Compass | clockwise degrees [0, 360), device top edge, north reference reported |
| Barometer | ambient pressure hPa |
| Steps | actual cumulative counter differences while visible, since first counter sample; hidden intervals excluded |

Axes are device-native, +X right, +Y toward top, +Z outward from screen, not
automatically rotated with the UI; native reference orientation may be a
landscape tablet. Timestamps are monotonic elapsed receipt time since
subscription, not hardware timestamps or wall time.

Android SensorManager, iOS CoreMotion and CoreLocation heading, Windows WinRT
sensors, browser DeviceMotion/DeviceOrientation where hardware and permissions
allow. macOS/Linux and absent hardware return Unsupported; browser magnetometer,
barometer and steps are Unsupported. See the API docs for permission and
lifecycle details. Run the offline example `cargo run -p incular-sensors
--example latest`.
