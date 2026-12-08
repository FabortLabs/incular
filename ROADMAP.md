# Roadmap

The first release targets experimental desktop applications. The framework's
ownership boundaries are defined in the architecture contract, not Flutter parity.

## Before publication

- Complete the license decision and [release checklist](system-design/RELEASE_READINESS.md).
- Verify build checks and native scenarios for every advertised platform.
- Verify archive consumers and the docs.rs build environment; make limitations visible.
- `incular-wgpu` uses `skrifa::outline::Target::GrayscaleV35`, which exists only in
  `vendor/skrifa`. Before the next crates.io publish, upstream the v35 mode to
  fontations or publish the fork, or the packaged crate will not compile.

## After the initial desktop release

- Improve platform-specific native, accessibility and screen-reader coverage.
- Expand tutorials and examples based on early adopter feedback.
- Track allocation, GPU residency and frame-time regressions on documented hardware.
- Add long-running input/protocol fuzzing and portable Miri coverage where supported.
- Automate API compatibility comparisons once a published baseline exists.
- Complete Android/iOS host lifecycle, input and rendering integration
  ([mobile spec](system-design/MOBILE.md), phases 0–4).
- Present mobile and popup windows on the compositor thread too
  (`incular_host::Compositor`), and verify threaded presentation on macOS
  (Metal) and Linux; only Windows was measured.

No web backend or 1.0 API stability date is promised. Defects in documented
behavior and security fixes take priority over additional widget vocabulary.
