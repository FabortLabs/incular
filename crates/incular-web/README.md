# incular-web

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Browser entry and page services over the shared desktop host. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Experimental wasm32 canvas host; WebGPU validated in Chromium, WebGL2 is the fallback backend. |

Browser adapter for Incular's shared Winit host.

A browser page is one more Winit platform. `incular-desktop` owns the event
loop, input, WGPU renderer, accessibility and teardown paths on `wasm32`
exactly as it does natively; this crate only binds windows to page canvases
and reports page-level environment and lifecycle state. It does not duplicate
or source-include the shared host.

## Building

[`cargo incular`](https://github.com/FabortLabs/incular/tree/master/tools/incular-cli)
builds the module, its JavaScript and a page, and serves them:

```text
cargo incular run web -p incular-counter-example
cargo incular build web -p incular-counter-example --dist
```

By hand, enable the facade's `web` feature with default features disabled and
build for `wasm32-unknown-unknown`, then generate the JavaScript bindings with a
`wasm-bindgen-cli` matching the locked `wasm-bindgen` version:

```text
cargo build -p incular-counter-example --profile dist \
  --target wasm32-unknown-unknown --no-default-features --features web,material
wasm-bindgen --target web --out-dir dist \
  target/wasm32-unknown-unknown/dist/counter.wasm
```

Ship the workspace's `dist` profile (size-optimized, fat LTO, stripped), not
`release`, and serve the module compressed: the `counter` module is 11.1 MB,
4.36 MB with gzip and 3.19 MB with Brotli. Compare compressed sizes before
adding a `wasm-opt` step. With Binaryen 108 its `-Oz`, `-Os` and `-O3` made
this module 6 to 7% smaller but its download 1 to 1.7% larger. The default
Inter Regular and Bold fonts share identical tables in one 776,900-byte
TrueType collection (see `default-font` below).

A page of your own loads the module with `import init from "./counter.js";
await init();`, served over HTTP. `incular::run` returns as soon as the host is
installed: the page owns the event loop and the application keeps running in
browser callbacks.

Every repository example builds this way. Examples need only the `runner`
feature, which both `desktop-host` and `web-host` enable, so one source runs
natively and in a page.

## Portable application code

- Use `incular::time::{Instant, SystemTime}`; they are `std::time` natively.
  `std::time::Instant::now` panics on `wasm32-unknown-unknown`.
- Use `incular::runtime::sleep` in spawned tasks instead of a Tokio timer.
- Do not block or spawn threads: the page has one thread, and a blocked UI
  thread never sees its reply.

`HtmlElementView` can be constructed in shared source on native builds
that include the web crate. A native mount reports that HTML embedding
requires the web and displays an error in that widget's slot. Browser
factory registration and raw DOM element callbacks are available only
on the browser target.

## Trackpad scrolling and pinching

Under `InteractiveViewer`, two-finger trackpad scrolling pans by default;
a mouse wheel zooms, and a true browser pinch zooms at the pointer. A real
held Control key is distinguished from the synthetic Control flag on pinch
wheel events. Scroll events stay discrete, including browser-delivered
momentum: Incular does not generate a second gesture or fling.

The browser adapter uses [Flutter 3.50's wheel-delta handling](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/lib/web_ui/lib/src/engine/pointer_binding.dart#L680-L833), including
legacy wheelDelta where supplied, line/page-unit conversion and device-pixel
ratio. Firefox does not expose sufficient legacy wheel metadata, so its
ordinary wheels retain mouse behavior; a reported pinch still scales.
Only the application's canvas is intercepted; existing canvas
prevent-default and native host behavior are unchanged. Native adapters can
supply `PointerScrollEvent` when their platform exposes the source.

For example, an unthemed interactive canvas can opt out of scroll-to-zoom
for trackpads (the default), while still allowing wheel zoom and pinch:

```rust
use incular::prelude::*;

fn image_canvas() -> Widget {
    InteractiveViewer::new(Widget::box_(Size::new(240., 240.), Color::rgba(36, 150, 90, 255)))
        .boundary_margin(EdgeInsets::all(200.))
        .trackpad_scroll_causes_scale(false)
        .into()
}
```

## Page integration

- `run_application` (and `incular::run`) draws the first window into a canvas
  that fills the viewport and follows browser resizes.
  `run_application_in(app, CanvasTarget::Element(id))` draws it into an
  existing `<canvas id=...>` instead, sized by the page's CSS. Either way the
  first window ignores its `initial_logical_size` and size limits.
- Later windows keep their logical size and float over the page in a
  cascade from the bottom-right corner, one canvas each. Users cannot move or
  close them; the application does, and a closed window's canvas is removed.
- Loading screens can listen for `flutter-first-frame` on `window` before
  launch. The browser host emits it once on an animation frame after the
  first primary-canvas render settles. Deferred initial renders and retriable
  surface skips do not trigger it.
- `incular-start-failed` on `window` says that the application cannot start: the
  host refused to run it, or its first window got no renderer. The console has
  the reason.
- The first window's title is the document title, and it takes keyboard
  focus at launch without scrolling the page that contains it. Canvases set `touch-action: none` so touches reach gesture
  recognizers instead of panning or zooming the page, and file drops on them
  are refused instead of navigating away.
- Keyboard: browser shortcuts (F5, F11, F12, Ctrl/Cmd+R, Ctrl/Cmd+L, page zoom
  and developer tools) stay with the browser. Text fields use the macOS
  shortcut table when the browser runs on a Mac.
- Text input: while a text field is focused, a transparent `<textarea>` sits
  at its caret and holds the page focus, so input methods compose (preedit
  and commit reach the field as IME events) and touch devices show their
  on-screen keyboard, configured from the field's input type and action.
  Ordinary key presses still reach the application as key events.
- Screen readers: semantics are off until a screen reader activates the
  visually hidden "Enable accessibility" button at the start of the page, as
  in Flutter. From then on each window's semantic tree is mirrored as
  transparent elements with ARIA roles and states over its canvas. A screen
  reader's click activates a node (or focuses a text field), focusing a node
  focuses it in the application, Enter and Space activate, and other keys
  reach the application. The application's focused node takes the page
  focus.
- `incular::web::HtmlElementView::from_tag_name("div")` embeds an HTML
  element above the WGPU canvas. Constrain it as you would a Flutter
  HtmlElementView. `on_element_created` receives the DOM element while it
  is detached, and it retains its identity on resize. Invisible tags stay
  mounted without visible area; transparent input passes through to the
  canvas. This is not inline compositing: WGPU content cannot paint over
  the DOM slot.
- For an application-defined element, register a browser factory with
  `incular::web::register_view_factory` and use
  `HtmlElementView::new("registered-type")`. The factory gets the view ID
  and optional JSON creation parameters. Use a fresh, detached element
  per mounted view; a duplicate registration keeps the prior factory.
- Background tasks (`incular::background`) run while a page is open. Chromium
  also runs them after it was closed, once the network returns or, for an
  installed app, now and then, if the page names a worker file of the app's:
  `<meta name="incular-worker" content="incular-worker.js">`. Next to the
  page, that file holds `import init from "./app.js"; self.incular = init;`
  with the name of your generated module. The app's `main` then runs in a
  service worker, without `window` or `document`, and `run` returns without
  drawing.
- Browser history: give a `Router` a `BrowserRouteInformationProvider`. The
  router starts at the route in the URL, its navigations add history entries,
  and the back and forward buttons deliver the entry they reach. Routes live in
  the URL fragment (`UrlStrategy::Hash`, any static host) or the path
  (`UrlStrategy::Path`, which needs the server to answer every route with the
  page). Paths start at the site root. If the application is served from a
  directory, name it in the page's head with `<base href="/app/">`, ending in a
  slash: the route `/settings` is then `/app/settings`. The same tag keeps
  relative addresses, such as `./counter.js`, working on every route. Off the
  browser the provider is an in-memory one starting at `/`.
- Clipboard: plain text, HTML and images. Copy and cut write the system
  clipboard (images as PNG); Ctrl/Cmd+V pastes its text, HTML and image.
  `incular::clipboard` reads and writes the browser's directly, and reports
  changes in Chromium.
- Browsers expose no system fonts. The on-by-default `default-font` feature
  embeds Inter Regular and Bold (SIL OFL 1.1, about 777 KB) and registers them
  at launch; Inter covers Latin, Greek and Cyrillic. When text needs a
  character no registered font has, the Noto font for its script (Arabic,
  Hebrew, Indic and Southeast Asian scripts, Chinese, Japanese, Korean,
  symbols, monochrome emoji, ...) is fetched once from the jsDelivr CDN and
  the text is laid out again, as in Flutter. Shared ideographs follow the
  page language. `set_font_fallback(FontFallback::Mirror(url))` fetches the
  same files (`FALLBACK_FONT_FILES`) from your own host instead, and
  `FontFallback::Disabled` turns fetching off. Fonts registered with
  `incular::text::register_application_font(bytes)` fill the generic families
  (`sans-serif`, `monospace`, ...) and act as fallback for each other. Disable
  `default-font` to ship only your own fonts; with the `incular` crate that is
  the feature `web-minimal` in place of `web`.
- Word selection and word-wise caret movement use the browser's
  `Intl.Segmenter`, which covers Chinese, Japanese and Thai; the text engine's
  own dictionaries are left out of browser builds.
- `Preferences::open` keeps settings in the origin's `localStorage`.
- `RestorationConfig::file_backed` stores snapshots in the origin's
  `localStorage` (`BrowserRestorationStore`), where a new tab finds the latest
  one, and each tab's own in its `sessionStorage`, which it restores when it
  reloads.
- `navigator.languages`, `prefers-reduced-motion` and `prefers-contrast` /
  `forced-colors` feed the runtime environment and are observed for changes.
  Winit reports the color scheme per window. A hidden page is `Suspended`
  (restoration is flushed, since the browser may discard it) and `Resumed`
  when shown again.
- The `media` feature plays videos and sounds in `<video>` elements. The renderer
  reads the frames; a video whose site forbids that shows as an element above the
  canvas.
- `incular::permissions` reads the Permissions API and asks through the feature
  itself: `getUserMedia` (whose tracks stop at once), the Geolocation API and
  `Notification.requestPermission`.
- `incular::files` picks files with an `<input type=file>`, saves with the save
  picker of Chromium browsers or as a download, and picks folders where the
  browser has a picker for them. App storage is the origin private file system.
  Safari before version 26 writes there only from a worker, which the crate then
  starts from a `blob:` address; a page with a content security policy has to
  allow it (`worker-src blob:`).
- `incular::share` opens `navigator.share`. What is in memory goes along within the
  click; other files are read first, for which browsers wait a few seconds.
- `incular::network` goes by `navigator.onLine`, and by `navigator.connection`
  for the kind where the browser has it.
- `incular::links` opens web addresses in a new tab without access to the page, and
  reports the address the page was opened with.
- `incular::badge` needs the page to be installed as an app.
- `incular::notifications` shows them through a service worker, `notifications.js`,
  which `wasm-bindgen` writes to `snippets/`. Only a worker can do so in Chrome for
  Android, add buttons, and open a page that was closed. It keeps a response in the
  page's cache storage, where a page that starts later finds it. Without the
  worker the page shows them itself, without buttons.
- Panics are routed to the browser console.

## Unsupported in browsers

These capabilities are reported `Unsupported` rather than emulated:
URI-list, file and custom clipboard formats, external drag and drop, `FileDialogService` (use `incular::files`), global shortcuts, trays,
scheduled notifications, taskbar state, single-instance ownership (launch fails with
a typed error when a policy is set), native transient popups (they stay in the
in-window overlay), window position, level, icon, decorations and display
geometry. Recursion crash logs have no filesystem to persist to, frame
capture is unavailable, and the blocking `Simulation` driver needs a second
thread. Direct Tokio access (`TokioHandle`) does not exist on
`wasm32`; application tasks run as page microtasks and `spawn_blocking` work
runs on the page thread after the current UI turn.

## Testing

`python scripts/web-smoke.py` builds every example for the browser and loads
each one in headless Chrome or Edge, with WebGPU and again with WebGL2,
failing on console errors, a missing context, no presented frame or a blank
screenshot. `--examples`, `--backends`, `--profile` and `--software`
(SwiftShader, for machines without a GPU) narrow or adapt the run. The
`Screenshots` workflow runs the WebGL2 pass on every push.
`scripts/web-notifications.py` then tries the `notifications` example's service worker,
and `scripts/web-background.py` the `background` example's. Firefox and Safari are not covered by it.

## Updating bundled Inter

Keep the original two faces and their SIL Open Font License in
`crates/incular-assets/fonts/`.
After updating the faces, run `python3 crates/incular-assets/fonts/pack-inter.py`
from the workspace root, then repeat with `--check`. The packer shares
identical tables without changing either face. Only the collection and
license are included in the published crate.
