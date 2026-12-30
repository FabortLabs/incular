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
- **No subtree memoization primitive.** A root builder that rebuilds
  rebuilds everything under it unless the caller returns the identical
  `Widget` (only `ptr_eq` or leaf equality bails out of reconciliation).
  Workaround: `shell::WidgetCache`, keyed by a hash of the region's inputs.
- **Memos are not cached in nested builders.** `Memo` binds to the runtime
  through `BUILD_SCOPE` (`incular-runtime/src/reactive.rs`), which only root
  builders enter. A memo that only a nested `Builder` reads evaluates untracked
  by the graph, so the builder subscribes to the memo's sources and rebuilds
  even when the result is equal. `Effect::mount` returns false there for the
  same reason. Workaround: read the memo or mount the effect in the root builder.
