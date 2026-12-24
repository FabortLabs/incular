# Roadmap

The first release targets experimental desktop applications. The framework's
ownership boundaries are defined in the architecture contract, not Flutter parity.

## Before publication

- Complete the license decision and [release checklist](system-design/RELEASE_READINESS.md).
- Verify build checks and native scenarios for every advertised platform.
- Verify archive consumers and the docs.rs build environment; make limitations visible.

## After the initial desktop release

- Restore FreeType v35 hinting for Linux and Android when it can be
  distributed to registry consumers. The patch and licenses remain in
  [vendor/skrifa](vendor/skrifa/INCULAR.md). Commit `a2df3187d` has the
  renderer selector and the original `FlutterTest` pixel assertions.
- Improve platform-specific native, accessibility and screen-reader coverage.
- Improve on Flutter where its users struggle:
  [suggestions, in order](system-design/FLUTTER_PAIN_POINTS.md).
- Expand tutorials and examples based on early adopter feedback.
- Track allocation, GPU residency and frame-time regressions on documented hardware.
- Add long-running input/protocol fuzzing and portable Miri coverage where supported.
- Automate API compatibility comparisons once a published baseline exists.
- Complete Android/iOS host lifecycle, input and rendering integration
  ([mobile spec](system-design/MOBILE.md), phases 0–4).
- Recover from a lost GPU device. External textures already survive it (their
  sources are asked again with the next device), but no host makes a new
  `SharedGpuContext` for its windows yet.
- Open platform textures without a copy on macOS and iOS (`IOSurface`),
  Android (`AHardwareBuffer`) and Linux (dma-buf), as
  `GpuDevice::open_shared_texture` does on Windows.
- Present mobile and popup windows on the compositor thread too
  (`incular_host::Compositor`), and verify threaded presentation on macOS
  (Metal) and Linux; only Windows was measured.

No web backend or 1.0 API stability date is promised. Defects in documented
behavior and security fixes take priority over additional widget vocabulary.
