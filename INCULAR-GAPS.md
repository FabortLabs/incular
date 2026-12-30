# Incular gaps

Framework gaps found while building and profiling Incular DevTools
(`tools/incular-devtools`). Each entry names the symptom, where it lives and
the workaround DevTools uses today.

## Widgets and controls

- **Prelude name clash.** `incular::prelude::Key` is the widget-key trait, so
  the keyboard key must be spelled `incular::core::KeyboardKey`.

- **Animated pictures from the web stand still.** `Image::network` shows the
  first frame of a GIF or WebP; only `Image::memory` plays them
  (`ProviderImage::new_erased`). Workaround: download the bytes and use
  `Image::memory`.

- **No disk cache for web pictures on Android.** Nothing tells
  `incular_platform::set_application_cache_root` the app's cache directory
  there. Workaround: set `NetworkImageOptions::disk_directory`.

## Performance

- **Browsers decode images on the page's thread.** A large photo from
  `Image::network` holds up a frame (`incular-image/src/network_fetch.rs`).
  Workaround: ask the server for the size that is shown.
