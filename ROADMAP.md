# Roadmap

The first release targets experimental desktop applications. The framework's
ownership boundaries are defined in the architecture contract, not Flutter parity.

## Before publication

- Complete the license decision and [release checklist](system-design/RELEASE_READINESS.md).
- Verify build checks and native scenarios for every advertised platform.
- Verify archive consumers and the docs.rs build environment; make limitations visible.

## After the initial desktop release

- Improve platform-specific native, accessibility and screen-reader coverage.
- Improve on Flutter where its users struggle:
  [suggestions, in order](system-design/FLUTTER_PAIN_POINTS.md).
- Expand tutorials and examples based on early adopter feedback.
- Track allocation, GPU residency and frame-time regressions on documented hardware.
- Add long-running input/protocol fuzzing and portable Miri coverage where supported.
- Automate API compatibility comparisons once a published baseline exists.
- Complete Android/iOS host lifecycle, input and rendering integration
  ([mobile spec](system-design/MOBILE.md), phases 0–4).
- Device APIs for all six systems, such as camera, Bluetooth, notifications and
  links ([design and order](system-design/DEVICE_APIS.md)).
- Draw YUV video and camera frames without a copy. External textures take only
  8-bit RGBA and BGRA, so a producer has to convert; Android's video player
  does it with a GL pass per frame, and GStreamer on Linux on the CPU.
- Video: captions, and HTTP headers for plain files on Windows.
- Audio: recording, and samples made while they play.
- `cargo incular`: sign and package iOS apps for devices and the App Store, and
  an app icon in `Incular.toml` (Android takes one from `platform/android`).
- Present mobile and popup windows on the compositor thread too
  (`incular_host::Compositor`), and verify threaded presentation on macOS
  (Metal) and Linux; only Windows was measured.

The web backend is experimental, and no 1.0 API stability date is promised. Defects in documented
behavior and security fixes take priority over additional widget vocabulary.
