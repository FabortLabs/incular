# Changelog

Maintainers: record user-visible changes under `Unreleased`, then move them to
a version and date when publishing.

## Unreleased

- An open `alert_dialog::Root` or modal `drawer::Root` keeps a screen reader and
  the keyboard inside. Before, the page behind could still be read and reached
  with Tab, and the page behind an alert dialog with a click. Escape, the
  system's Back and a phone screen reader's dismiss gesture call
  `on_open_change(false)`, `label` names the dialog, and the focus goes back to
  where it was. An alert dialog now lies over the whole window, in the middle
  unless its child places itself.

- Custom`cargo incular mcp` lets coding agents build, inspect, interact with and capture a selected desktop application over authenticated local DevTools; desktop `run --screenshot` saves its window PNG and stops it.

- Capture painters can draw styled paragraphs with `CanvasTextExt::draw_text` or reuse a laid-out `TextPainter` with `draw_text_painter`.

- `ItemScrollController` scrolls lists and grids to an item whose height nobody
  knows yet: `items.jump_to(500)`, `items.animate_to(ItemTarget::centered(500),
  ..)`, or `ItemScrollController::starting_at(500)` to open there without
  building the rows before it. `visible_items()` and
  `on_visible_items_changed` report what is on screen. Pass it to
  `.item_controller(&items)` on `ListView`, `GridView`, `SliverList`,
  `SliverGrid` and the lists with known extents.
- A fling or an `animate_to` no longer stops when a sliver corrects the scroll
  offset during layout.
- `ScrollDriveSample` has a new field, `finished`, for its last sample.
- `Application::on_error` retains a UI-thread error callback for the lifetime of the application, including after non-blocking mobile and web startup.

- `.masonry()` on a `GridView` or `SliverGrid` gives each tile its own height
  and puts it in the column that ends first. It builds only the tiles near the
  viewport, also after a jump. `.masonry_extents(|index, width| ..)` does the
  same for tiles of known height, such as photos, without measuring them.
- Capture a keyed painted repaint boundary or display list with `PictureCapture`, and asynchronously encode its straight-alpha pixels as PNG on native and web hosts.

- New crate `incular-markdown`, as `incular::markdown` with the feature
  `markdown`. `Markdown::new(text)` shows CommonMark with tables, task lists and
  strikethrough, unstyled and selectable. A text that grows, or a
  `MarkdownDocument` that gets `push`ed to, parses and builds only its last
  block again. HTML stays text, images load nothing, and only `http`, `https`
  and `mailto` links open.
- Native network images report the actual transport attempts to DevTools, including redirects and conditional requests, without reporting cache hits or coalesced image loads. Web Fetch and injected clients remain explicitly labeled adapter requests. Transport debug dumps stay out of the local Console.

- DevTools shows instrumented application HTTP separately from its WebSocket traffic. The authenticated local UI displays bounded paths, query names and app-written tracing messages; automation and diagnostic reports retain the stricter projection. HTTP bodies, URL userinfo/query values/fragments and header values are omitted. Tracing capture uses an app-installed DiagnosticsTracingLayer or explicit subscriber opt-in, never an implicit global subscriber.

- `cargo incular size` says what makes a built app big: its sections, crates,
  functions and embedded files such as fonts, and the Cargo features of
  `incular` that take out large parts. `size android`, `size ios`, `size web`
  and `--file` list the files of the package or site too, raw and compressed.
  `--json` writes a report and `--compare` shows what changed since one.
- `[[shortcuts]]` in `Incular.toml` are actions behind the app's icon on
  Android, iOS, macOS, Windows and Linux, and `incular::icon_shortcuts::set`
  changes them while the app runs. Each opens one of the app's links.
  `incular::badge::set` shows a number on the icon, and
  `incular::store_review::request` asks the app's store for its review prompt;
  on Android that takes the `store-review` feature.
- `incular::web_auth::open(url, redirect)` opens an external browser for OAuth
  sign-in and returns an exact state-bound callback or cancellation. Supports
  native Apple sessions, Android Custom Tabs (including cold-start callback
  recovery), IPv4 loopback on Windows/Linux and same-origin web popups;
  never embeds a web view or exchanges tokens.

- Opt-in `incular::sensors` streams for accelerometer, gyroscope, magnetometer, magnetic/absolute heading, pressure and observed steps. Latest-only readings pause on application hide and resume with new epochs; unavailable hardware reports Unsupported.

- New apps include Clippy warnings for UI-blocking or browser-incompatible
  calls. Debug builds also identify a builder that repeatedly creates retained
  signal state at the same Rust source line, without release overhead.

- Retained Gaussian filters keep two separated damage regions and redraw
  disjoint scissors in one pass; axis-aligned foreground and single-stage
  backdrop morphology likewise patch changed texels with exact scratch
  halos. Complex footprints, intersecting halos and unproven projections
  retain the conservative full/union paths.

- Long texts cost less. A scrolled frame of a page with 5,000 selectable
  paragraphs took 1.25 ms and now takes 0.2 ms, as a layout no longer repaints
  a selection area that has no selection. Editors without an edit to group
  cost a frame nothing, so finding the next deadline of 10,000 takes 0.01 µs
  instead of 90. A paste of 16 MB needs half the memory and less than half the
  time. Caret positions in a long text convert to UTF-16 three to ten times
  faster, and an obscured editor no longer copies its text while an input
  method composes (`crates/incular-text/benches/long_documents.rs`,
  `crates/incular-runtime/benches/text_pages.rs`).
- Glyph masks reuse space in older resident atlas pages before opening or
  evicting a page, without moving existing placements. Multi-page memory
  trims scan glyph placements once and preserve their retirement order,
  avoiding repeated scans while retaining the same page generations and
  protection rules.
- Changing one cell of a table whose columns fit their content takes about a
  quarter less time, and finding a child of an explicit sliver list by its key
  reads only as far as that child, as in Flutter
  (`crates/incular-widgets/benches/layout.rs`).
- Sparse backdrop panels look up nearby static rectangle contributors in
  original paint order rather than repeatedly scanning every rectangle.
  Adjacent hard-clipped rectangle batches share a scissor only when no
  primitive reaches its previous scissor edge. A proven first opaque
  full-surface fill in a direct pass uses the attachment clear. Provably
  invisible placements of simple retained layer-image recordings defer
  their GPU raster until a visible occurrence needs it; uncertain effects,
  transforms, formats, and invalid capture preconditions keep the old path.
- Web apps work better with a screen reader. The field that is being edited
  goes by its name, and on a computer the reader can read its text. Sliders and
  scrollable lists can be adjusted through the reader, links carry their
  address, a modal dialog says that it is one, a change in a live region is
  announced, and `lang`, `aria-controls` and identifiers
  (`data-incular-identifier`) reach the page.
- On the web, a changed list moves only the accessibility elements that are out
  of place: adding one to 10,000 makes 1 insertion instead of 10,001. A dropped
  `sleep` takes its timer from the page at once, and moving the caret at the
  end of a 1 MB text no longer counts the text before it.
- Cold tessellation of many independent path contours skips whole-contour
  winding probes that cannot affect the sample, with the identical mesh
  and a linear fallback for small or overlapping geometry. The opt-in
  experimental hard-edge path raster also emits sparse winding spans
  directly through existing rectangles instead of a dense GPU mask or mesh.

- A `Signal` or `ValueNotifier` that nothing observes takes half the memory, 55
  bytes instead of 110 for a number, and is made in half the time. Reading the
  same signal many times in one build subscribes once.
- Retained recordings of one exact full opaque rectangle share a tiny
  same-format GPU raster instead of allocating full source textures;
  explicit captures still have their requested dimensions.
- Linux video avoids remapping and uploading the same decoded sample
  again when several views or a paused window draw it at different sizes.
  New samples, seeks, failed uploads, device changes and release stay fresh.

- DevTools attributes large batches of retained pictures through a temporary
  layer index instead of rescanning every picture at each render node. First
  owner, missing layers and duplicate positions keep the same meaning.

- Native Vulkan: opt-in experimental scroll viewport pixel reuse for proven
  opaque, pixel-aligned retained lists. Off by default; unsupported scenes
  and backends keep full redraw.

- Web: browser trackpad wheels now carry their device kind, fractional
  position/distance, and discrete pinch scale. Two-finger scrolling pans
  `InteractiveViewer` by default; pinch zooms at the pointer, while real
  Control+wheel stays a scroll signal. Browser momentum is not replayed.
  Hosts can use the shared `PointerScrollEvent`; legacy wheel input stays
  supported.

- CLI: archive release symbols by exact build identity and version; symbolize
  Linux/Android ELF, Apple dSYM, Windows PDB and browser Wasm reports locally.
  Android release AABs include and verify full native Play symbols.

- Windows can select `FrameRatePreference::Automatic`, `AtMost`, or a native
  `Exactly` preference through `WindowOptions::frame_rate` and
  `WindowHandle::set_frame_rate`. Scheduled animation frames are paced without
  starving input or idle wakes. Android 11+ and iOS 15+ request native cadence
  while active; exact-rate requests on desktop/web return Unsupported.

- Windows Precision Touchpads emit native pan/zoom through an owned
  DirectManipulation viewport, without double inertia. Linux retains its
  explicit unsupported native gesture capability until the backend exposes
  reliable source data.

- Controls follow the text direction around them. In right-to-left text sliders,
  progress bars and meters fill from the right, switches turn on to the left,
  dividers swap their indents, and the `CompositeController` in tabs, toolbars
  and groups runs from right to left. `slider::Root::rtl` and
  `CompositeController::rtl` still override it. `drawer::Root` opens at the end
  of the line by default. `Side::Start` and `Side::End` name the sides for
  drawers and popups, and `ControlIcon::ChevronStart` and `ChevronEnd` point
  back and forward. Popups and the arrow keys of menus now follow the nearest
  `Directionality`; before, they followed the app's language alone.
- Desktop screen readers read a field by character, word and line, and follow
  the caret and the selection in it. Before, they got its text only as a whole.
  The same goes for `Widget::selectable_text`. A character is what the user
  sees as one, such as an emoji with its skin tone, and passwords stay in the
  application. Nothing of this is worked out while no reader is running.
- MediaQuery observes desktop and web clock-format preferences, macOS display
  inversion, supported desktop screen-reader preferences, Linux reduced-motion
  fallbacks, and web root font sizing without counting browser zoom twice.

- `Keep::new(inputs, build)` leaves a subtree alone while its inputs compare
  equal: a parent that rebuilds for something else neither builds, lays out nor
  paints it. Signals and inherited values read below still update it. DevTools
  uses it for its sidebar and top bar.
- `[permissions]` in `Incular.toml` declares what the app asks the user for,
  once for every system: `camera = "Scan receipts."` writes the Android
  manifest entries and the iOS and macOS usage descriptions. `[links]` does the
  same for the URL schemes and web domains that open the app, on Android, iOS,
  macOS and Linux. On macOS an app that declares any of these is built and run
  as an `.app` bundle.
- `incular::permissions` asks for the camera, the microphone, the location and
  notifications with the same calls on Android, iOS, Windows, macOS, Linux and
  the web: `request(Permission::Camera).await?.is_allowed()`. `status` looks
  without asking and `open_settings` opens the system's page. What the app
  forgot to declare is an error that names the missing line, not a crash. On
  iOS and macOS each permission is a Cargo feature, such as
  `permission-camera`.
- `Memo`, `Effect` and `Action` work in builders nested below the application
  root, such as `Builder`. Before, a memo read only there was not cached and
  its builder rebuilt even when the result stayed the same, `Effect::mount` did
  nothing, and an action could not be dispatched. An effect that several
  builders mount now ends with the last of them instead of the first.
- `incular::device` holds what the device APIs share, for those who write their
  own too. `DeviceEvents` is a bounded stream that stops the device when it is
  dropped and counts what a slow reader missed. `on_ui_thread`, `spawn` and
  `spawn_blocking` work from any thread without a context. A `DeviceHost` takes
  the calls to the system, or to a test: `permissions::fake(|request|
  request.answer(PermissionStatus::Granted))` answers until it is dropped.
- `incular::android::native` gives crates a JNI environment on any thread, the
  current activity, `start_activity_for_result` and the intents that open the
  app; `incular::ios::native::view_controller` gives the controller to present
  from.
- `Preferences::<Settings>::open("com.example.app")` is a `Store` that saves
  itself: its values load before the first frame, and each change is written in
  the background on Android, iOS, Windows, Linux, macOS and the web. New,
  renamed and unusable fields fall back to defaults one by one.
- On Windows, a window that changes size shows the new size and its picture
  together. It used to show the old picture, cut off or beside an empty strip,
  for a frame or more. A resize waits at most 100 ms for its frame. Popups draw
  right after their size changes.
- `incular::clipboard` reads and writes the clipboard: `read_text`,
  `write_text`, `read`, `write`, `changes` and `capabilities` work from any
  thread and without a context on every platform, with `fake_memory` for tests.
  Android and iOS now carry HTML, images and files too. Android apps with their
  own manifest need the provider `dev.incular.ClipboardProvider` to copy images
  and files.
- New `DataTransfer::html`, `image`, `html_value`, `image_value` and
  `files_value`.
- `incular::biometrics` checks the user by fingerprint or face on Android, iOS,
  macOS, Windows, Linux and the web, with the new `biometrics` feature.
  `verify("Open your diary").await?` goes on only for a recognized user;
  `VerifyOptions::biometrics_only` refuses the device's PIN. In browsers it
  uses a passkey that it makes at the first check, over HTTPS.
  `biometrics::fake` answers in tests.
- `incular::files` picks files, photos and folders, saves files and keeps the
  app's own files, with the same calls on Android, iOS, Windows, macOS, Linux
  and the web.
- File dialogs on Linux also show files whose extension is in capitals.
- External textures draw YUV frames without converting them first.
  `GpuDevice::create_yuv_texture` and `GpuTexture::write_yuv` take planes from
  CPU memory with every renderer; `open_io_surface`, `open_shared_texture`,
  `open_dma_buf`, `open_hardware_buffer`, `import_texture`,
  `import_d3d11_texture` and `import_yuv_planes` take them on the GPU, and
  `copy_browser_frame` takes a browser's `VideoFrame`.
  `GpuTexture::with_yuv_color` sets matrix and range.
- **Breaking (`incular-wgpu`):** `DmaBuf` has a list of `planes`. Move `fd`,
  `stride` and `offset` into one `DmaBufPlane`.
- `incular::screen::keep_on()` keeps the screen on until its result is dropped,
  and `incular::haptics::play(..)` plays a haptic effect, on every system that
  can. The others answer `Unsupported`.
- New crate `incular-location`, as `incular::location` with the feature
  `location`. `current()` tells where the device is and `positions()` goes on as
  it moves, on Android, iOS, Windows, macOS, Linux and the web. Both ask the user
  first, and `Position::is_approximate` says when only the part of town is known.
- `incular::share` opens the system's share sheet with text, a link and files on
  Android, iOS, macOS, Windows and the web. Linux has none and answers
  `Unsupported`.
- `incular::network` tells whether the device is connected to a network, how, and
  when that changes, on Android, iOS, macOS, Windows, Linux and the web. Queries on
  screen that are stale or failed load again when the network is back. Android
  apps now declare `ACCESS_NETWORK_STATE`, which asks the user nothing.
- `incular::links` opens addresses in other apps and reports the links that
  open yours, on Android, iOS, Windows, macOS, Linux and the web. The outermost
  `Router` follows incoming links by itself;
  `Application::set_link_routing(false)` or `bridge_activation_routes` turns
  that off. On Windows the app registers the schemes under `[links]` when it
  starts.
- `Query` loads and caches server data on Android, iOS, Windows, Linux, macOS
  and the web: `Query::new(("user", id), move ||
  fetch_user(id)).watch(context).state()` is `Loading`, `Ready` or `Failed`. A
  `QueryCache` shares results by key, refreshes stale ones, retries with
  backoff, loads page by page, and shows changes before they are saved.
- Futures given to `spawn`, `spawn_into` and `Action` need not be `Send` in
  browsers, so they can await `fetch`.
- `cx.formats()` writes numbers, percentages, ranks, dates and times as the
  user does: `cx.formats().date(day, DateStyle::Long)`. It follows the language
  of the application, the region of the user and the 24-hour clock.
  `MessageNumber::with_digits` rounds by the digits that a number prints with,
  so that 1.005 becomes 1.01.
- `cargo incular new` writes an `AGENTS.md` that tells coding agents the app's
  layout, commands, core patterns and common mistakes. `init` writes it too when
  it creates an app, and keeps one that is there.
- Apps that depend on an Incular checkout build again: a new app resolved
  `icu_segmenter` 2.4, which renamed the data markers `incular-segmenter` uses.
- Long lists keep less memory: two repeated paddings, backgrounds or
  constraints that hash alike no longer replace each other in the cache that
  shares them. A list of 1,000 cards is 575 KB smaller.
- `cargo incular add button dialog` copies components from
  [Incular UI](https://github.com/FabortLabs/incular-registry) into
  `src/ui`, with everything they need. The code is then the app's own.
  `search` and `view` show what there is, `diff` compares it with the app's
  copies, and `update` replaces only the files the app has not changed.
  `[registry]` in `Incular.toml` chooses another registry or directory.
  Components come in groups too: `magicui/marquee` goes in
  `src/ui/magicui/marquee.rs`. Icons come one at a time:
  `icons/lucide/house` is `HOUSE` in `src/ui/icons/lucide.rs`, and
  `cargo incular icons` finds them by name or lists the libraries by maker.
- Left and right arrow keys in long documents now locate the caret through
  the layout's line index, keeping the same position at soft wraps.
- `ListTile`, `CheckboxListTile`, `RadioListTile`, `SwitchListTile`, the chips,
  `SegmentedButton`, `ToggleButtons`, `CarouselView`, `SimpleDialogOption` and
  the destinations of `NavigationBar`, `NavigationRail` and `NavigationDrawer`
  show ink as in Flutter: the hover and focus colours fade in, and a press
  starts a ripple where the pointer is. List tiles showed nothing at all.
- **Breaking (`incular-material`):** `InkWell` has Flutter's properties and ink.
  `color` is gone: put a `Material`, `Ink` or `Container` around it.
  `overlay_color` takes a `WidgetStateProperty`, for one colour
  `WidgetStateProperty::all(color)`, next to the new `hover_color`,
  `focus_color`, `highlight_color`, `splash_color`, `splash_factory`,
  `border_radius`, `on_long_press`, `on_hover`, `mouse_cursor` and `autofocus`.
  `InkResponse` is a type of its own, with a round highlight and a splash that
  may leave it.
- Material buttons have Flutter's state colours and elevations. Hover, focus and
  press put 8%, 10% and 10% of the button's foreground over a background that
  stays the same; the elevation is 0 for a `FilledButton`, 1 for an
  `ElevatedButton` and 6 for a `FloatingActionButton`, and rises under a mouse;
  disabled buttons are 12% of `on_surface`.
- `ThemeData`'s default `hover_color`, `focus_color`, `highlight_color` and
  `splash_color` are Flutter's neutral ones instead of tints of the primary
  colour.
- The ripple of a button goes on when the press rebuilds the page.
- `IconButton`, `FloatingActionButton`, `PopupMenuButton`, `ButtonSegment`,
  `DataColumn`, `BottomNavigationBarItem` and `NavigationDestination` show their
  `tooltip`. It was only read to screen readers, or not used at all.
  `PopupMenuButton` says "Show menu" unless told otherwise, as in Flutter; an
  empty text turns that off.
- **Breaking (`incular-material`):** `Tooltip` is Flutter's: it fades in and out,
  appears after a long press on a touch screen, waits as `wait_duration` says,
  closes on a tap, and has Flutter's colours without a shadow. The theme's
  `tooltip_theme` applies. `TooltipController` and `TooltipTriggerMode` are now
  those of `RawTooltip`: `LongPress` is the default mode, a mouse shows the
  tooltip in every mode, and `controller` and `focus_node` of the builder are
  optional.
- An open tooltip without a controller of its own stays open when its parent
  rebuilds.
- `CarouselView` items shrink at the edges of the viewport, down to
  `shrink_extent`, and `item_snapping` snaps to items, as in Flutter. Items are
  built as they come into view and are never wider than the viewport.
  `CarouselController::animate_to_item` is new.
- The destinations of a `NavigationDrawer` scroll when they do not fit, below its
  header. They ran past the bottom edge.
- `PopScope` and `BackButtonListener` work in an app without routes, such as one
  that returns its content straight from `Application::new`. They did nothing
  there, so Android's Back left the app.
- `VideoPlayerController`, `VideoPlayer` and `VideoProgressIndicator`: Flutter's
  `video_player`. The new `media` feature of `incular` plays with each system's
  own player: Media3 on Android, AVPlayer on iOS and macOS, `MediaPlayer` on
  Windows, GStreamer on Linux and a `<video>` element on the web.
  `set_media_player_platform` puts your own player, such as FFmpeg or mpv, behind
  the same widgets.
- `AudioPlayer` plays music and sound effects from an address, a file or memory,
  with the same players.
- Android apps are built against and target API level 36, which Media3 needs. The
  first build downloads the platform if the SDK lacks it, and Gradle has to be
  8.11.1 or newer. On tablets, Android 16 ignores the preferred orientations of
  such apps.
- `cargo incular run android` replaces a copy of the app that was signed with
  another key, such as another computer's debug key, as Flutter does. It failed
  with `INSTALL_FAILED_UPDATE_INCOMPATIBLE`.
- `cargo incular build android --release` builds a release. It ran Gradle's debug
  task, so the APK was debuggable, which makes Android check every JNI call and
  leave the Kotlin shell unoptimized. The release type also drops unused Kotlin
  and Java code. `[android] signing` names your key, and `--bundle` makes the
  `.aab` that Google Play takes. Without a key the APK has Android's debug
  signature, as before. The file is now
  `app/build/outputs/apk/release/app-release.apk`.
- Android apps are less than half as large: the counter example's APK goes from
  57.5 to 23.3 MB. The app's library exported every public Rust function, so the
  linker could not drop any code of the framework. `--dist` strips the library's
  symbols, which it did not on Android.
- `[network] cleartext` and `cleartext-domains` in `Incular.toml` allow plain HTTP
  on Android and iOS, which their media players, web views and HTTP clients refuse
  by default.
- `platform/android/AndroidManifest.xml`, `res` and `proguard-rules.pro` next to
  `Incular.toml` add to the generated Android project, and `[ios.info]` takes
  nested tables, so an app can set anything `Incular.toml` has no key for.
- A crate can bring Kotlin sources and Maven artifacts to the Android apps that
  use it, with `[package.metadata.incular.plugin.android]` in its `Cargo.toml`,
  also for one of its Cargo features only.
- **Breaking (`incular-widgets`):** a popup closed by Android's Back is told
  `TransientDismissReason::Back`, not `Escape`, and `TransientDismissPolicy` has a
  `back` switch. Add `back: true` to a policy written out in full, or build it from
  `TransientDismissPolicy::interactive()`. An open tooltip no longer uses up a Back.
- Android 13 and later ask an app about Back while it has only a
  `BackButtonListener` or a callback on its `RootBackButtonDispatcher`. They left
  the app without asking, unless a route or a `PopScope` claimed Back.
- `TextTheme`'s roles have the weights, letter spacing and line heights of
  Flutter's Material 3 type scale. They only had its sizes, so labels and titles
  were too light and lines too close. Text in a `MaterialApp` or `Material`
  inherits `body_medium` with them, which makes its lines 20 px high.
- **Breaking (`incular-material`):** `NavigationBar`, `NavigationRail` and
  `NavigationDrawer` look as Flutter's do in Material 3. A pill grows behind the
  icon of the selected destination (the whole row in the drawer), icons and
  labels take their colors from the `ColorScheme`, and a press anywhere in a
  destination selects it. The rail widens and narrows over 200 ms and places its
  destinations with `group_alignment`. New: `indicator_color` on all three and in
  the component theme, `NavigationRail::use_indicator`, and
  `NavigationBar::{background_color, height, animation_duration}`. The rail's and
  drawer's `build(&ControlTheme)` are gone; convert the widget with `Widget::from`.
- **Breaking (`incular-material`):** a `PopupMenuButton` menu covers its button,
  with the item of the initial value on it, and lines up with the edge of the
  window it is closer to, as in Flutter. Use
  `position(PopupMenuPosition::Under)` to open it below the button. The value
  type needs `PartialEq`. A `DropdownButton` opens with its value over the
  button.
- `PopupMenuDivider` is a thin line in the theme's color instead of a grey
  block, and a menu is as tall as its items and dividers.
- A `SearchAnchor` view covers its anchor and grows out of it, fills the window
  on phones, focuses its field, and has a working back button and a button that
  clears the query. It opened below the anchor. Without `view_constraints` it is
  two thirds of the window high.
- `search_suggestion` is a `ListTile`, so a press anywhere on the row picks the
  suggestion. Only its text reacted.
- **Breaking (`incular-widgets`):** `TransientPlacementMode` has `Over` and
  `TransientAlignment` has `NearestEdge`; the mode is no longer `Eq` or `Hash`.
  `TransientPlacement::over` places a popup over its anchor.
- `ExpansionTile` and `ExpansionPanelList` animate their size, colors and gaps
  as Flutter's do, instead of jumping. An expanded tile has a divider above
  and below. A tile without a controller stays open when the page around it
  rebuilds.
- The time picker's dial has a hand. It turns to the time, follows a drag to
  any minute, and shows the 24-hour format's afternoon on an inner ring. The
  dialog keeps its time when the page around it rebuilds.
- **Breaking (`incular-material`):** `Icons` has all 8,825 icons of Flutter's
  `Icons`, in the four Material styles, instead of 21 text stand-ins such as
  `"⚙"`. They are `MaterialIcon` values: use one as a widget, or in
  `Icon::new`, where it was the text of a `Text`. The lowercase aliases are
  gone. The outlines are path constants in the new `incular-material-icons`,
  so an application contains the icons it names and no icon font.
- The Material widgets paint Material's icons where they had text stand-ins:
  data tables, expansion tiles, steppers, date pickers, search, reorderable
  lists, segmented buttons, animated icons and the back, close and drawer
  buttons.
- **Breaking (`incular-material`):** `IconButton::new` takes a widget, such as
  `Icons::ADD`, instead of a string, and `IconButton::icon` is gone. Write
  `IconButton::new(Text::new("+"))` for a text label.
- `Icon::match_text_direction` mirrors an icon in right-to-left text.
- **Breaking (`incular-controls`):** controls without a `ControlThemeScope`
  above them follow the brightness of the platform, or of the nearest
  `MediaQuery`, and `ControlTheme::default()` is the light theme. Both were
  always dark. Put `ControlThemeScope::new(ControlTheme::dark(), child)` above
  the controls to keep them dark.
- **Breaking (`incular-material`):** `RawMaterialButton::padding` pads the
  child as well, as in Flutter, not only a label. Drop the padding where it
  had no effect.
- Dropping a row in a large `SliverReorderableList` updates the positions
  between the source and destination and moves its measured height once.
  Even a short move used to search the whole order for every item.
- An item dragged with `reorder_item` or `draggable` paints above everything
  on the page and outside the clip of the list it came from until it has
  settled, as Flutter's drag feedback does. Later items used to cover it, and
  a card vanished at the edge of its column.
- `RawMaterialButton::border_radius` rounds the fill, the hover and pressed
  overlays and the focus ring.
- The controls `TextField`, `TextArea` and `DocumentEditor` take a
  `focus_node` and `autofocus`.

- **Breaking (`incular`, `incular-runtime`, `incular-widgets`):**
  `install_performance_overlay`, `PERFORMANCE_OVERLAY_KEY` and
  `performance_overlay_placeholder` are gone. Put
  `PerformanceOverlay::all_enabled()` in the tree instead. An installed
  overlay vanished when the application rebuilt; the widget stays. Its rows
  are aligned at their start.
- `IntrinsicHeight` around a `Row` with `Expanded` children is as tall as they
  need at the width the row gives them. It measured each at the row's whole
  width, which cut off wrapped text.
- **Breaking (`incular-material`, `incular-controls`):** `Slider`,
  `RangeSlider`, `LinearProgressIndicator`, `Progress` and `Meter` fill the
  width their parent gives them, as in Flutter, instead of being 180 px wide
  (or at most 480 for `RangeSlider`). Give them a width with `width` or
  `track_extent`, or put them in a `SizedBox`, to keep the old size.

- Indeterminate `LinearProgressIndicator` and `CircularProgressIndicator` move
  as Flutter's do, and repaint for it without a rebuild or a layout. The
  linear track is secondaryContainer. The circular one has no track unless it
  is given a color, and its stroke is centered on the edge of its box.

- An open controls `Drawer` dims the page behind it, takes its panel color
  from the theme, and keeps the page's state when it opens or closes.

- The caret of a controls `TextField` or `TextArea` has the color of its text
  instead of always being white, which light themes hid.

- The field inside a Material `InputDecorator` takes all the width that the
  icons and texts beside it leave.

- `DefaultTextStyle` takes one element instead of two, and a button, a
  `ListTile` or an `AppBar` one for its text style and its icon theme
  together.

- The icons built-in controls draw (check, close, plus, minus and the
  chevrons) have Material's thin shapes and the space its 24 px grid leaves
  around them. `ControlIcon::icon` gives the bare `Icon`, and
  `ControlIcon::DropDown` is the triangle of a drop-down button.

- `DropdownButton` and `DropdownMenu` show Flutter's 24 px drop-down
  triangle, and a `DropdownButton` centers its value or hint beside it. Its
  `style` also applies when it has an item height.

- A decorated Material `TextField` lines its text up with its label, shows
  helper, error and counter text below the outline instead of inside it,
  colors them for the theme, and draws an `InputBorder::Underline`, the
  default, as a line along the bottom instead of a square box.

- Buttons with an icon and a label (`FilledButton::icon`,
  `FloatingActionButton::extended_with_icon` and the rest) are as wide as
  their content instead of filling the width they are offered.

- `NavigationRail` stacks each label under its icon unless it is extended, so
  labels fit an 80 px rail.

- `Card::outlined` takes its border color from the scheme's outlineVariant,
  and a selected `ListTile`, `RadioListTile`, `CheckboxListTile` or
  `SwitchListTile` no longer tints the whole tile. `ListTile::selected_tile_color` still tints it.

- Text and icons given to a button, `ListTile` or navigation destination as
  widgets take its foreground color, as in Flutter. Unstyled buttons have
  Material 3's colors: `ElevatedButton` is primary on surfaceContainerLow,
  `TextButton` and `OutlinedButton` are primary, `FloatingActionButton` is
  onPrimaryContainer on primaryContainer, and `IconButton` takes the color of
  the icon theme around it, or onSurfaceVariant.

- Windows can belong to other windows, as with Flutter 3.50's window
  controllers. `WindowOptions::dialog`, `satellite`, `popup` and `tooltip`
  open each kind: a dialog with a parent is modal and centered on it (a
  sheet on macOS), a satellite follows its parent, and popups and tooltips
  sit at an anchor and close by themselves. `shrink_wrap()` gives a window
  the size of its content.

- `WindowRegistry::of(context)` opens windows from any widget and returns a
  `WindowController`. `WindowDelegate` decides whether a window may close and
  hears when it is gone. `WindowHandle` gained `set_parent`, `set_placement`
  and `offset_from_parent`, and `WindowScopeData` a `parent`.

- `Fullscreen::BorderlessOn(display)` fills a chosen display.

- `PlatformMenuItem::provided` puts one of the system's own menu items, such
  as About, Hide, Quit or the Services menu, in a macOS menu bar. Other
  systems leave these items out.

- `RouteTransition::open_upwards` and `RouteTransition::fade_upwards` are
  Flutter's two design-neutral page transitions.

- A page no longer plays its secondary animation when a dialog or popup opens
  over it, as in Flutter. `Route::can_transition_to` and
  `can_transition_from` choose which routes move together.

- `Application::observe_status_bar_tap` reports taps on the iOS status bar,
  so a page can scroll to its top.

- A text field inside a `GestureDetector` takes the taps on it, as in Flutter,
  so a page can dismiss the keyboard on taps outside its fields. The detector
  used to take them all.

- A key press that a shortcut or `KeyboardListener` handled no longer types its
  letter into the focused text field. Ctrl+Alt shortcuts did.

- `OverlayPortal::overlay_child` accepts a `Positioned`, which places itself
  in the overlay.

- `BuildContext::dispatcher` returns the dispatcher that brings work back to
  the UI thread.

- `KeyedSubtree::ensure_unique_keys` gives the items of a list keys from their
  positions.

- `WidgetStateMouseCursor` has the ready-made cursors `clickable`,
  `adaptive_clickable` and `textable`.

- `request_focus` restores a minimized window first.

- On X11, `WindowObservedState::visible` becomes true once the window is on
  screen. It stayed false until the window was next moved or resized.

- `MouseCursor` has every cursor of Flutter's `SystemMouseCursors`, such as
  `Wait`, `Help`, `ZoomIn` and one for each resize direction, and `Hidden`.
  Hidden hides the cursor only over its region. Android tablets with a mouse
  and iPads with a trackpad show them too.

- The buttons of a text field's toolbar work where the toolbar covers the
  field. A tap there moved the caret instead. Toolbars on touch screens
  scroll sideways when their buttons do not fit.

- Motion follows the system's reduced motion setting on iOS, which does not
  turn off every animation as Android's does.

- `WindowController::of(context)` controls the window that shows a widget. On
  phones it also takes Flutter's `SystemChrome` requests:
  `set_preferred_orientations`, `set_system_ui_mode`,
  `set_system_ui_overlays`, `restore_system_ui_overlays` and
  `set_switcher_description`. `Title` names the app in Android's recent apps.
  `Application::observe_system_ui_change` tells when the user brings hidden
  bars back.

- Text input works on iOS: the keyboard with its suggestions, dictation,
  autocorrection and trackpad caret, hardware keys, undo by shaking or three
  fingers, spell checking, the system text menu, Live Text, copy and paste
  with other apps, and passwords the keyboard fills in. The content moves
  with the keyboard.

- Incular follows the iOS settings for dark mode, text size, bold text,
  contrast, inverted colors, motion and switch labels, and iPad trackpads and
  mice hover, scroll and zoom.

- Android text fields spell check with the phone's checker, offer other apps'
  text actions such as Translate, share, and take pictures and GIFs from the
  keyboard.

- Android apps can hide the system bars and lock the rotation, avoid folds,
  hinges and cutouts, and follow the settings for contrast, inverted colors,
  touch tolerance and the 24-hour clock.

- A field with autofocus takes what the user types right after an Android app
  starts. The first letters were lost when the keyboard connected twice.

- VoiceOver, Switch Control, Voice Control, Speak Screen and Full Keyboard
  Access now read and operate an iOS app, as with Flutter: elements with their
  traits, named actions, escape gesture and adjustable values, lists that
  scroll by page, text fields that speak what is typed, and pages announced by
  name. UI tests find an element by its `Semantics::identifier`.

- TalkBack, Switch Access and other Android accessibility services now read
  and operate an app, as with Flutter: every widget with semantics is a view
  of its own that they can visit, press, adjust, scroll and edit. Passwords
  are read as bullets, pages are announced by name, and custom actions show
  in the TalkBack menu. `uiautomator` finds a view by its
  `Semantics::identifier`.

- `Application::semantic_node_at` finds the topmost semantic node at a point,
  and `MobileAccessibilityProjection::with_masked_passwords` publishes an
  obscured field's length and selection without its text.

- `AndroidView`, `UiKitView` and `AppKitView` show views of the system on
  Android, iOS and macOS. Make them with a Kotlin `PlatformViewFactory`, or with
  `register_view_factory` in `incular::ios::native_views` and
  `incular::macos::native_views`, or name a class such as `"UISwitch"`. They
  take part in Incular's gestures, focus and accessibility, and show above
  everything Incular draws.

- `[android] sources` and `dependencies` in `Incular.toml` add your own Kotlin
  or Java and the Maven artifacts it uses to an Android build.

- Screen readers get one node for annotations that belong together, by
  Flutter's rule. A labelled switch, a `GestureDetector` around a button or a
  text field in a labelled wrapper was two or three stops and is one, with
  every action still going to the widget that offers it. Annotations stay
  apart if both say the same kind of thing, such as two tap actions, or if
  one is a `container`, has an `identifier` or sits in a popup.

- A focused button, switch, checkbox or radio button tells screen readers
  that it has the focus. A role around a `GestureDetector` no longer hides
  its tap, and a button in `MergeSemantics` says its text once.

- `RestorationConfig::forget_when_closed` restores state on Android and iOS as
  Flutter does: it is back if the system ended the app, and gone if someone
  closed it.

- Password managers fill and save the fields of an `AutofillGroup` together on
  Android and iOS. Android knew of none of the fields, and iOS only of the one
  with the keyboard. `Runtime::autofill_fields` and `Runtime::autofill` are
  what an embedder needs for it.

- Resizing a window while another one animates no longer ends the app on Linux,
  macOS, Android and iOS. WGPU took the other window's frame for a GPU that
  does not finish.

- Apple Pencil can write in text fields on an iPad (Scribble), select and
  delete text there, and tap a field to start. iOS 17 also puts the marks of
  its corrections on the text instead of the corner of the screen.
  `EditableText::stylus_handwriting_enabled(false)` keeps the pencil out.

- Announcements reach the screen reader without any setup. Forms and
  autocomplete say their errors and results on Windows, macOS, Linux, iOS and
  the web, where they were silent unless the app installed a
  `SemanticsAnnouncementHost`. `SemanticsAnnouncer::of(context)` lets an
  app announce something itself.

- VoiceOver and TalkBack go back to the item they were on when a page
  closes. `Runtime::accessibility_focus` is the node the reader is on.

- An iOS app no longer crashes when VoiceOver, Voice Control or a UI test
  first asks for its elements.

- On iOS, pages are drawn at the screen's scale instead of enlarged from a
  smaller picture, nothing is drawn in the background, and iPad apps rotate
  every way.

- On Android, the keyboard comes back after the system recreates the
  activity, pages follow the keyboard as it slides, and a changed display size
  applies at once. System bars and orientation survive recreation, accents
  typed on a hardware keyboard combine, and a paste leaves the caret after the
  text.

- Screen readers read a slider's place as a percentage.

- `Texture` shows textures that already live on the GPU, such as video or
  camera frames, without a copy through memory. Register one with
  `TextureRegistration::set_external_texture(external_texture(source))` and
  call `mark_frame_available`, or `notifier()` from another thread.
  `GpuDevice` opens the textures of other APIs: `open_shared_texture` a DXGI
  handle on Windows, `open_io_surface` an `IOSurface` on macOS and iOS,
  `open_dma_buf` a dma-buf on Linux, and `open_hardware_buffer` an
  `AHardwareBuffer` on Android. They must be 8-bit RGBA or BGRA, not YUV. sRGB
  textures do not work on WebGL2. See the new `external_texture` example.

- Applications go on after the GPU device was lost, because a driver was
  updated, reset or crashed, or a browser took the context away. Every window
  gets a new renderer and keeps its state. They used to stay frozen or blank.
  `GpuTextureSource::release` tells a texture source to let go of the device,
  and `GpuDevice::lose` tries a loss out.

- `TextDocumentLayout::lines_between` returns only the lines near the requested
  span, plus one on each side. It returned every line of each paragraph that the
  span touched, so a very long paragraph was painted in full.

- Framework errors reach the browser's console on the web. They were written to
  standard error, which a page does not have. `incular_core::console_error!`
  prints to either.

- A press in the padding of a text selection handle also reaches the field
  behind it, as in Flutter: a vertical drag there scrolls the editor and a tap
  places the caret. Only the visible part of the handle takes the whole press.

- Material's `TextField` is one Tab stop. It took two: one for the field and one
  for the editor inside it.

- iOS: the app waits for submitted GPU work when it enters the background, where
  the system ends an app that still draws. `SharedGpuContext::wait_for_submitted_work`
  and `MobileEngine::finish_gpu_work` do that for other hosts.

- Android: a hardware keyboard types characters that need a modifier, such as
  `@` with AltGr. Apps generated by `cargo incular` set an empty
  `android:taskAffinity`, as Flutter's do, so another app cannot place its
  activities in their task.

- Text on Windows finds symbols such as `⚙` and `✎`, which showed as boxes, in
  Segoe UI Symbol.

- `Slider` centers its track and thumb, and no longer cuts off a thumb thicker
  than the track. The thumb is always round, and `theme.slider.radius` rounds
  the track.

- Material `Badge` places its label where Flutter does, a small
  `FloatingActionButton` no longer cuts off its child, sliders have the accent
  color on their thumb, and `InputDecorator` starts its label at the left
  unless `floating_label_alignment` centers it.

- `Text::color` wins over the color of the nearest `DefaultTextStyle`, which
  used to replace it.

- Debug builds report overflowing children through `FlutterError`, as Flutter
  does, so the console and error handlers get them. They only showed as a
  striped pattern before.

- An error that every frame repeats is reported once instead of filling the
  console.

- A layout that refreshes part of the tree on its own no longer leaves the
  widgets above it waiting for layout. `RepaintBoundary` images failed to
  record in that state, and the next frame laid out again for nothing.

- The child of a `FittedBox` appears as soon as it gets an area, instead of
  staying hidden when only its own size changed.

- Content that moves or fades in a window keeps moving while a native popup
  of that window is open, and a scene drawn inside another `LayerTree` keeps
  its place.

- Emoji and other colour glyphs are drawn in their own colors, from layered
  outlines and gradients (`COLR`) as well as bitmaps (`sbix`, `CBDT`). They
  used to be filled with the color of the text. As in Flutter, a gradient or
  a stroke on the text leaves them alone. `FontHandle::has_color_glyphs`
  tells whether a font holds any.

- Rounded and other soft clips stay soft while a backdrop filter is on
  screen, and filters, shadows and clips treat content in a shared picture
  like any other content.

- Long gradients no longer come out up to a color step off on graphics cards
  that blend between table entries in coarse steps.

- An `Opacity` around a single shape, and a faded shadow with an inner, outer
  or solid blur, blend the way they do in Flutter. Their colors could be one
  step too dark.

- A no-break space, or another Unicode space that the font lacks, takes the
  width of that font's own space, as in Flutter. It used to come from a
  fallback font.

- On Android, the launch screen stays until the app has something to show.
  The window used to be black in between.

- `Application::observe_memory_pressure` also reports that an Android app went
  out of sight. Since Android 14 that is often the only warning before the
  system ends an app.

- Screen readers and other accessibility tools can tap a Material text field
  to edit it, and tapping it again brings back a keyboard that was closed.

- On iOS, the launch screen that `UILaunchScreen` describes stays until the
  app has something to show, instead of an empty window in between.

- In a browser, an application that panics while it is created says why in
  the console. It used to say only `unreachable`.

- Password managers see a form that takes the place of another widget. When
  that was a Material text field, for example, they were offered no fields.

- Thin tracks and other rounded rectangles with corners of about one pixel
  have the same soft edges on every graphics driver.

- Wavy text decorations at some heights no longer turn into a solid bar.
  Strokes that keep going forward, such as waves and chart lines, are built
  as one strip along the path.

- `incular-wgpu`: text is fitted to pixel rows as Flutter's is on each
  platform. On Windows, small sizes of the system's fonts and many others now
  have crisp horizontal strokes with eight steps of smoothing across, as
  `DirectWrite` draws them. Linux, Android and the web use light
  auto-hinting, and macOS and iOS draw outlines unhinted. The new
  `GlyphHinting` and `GlyphAtlas::with_hinting` select another platform's
  look, for example to compare screenshots.

- Text decorations start their pattern over, and take their place and
  thickness from the font, at every run of one font and direction, as in
  Flutter. Mixed scripts and fallback fonts used the first font's.

- `SemanticsDebugger` draws what Flutter's does: a white box for the view and
  for every node, outlines that are thicker the more levels are inside and
  have Flutter's colours, centred labels clipped to their node, and a disc
  where the pointer went down.

- `incular-runtime`: debug builds, and release builds with `devtools`, answer
  Flutter's named service extensions through
  `Application::call_service_extension`. `on_service_event` reports their
  changes, and `register_service_extension` adds an application's own. With
  `devtools`, `Application::widget_inspector_service` and the `inspector.*`
  extensions browse, select and edit the live widget tree.
- `Application::reassemble` is available in debug and `devtools` builds, not only
  with `hot-reload`.
- `incular-widgets`: debug dumps of the element, render and layer trees in
  Flutter's layout. Size diagnostics (`set_debug_paint_size`) draw the green
  axis guides of every visible sliver.
- `incular-core`: `FlutterError::set_error_presenter`, `DiagnosticsNode::name`
  and `DiagnosticsNode::is_filtered`.
- `incular-image`: `ImageStreamCompleter::fail_with_stack` and
  `ImageStream::error_stack`. `precache_image` passes the stack trace to its
  error handler, or to the framework report.
- Password fields on phones show the last typed character for a moment unless the
  system turns that off, now also on iOS and in phone browsers. Turning it off
  hides a visible character at the next cursor tick.
- `WindowRegistry` implements `Default`: a registry without windowing, which
  lists no windows and refuses to open one with `WindowOpenError::Unsupported`.
- `PlatformViewController::dispose` returns `false` if the view was already gone.

- **Breaking (`incular-core`, `incular-runtime`):** `RestorationKey` and
  `WindowRestorationId` implement `FromStr` instead of `TryFrom<&str>`. Write
  `text.parse()` or `RestorationKey::new(text)` where you called `try_from`.

- **Breaking (`incular-platform`):** `WindowOptions` has the new fields
  `parent` and `placement`, `WindowObservedState` has `offset_from_parent`,
  and `Fullscreen`, `WindowOperation` and `WindowOptionsError` have new
  variants. Use `..Default::default()` in struct literals. Tooltip, popup and
  satellite windows now need a parent and a placement; use their
  constructors.

- **Breaking (`incular-widgets`):** `PlatformMenuSnapshotNode` has the new
  field `provided`. A `PlatformMenuDelegate` that offers system items
  implements `provides`; without it they are left out.

- **Breaking (`incular-widgets`):** the `WindowPositioner` types are defined
  in `incular-platform`. The `incular` paths stay the same.

- **Breaking (`incular-config`):** `WindowSizePolicy` has the new variant
  `ShrinkWrap`.

- **Breaking (`incular-runtime`):** `WindowError` has the new variants
  `UnknownParent` and `UnsupportedKind`. `NativeAuxiliaryPlacement` and
  `Application::native_auxiliary_placement` are replaced by
  `Application::window_placement`. A native host must apply the operations
  `SetParent`, `SetPlacement` and `SetEnabled`, and call
  `Application::settle_window_focus` once it has delivered pending events.

- **Breaking (`incular-runtime`):** `MemoryPressureSubscription` is now
  `SystemEventSubscription`, which status bar taps share.

- **Breaking (`incular-desktop`):** `plan_auxiliary_window` takes a
  `WindowPlacement`, and `AuxiliaryWindowGeometry` has `owner_frame`. A
  `WindowPositioner` offset is in logical pixels and is now scaled; on a
  display at 150% it was a third too short.

- **Breaking (`incular-gestures`):** `MouseCursor` has many new variants. Add
  a wildcard arm to a `match` on it.

- **Breaking (`incular-platform`):** `WindowOperation` has the new variants
  `SetPreferredOrientations`, `SetSystemUiMode`, `SetSystemUiOverlays`,
  `RestoreSystemUiOverlays` and `SetSwitcherDescription`, and
  `WindowControlCapabilities` the fields `preferred_orientations`,
  `system_ui_mode` and `switcher_description`. A host answers operations it
  does not support with `PlatformOperationError::unsupported()`.

- **Breaking (`incular-mobile`):** `MobileEnvironment` has new fields for the
  user's accessibility settings, touch tolerances, folds and display corners.
  Use `..Default::default()` in struct literals.

- **Breaking (`incular-android`, `incular-ios`):** `AndroidAccessibilityAdapter`
  and `IosAccessibilityAdapter` are gone. The shells now contain the whole
  bridge; a host of its own can use the `AccessibilityBridge` in either
  crate's `accessibility` module.

- **Breaking (`incular-platform`, `incular-mobile`):** `PlatformEvent::InputAt`,
  `PlatformViewPointerEvent` and `TouchSample` have the new field `embedder_id`,
  the host's own number for the native event. Pass 0 if the host does not number
  its events.

- **Breaking (`incular-widgets`):** nested `Semantics` merge into one node
  where they are compatible, and a label on a `Semantics` around a `Text` is
  read before the text and not instead of it. Set `container(true)` on what
  needs a node of its own, and `exclude_semantics(true)` where the label
  replaces what is below. `Simulation` also finds a node by one line of its
  merged label.

- **Breaking (`incular-semantics`):**
  `SemanticState::hit_test_children_outside_bounds` is gone. Popups are found
  outside the box of their anchor without it.

- **Breaking (`incular-runtime`, `incular-platform`):** `RouteOutlet` follows
  the screen reader by itself, so `bind_ios_accessibility_focus`,
  `bind_android_accessibility_focus` and `unbind_accessibility_focus` are
  gone; delete the calls. So are `AccessibilityFocus`,
  `AccessibilityFocusNotice`, `AccessibilityFocusMessageError` and
  `SemanticsService::restore_route_focus`: read
  `Runtime::accessibility_focus`, and take `SemanticsEvent::Focus` from
  `Runtime::set_semantics_event_handler`.

- **Breaking (`incular-mobile`):** `TouchSample` and `ScrollSample` carry the
  `time` of the sample instead of its `age`, so a fling keeps its speed when
  the page is slow to handle the samples before it. An embedder passes
  `sample_time(now, age)`, or `Instant::now()` where it passed zero.

- **Breaking (`incular-rendering`, `incular-wgpu`):** `PaintCommand` has the
  new variant `ExternalTexture`, and `RendererError` has `ExternalTexture` and
  `DeviceLost`. Add an arm to exhaustive matches.

- **Breaking (`incular-host`):** `PresentOutcome` has the new variant
  `DeviceLost`. A shell then calls `HostSurface::detach` for every window,
  drops its `SharedGpuContext`, and gives each window a renderer of a new one
  with `HostSurface::attach`.

- **Breaking (`incular-widgets`):** a `View` below another explicit `View`
  reports a framework build error instead of being accepted as a scope. Open a
  side view with `ViewAnchor::with_view`, or drop the inner `View`. Debug
  builds also reject a `CompositedTransformFollower` between an
  `OverlayPortal::overlay_child_layout_builder` portal and its overlay, with
  `TreeError::LayoutDiagnostics`: move the follower out of that path, or
  position the overlay from the layout info.
- **Breaking (`incular-widgets`, `incular-semantics`):** the semantic node of a
  text editor no longer lists `SemanticActionKind::Focus`; Material's text
  field offers it instead, as in Flutter. Assistive technology can still focus
  a bare editor. Check with `SemanticNode::supports_action` instead of reading
  `actions`. `SemanticState` has the new public field `implicit_focus`.
- **Breaking (`incular-image`):** `ImageErrorListener` and the closures given to
  `set_unhandled_error_reporter` take the stack trace of the failure as a
  second argument, `Option<Rc<str>>`. Change `|error| …` to `|error, _| …`.
- **Breaking (`incular-mobile`):** `MobileEnvironment::briefly_show_password` is
  an `Option<bool>`; `None` means that the system has no such setting. Change
  `true` to `Some(true)` and `false` to `Some(false)`.
- **Breaking (`incular-devtools-protocol`):** the protocol version is 6, with the
  new `RequestMethod::CallServiceExtension`, `ResponsePayload::ServiceExtension`
  and `TargetEvent::ServiceEvent`. Add arms for them to exhaustive matches, and
  update the application and DevTools together.

- Recorded pictures take fewer allocations: a picture's only command is kept
  inside its list, and a picture that only changes size keeps its recording.
  A custom painter whose single command changes updates about 20% faster.

- Every element takes one allocation less, 10 of about 80 for a button.

- Stacks, rows, columns and wraps that clip get their clip layer when they
  first overflow, and buttons that paint nothing get no picture. A page of 100
  buttons keeps about 3% less memory. `WidgetTree::render_compositing_layer`
  returns the clip of such a widget only while it overflows, as in Flutter.
  `BuildContext::moved_to` now also panics in release builds when the two
  contexts come from different roots.

- A desktop window with a running animation no longer keeps a processor core
  busy between frames: a page with only a progress indicator took about 16 ms
  of CPU time per frame and takes 1 to 1.5 ms now.

- An open menu or other popup costs much less while something beside it
  animates. It is measured only when it changes, and a popup in a window of
  its own, or the window it belongs to, is drawn only when its content
  changes. With an open dropdown an animation ran at 30 frames per second and
  keeps 60 now.

- Popups in windows of their own (menus, dropdowns, dialogs with a shadow)
  draw their content in place. It was shifted by the popup's position in its
  owner, so a dropdown lost its first entries. A window that shows part of a
  scene uses the new `WgpuRenderer::set_scene_origin`.

- **Breaking (`incular-rendering`):**
  `DisplayList::begins_with_opaque_surface_rect` takes the surface as a
  `Rect` in the list's coordinates instead of a `Size`. Pass
  `Rect::from_origin_size(Offset::ZERO, size)` for a surface that starts at
  the list's origin.

- **Breaking (`incular-core`):** a dependency consumer now lives in its
  `BuildContext` instead of a registry, which saves memory for every
  element. `BuildContext::for_related_consumer` and
  `boundary_for_consumer` no longer take a `ConsumerId` and always create a
  new consumer. To move an existing consumer to another place in the tree,
  use `context.moved_to(&place)`. `BuildContext::for_consumer` is gone; use
  `BuildContext::new`.

- **Breaking (`incular-core`):** `ArenaId::from_parts` panics for a
  generation above `ArenaId::MAX_GENERATION`, which no arena hands out, so
  that an optional id fits in 8 bytes. Use `ArenaId::try_from_parts` for
  parts read from outside the process.

- **Breaking (`incular-core`):** `Invalidation` (`DirtyFlags`) is stored in a
  `u8` instead of a `u16`. Only code that uses its raw `bits` changes.

- Applications can follow their lifecycle as with Flutter's
  `AppLifecycleListener`: `Application::on_app_lifecycle` takes callbacks for
  when the user leaves or returns, when all windows are hidden or shown, and
  before the application exits. `app_lifecycle()` on `Application` and
  `BuildContext` gives the current state and callbacks for part of the
  application's life. Every platform reports the states Flutter
  reports there; before, no host reported any.
  - `on_exit_requested` is asked before the last window closes, if that exits
    the application, and before macOS quits it. It may answer later, for
    example after asking the user about unsaved work.
    `Application::request_exit()` asks the same question.
  - An application none of whose windows can be seen stops drawing frames.
  - Leaving a Linux application now takes the keyboard focus from its focused
    widget until the user returns, as on Windows and macOS. A Windows
    application no longer loses an autofocused widget's focus at launch.

- **`incular-windows`:** sleep suspends the application and saves its
  restoration data, as on macOS.

- **Breaking (`incular-desktop`):** `DesktopPlatformServices::application_active`
  is replaced by `app_lifecycle_state`, which returns Flutter's state and is
  asked once per turn of the event loop. The default suits platforms where
  the focused window decides.

- **Breaking (`incular-mobile`):** `MobileEngine::lifecycle` is replaced by
  `app_lifecycle`, which takes an `AppLifecycleState`: `Active` becomes
  `Resumed`, `Suspended` becomes `Paused`, and entering the foreground is
  `Inactive`. `BackOwnership::on_activity_lifecycle` in `incular-android`
  returns the same type.

- **Breaking (`incular-text`):** `TextClusterSpan` takes 16 bytes instead of
  20, which every character of a document or code editor saves. Build one
  with `TextClusterSpan::new(start..end, left, right, rtl)`, change its bytes
  with `with_source`, and read `end()` and `is_rtl()` instead of the `end`
  and `rtl` fields.

- **Breaking (`incular-rendering`):** a `PaintCommand` takes 64 bytes instead
  of 128 and a `Brush` 16 instead of 72, because the rare large values are
  now shared. To migrate:
  - build a gradient brush with `Brush::from(gradient)`; the gradient
    variants hold an `Arc`;
  - `PushClipOval::clip_transform`, `PushMorphology::stage`,
    `PushMatrixFilter::{matrix, filtered_bounds}`, `PushBlur::sample_bounds`,
    `PushColorFilter::filter`, `PushImageColorFilter::filter`,
    `PushCanvasLayer::paint` and `PushShaderMask::shader` hold an `Arc`;
  - `PushBackdropFilter` and `LayerKind::BackdropFilter` keep their `blur`,
    `matrix` and `image_filter` in one `effect: Arc<BackdropEffect>`, and
    `effect.is_active(enabled)` replaces `backdrop_stage_is_active`.
- **Breaking (`incular-rendering`):** `LayerTree::set_children` takes
  anything that can be read as `&[LayerId]` and returns nothing. `vec![…]`
  still works; an array or a borrowed list saves its allocation. Name the
  type of a list that you `collect()` for it.

- **Breaking (`incular-widgets`):** `RawTooltip::layer_link_ref` is gone. To
  let something else follow a tooltip's anchor, create the `LayerLink`
  yourself and pass it to `RawTooltip::layer_link`.

- A `DropdownMenu` opens when you click it, and typing filters its entries.
  Giving it or a `DropdownButton` a menu width or height no longer panics.

- A Material `TextField` with an `on_tap` callback takes focus and text when
  clicked. The callback used to take the click away from the editor.

- **Breaking (`incular-accessibility`):** `MobileAccessibilityNode::semantic`
  is an `Arc<SemanticNode>`, shared with the adapter's own copy of the tree.
  Reading its fields works as before; clone the node with
  `SemanticNode::clone(&node.semantic)` to own or change it.

- Repainting a label or other picture in a window that also holds a scrolled
  list or a moving layer now updates only that picture instead of walking the
  scene. With 10,000 sibling layers it takes 0.5 µs instead of 1.8 ms.

- `incular-rendering`: painting very deeply nested widgets no longer
  overflows the stack. Layout and paint already moved to a new stack segment
  when the thread's ran short, but the compositor walked the recorded layers
  without looking: 120 to 150 nested decorated `Container`s crashed a debug
  build on a 2 MiB stack, and 400 to 800 a release build on 1 MiB. Every
  compositor walk now checks: flattening, culling, effect bounds, linked
  leaders, annotations, image capture and the debug dump. The helper behind
  it is now `incular_core::recursion`, for framework crates.

- Scrolling while assistive technology listens takes about half the CPU time
  per frame: rows that only moved keep their reading order, and plain layout
  widgets skip the semantic pass. The desktop, mobile and web accessibility
  adapters keep a few bytes per node instead of a second copy of the tree.

- Web: accessibility elements that only moved are repositioned instead of
  rewritten, and one set of listeners serves all of them. Four closures leaked
  for every element that was removed.

- Mounting text that wraps, or is cut by an ellipsis or a line cap, takes
  about 40% less time. It was shaped and laid out twice, once only to learn
  its natural width, which `TextLayout::natural_width` now returns.

- Labels that state no style of their own share the one they inherit instead
  of merging and keeping a copy each.

- A rebuild skips every part of the tree that it describes again as it was,
  not only single widgets and shared children. Rebuilding a page of 30 rows
  of nested widgets in which one text changed takes half the time (121 µs
  instead of 242 µs), and its other rows no longer collect their semantics
  again. Widgets with new closures still update, so share a callback to have
  its widgets skipped.

- `Directionality`, `MediaQuery`, `DefaultTextStyle`, `IconTheme`,
  `ScrollConfiguration` and `ControlThemeScope` tell the widgets that read
  them only about a different value, as in Flutter. Every rebuild around one
  used to update all of its readers.

- A rebuild that passes through layout widgets, builders and unchanged scopes
  collects the semantics of what changed below them, not of the whole page.
  With assistive technology listening, changing one text in a page of 30
  rows takes about 0.14 ms instead of 0.39 ms together with the two entries
  above.

- Rebuilding a parent whose children did not change takes about 9% less time:
  each child is compared before anything is prepared for its update, and
  children keyed by rising numbers need no hash set to rule out duplicates.

- Buttons, checkboxes and text fields mount with about 40% fewer allocations.
  Opening a page of them takes about 9% less time.

- Reusing a long editor's current layout skips comparisons with older
  versions. Looking up a 10,000-line document after a few edits took
  0.18 µs, down from 26 µs.

- Closed tooltips, menus and text field popups no longer cost time in every
  frame. Typing into one of 30 text fields takes 16% less time per frame.

- A text field mounts five elements fewer: its context menu and selection
  handles exist only while they show. A ghost, primary or danger button with
  just a label mounts one fewer.

- A tooltip on a page no longer makes every fade and move on that page record
  the whole scene again.

- Closed tooltips, dropdown menus and dialog handles no longer build their
  content on every rebuild. A dropdown menu used to build every entry.

- Rebuilding a component no longer goes through the bookkeeping of a lazy
  list. Inherited scopes keep their values in place and one environment
  instead of two.

- Widgets that blend with what is below them copy only the area they cover
  before drawing, not the whole window.

- Native D3D11 records only the state that a draw changes, and binds a
  sampler only when it is another one.

- Rows of a lazy list mount with fewer allocations and keep less memory, and
  rows that scroll in or out below a `NotificationListener` no longer renew
  every scroll subscription.

- Grayscale images decode into one buffer instead of two, and text in one
  instance of a variable font shares the instance's axis location.

- `FontHandle::face_index` is no longer a `const fn`; font handles share
  their face and take half the memory.

- `SemanticsTree::exported_since` and `MobileAccessibilityUpdate::nodes_and_moves`
  let an accessibility adapter skip changes no platform receives and tell
  moved nodes from changed ones.

- Translation, scale, rotation, opacity and blur controllers share one
  allocation per idle controller. They create animation state on the first
  animation or explicit request for its handle. Writing a value directly
  needs no animation state.

- Animations, transforms and opacities that have settled no longer rewrite
  their layers on every frame. 100 settled nodes take 2.6 µs instead of
  7.6 µs.

- Frames that animate a few items among many with `.motion(...)` no longer
  search the ancestors of every item. Moving one of 1,000 deeply nested
  items takes 0.41 ms instead of 0.84 ms, and moving all of them 38% less.

- Scrolling a list takes about 9% less CPU time per frame, and rebuilding
  widgets 2 to 7% less. Changing every text in a list of 10,000 takes 20%
  less.

- Frames that repaint or move an anchored popup among thousands of siblings
  take 20 to 25% less time.

- Widget trees use less memory: about 37% less per list row while assistive
  technology listens, and about 30% less otherwise. Mounting makes about 40%
  fewer allocations. Laying out many distinct labels makes 58% fewer.

- Windows: apps built with native D3D11 are about 450 KB smaller. They embed
  their shaders compressed and no longer load `d3dcompiler_47.dll` at
  startup, unless the build machine has no FXC.

- Windows: changes to displays, the work area, high contrast, animation
  preferences and input devices are now noticed as they happen. The event
  loop's message hook never received those broadcasts. The displays are no
  longer enumerated on every turn of the event loop.

- An unchanged frame showing a retained layer image, as a snapshot widget
  draws, is no longer rendered and presented again.

- Building a page's content takes less work: builders no longer send a layout
  request up through ancestors that already wait for layout, their content is
  validated once instead of twice, and inherited values are found faster.
  Switching between two pages of the Material gallery runs 11% fewer
  instructions than before.

- **Breaking (`incular-material`):** `CoreThemeData::typography` is an
  `Rc<Typography>`. Reading it works as before; to replace it, wrap the value
  in `Rc::new`. Themes now share the component defaults they do not change,
  which saves about 85 KB for every theme after the first.

- `MaterialApp` builds the default light theme only when it has no theme of
  its own.

- `FrameStatistics::latest_us` is the newest frame. It was the slowest one.
  A profiler that keeps no frame history no longer reserves 56 KB for it.

- **Breaking (`incular-controls`):** `current_control_theme` returns the shared
  `Rc<ControlTheme>` instead of a copy. Reading it works as before; to change
  it, start from `(*current_control_theme(context)).clone()`. Buttons,
  switches and checkboxes no longer keep a theme of their own, and
  `Button::build_shared` builds a button without copying it or the theme.

- The web Counter has 250 KB (2.5%) less code. The framework's rarely long
  lists share one sort instead of compiling one for each kind of element, and
  the three places that read glyph outlines share one copy of the font code.
  `incular_core::compact_sort::CompactSort` is that sort, for applications
  that want the same. `LayerId`, `SemanticNodeId` and
  `CustomSemanticsActionId` now implement `Ord`.

- Building a page no longer climbs to the top of the window once for every
  builder on it. Switching between two pages of the Material gallery takes
  2.4% fewer instructions. Rebuilding a page after a change no longer climbs
  to its scroll view for every builder either: toggling a checkbox there
  takes 1.6% fewer.

- Replacing a page and flinging a list take about 5% fewer instructions.
  Removed content leaves the retained scene in one step, scopes with the same
  `MediaQuery` share one table of its values, and nothing is marked for the
  semantics tree while no assistive technology listens.
- A rebuild passes unchanged layout widgets faster: toggling a checkbox or
  updating a list takes 7 to 8% fewer instructions in the Material gallery.
  Widgets that read nothing from their context no longer collect dependencies.
- Laying out highlighted text on a long line now skips clusters outside
  each background. With 8,192 alternating highlights, one layout made 80
  allocations instead of 8,271.
- The platform's fonts are looked up on a thread of their own while the window
  and the GPU device open. The Counter example shows its window 12 ms earlier
  on a Linux machine with 119 fonts and a software GPU; before, reading them
  was 70% of the CPU work up to the first frame.
- `Widget::stateful_builder` and `stateful_layout_builder` build again when
  their revision returns to the value of the build before the last one. It
  was taken for the revision already on screen.
- Switching pages in the Material gallery takes 4% fewer instructions and 12%
  fewer allocations: inherited values are tracked without hash tables, Material
  buttons and chips copy less, and render objects with equal paddings,
  constraints, alignments and backgrounds share one configuration. The
  renderer's share takes 17% fewer instructions, with half as many queue
  writes and new bind groups.

- Icons, checks and other shapes of a page that is opened again within ten
  seconds reuse the GPU mesh of the last visit. The renderer's share of
  switching between two pages of the Material gallery takes 25% fewer
  instructions. The renderer also no longer keeps a second, CPU copy of every
  mesh, so memory reports have no "Path meshes (CPU)" entry any more.

- Removing a row from a list copies the rows that remain into the next
  frame's scene. Any wrapper that draws nothing used to make the scene start
  over: replacing one of 200 rows took 53 µs and now takes 39 µs.

- Scrolling a page under an app bar no longer walks every layer of the
  window to find the app bar's annotation. Only the layers above annotated
  ones are visited.

- Repainting content inside an open anchored popup, or inside a rounded,
  oval or path clip with smooth edges, now updates just that content in the
  retained scene. It used to record the scene again: with 200 rows behind the
  popup that took about 17 µs and now takes 0.25 µs, whatever the scene's
  size.

- Frames in which several labels or other pictures repaint in place, up to
  256 of them, now update just those in the retained scene. Two repaints
  among 10,000 siblings took 1.4 ms and now take under 1 µs.

- A window showing an anchored popup, tooltip or menu no longer walks its
  whole scene on every frame. Unchanged frames reuse the last scene, and
  frames that move the anchor walk only what changed.

- Finding the Tab order beside a tall focusable pane no longer repeatedly
  scans the whole form. With 10,000 controls and the pane on the right,
  collecting and ordering the focus targets took 6.5 ms, down from 184 ms.

- Building the focus order of a large group of controls that mixes reading
  directions no longer copies the group for every directional run. With
  10,000 members it takes 11 ms instead of 132 ms.

- Inserting more than 256 rows into the middle of a measured extent index
  (`MeasuredExtentIndex::insert`) no longer moves the measured rows that
  followed the insertion point ahead of some of the new rows, which gave
  variable-height lists wrong offsets after a large insertion.

- Headless WGPU renderers now compile pipelines on demand or during explicit
  warm-up. Opening a native window still precompiles common pipelines.

- WGPU now samples the intended image and texel when several images share
  a draw, including nearest-neighbor samples on exact texel boundaries.
  Solid rectangles also match isolated rendering under nested opacity.

- GPU animations with zero duration now wait for their scheduled start
  before jumping to the end value.

- Desktop and mobile accessibility updates now check recent removals through
  `SemanticsTree::detachments_since`, avoiding a full scan when rows leave a
  large list. Independent readers can use the same bounded history.

- A rotated or scaled transform over content that draws nothing, such as an
  embedded platform view, no longer publishes empty slot markers in the
  scene (another regression from #56).

- A rotated or scaled layer no longer loses its content after a frame in
  which that content was too large to place, and a rotated or scaled layer
  holding clips now flattens the same on its first frame as on later ones.
  Both regressed with the GPU transform tables (#56).

- Unwrapped text with an explicit line cap now uses measured cluster widths
  to skip the hidden suffix when fitting an ellipsis.

- On macOS, iOS and Android, text now takes word boundaries (double-click
  selection, word-wise caret moves) and the line breaks inside Thai, Lao,
  Khmer and Burmese words from the platform, as on Windows: Core
  Foundation's `CFStringTokenizer` on Apple platforms and
  `android.icu.text.BreakIterator` on Android 7.0 and later. Apps there no
  longer link ICU4X's dictionaries, about 2.3 MB with the Chinese and
  Japanese one (`desktop`, `mobile`) and 0.86 MB without it
  (`desktop-minimal`). The `bundled-dictionaries` feature links them again.
  Breaks follow each platform's ICU data, so they can differ slightly from
  Linux's.

- Editing a long document now shares blocks of unchanged paragraph positions
  with earlier versions. A middle edit in 100,000 short paragraphs retained
  about 34 KB of extra memory, down from 3.2 MB. Placing the first caret
  in that document retained 3.3 KB, down from 40 KB.

- Turning a shaped paragraph into Incular's text layout walks each line's
  clusters once instead of three times: a 300-paragraph document's first
  layout takes 11.9 ms instead of 14.9 ms, and mounting a column of 1,000 short
  labels takes 11.0 ms instead of 12.2 ms. Text whose style changes only its line
  height, such as `xyxyxy` with a taller middle `xy`, now maps each glyph to
  its own characters; before, repeated slices took the first slice's, so a
  span's color could paint the wrong glyphs.

- The Chinese and Japanese word dictionary is now the facade's
  `chinese-japanese-dictionary` feature, which `desktop` and `mobile` turn on
  and `desktop-minimal` does not. Without it, word boundaries (double-click
  selection, word-wise caret moves) end after every Han character, as
  Unicode's default rules do, and kana runs stay one word; line breaking is
  unchanged. The minimal `dist-abort` Linux Issue Tracker is 1.46 MB (8.3%)
  smaller, and its first Chinese or Japanese paragraph no longer unpacks the
  2 MB dictionary (about 9 ms). `incular-segmenter` turns it on by default.

- Apps that `cargo incular new` creates, and `cargo incular init` creates
  where there is no `Cargo.toml`, have a `[profile.dist]` (size-optimized,
  fat LTO, symbols stripped), so `cargo incular build --dist`
  works in them; it failed with "profile `dist` is not defined". The new
  counter app on Linux is 21.1 MB with `--dist` instead of 50.7 MB with
  `--release` (37.2 MB stripped). A commented `panic = "abort"` line in the
  profile takes it to 18.8 MB.

- Text engines on one thread now share one scan of the platform's fonts
  instead of each loading the font configuration again: a new engine takes
  0.3 µs instead of 5.7 ms on Linux, and fallback fonts that one engine
  looked up are found at once by the next.

- A text engine's first layout with a font no longer hashes the whole font
  file to name it: the font's id now hashes its length, face index and first
  and last 64 KiB, which hold its table directory with every table's
  checksum. A cold 4,000-character CJK layout takes 5.4 ms instead of 13.2 ms.

- JPEG, WebP and GIF decoding are now the facade's `jpeg`, `webp` and `gif`
  features (together `image-formats`), which `desktop`, `web` and `mobile`
  turn on; PNG is always built in. `desktop-minimal` leaves the three out,
  and the minimal `dist-abort` Linux Issue Tracker is 0.45 MB (2.5%) smaller.
  Builds that enable a host or backend feature without `desktop`, `web` or
  `mobile` no longer decode those formats: add `image-formats`.
  `incular-image` turns all three on by default.

- Word and line breaking link ICU's Chinese, Japanese, Burmese, Khmer, Lao
  and Thai dictionaries compressed and unpack each one the first time text in
  its script needs it. The Linux Issue Tracker is 1.46 MB (6.4%) smaller, and
  breaks are unchanged. The first Chinese or Japanese paragraph takes about
  9 ms longer to lay out.

- The renderer frees each shader's decoded IR once its pipeline is built
  instead of keeping one copy per pipeline for the life of the window. The
  idle Issue Tracker's Rust heap drops from 17.4 MB to 5.8 MB.

- New opt-in size options. The `dist-abort` Cargo profile is `dist` with
  `panic = "abort"`; a panicking event handler then ends the app. The facade's
  new `desktop-minimal` feature is `desktop` without the Linux tray,
  notifications and Adwaita-style Wayland frames, which are now the
  `linux-tray`, `linux-notifications` and `linux-adwaita-decorations`
  features that `desktop` turns on. Together they make the Linux Issue
  Tracker 3.35 MB (14.7%) smaller. Builds that enable `desktop-host` or a GPU
  backend feature without `desktop` no longer get the Linux tray and
  notifications: add `linux-tray` and `linux-notifications`.

- `incular-cli` is now the `cargo incular` command (its binary is
  `cargo-incular`): `cargo incular new` creates an app with an `Incular.toml`, `run` and
  `build` work for `desktop`, `android` and `ios`, and `doctor` lists what
  each platform still needs. `Incular.toml` sets the app's name, id,
  version, build number, Android `min-sdk`, ABIs and permissions, and iOS
  deployment target and `Info.plist` entries. Desktop debug runs hot reload
  under `cargo incular hot-run`, and `run android` builds for the connected
  device and streams its log. The old `incular` binary is gone: run
  `cargo incular` (or `cargo-incular`) and drop `--out`.

- `cargo incular init` makes the current directory an app, keeping the files
  already there; with a `Cargo.toml` present it adds only `Incular.toml` and
  lists the lines the manifest still needs. `cargo incular run` now runs the
  app like `cargo run`, passing arguments after `--` to it, and the new
  `cargo incular hot-run` is the hot reload command (`--no-watch` is gone).
  `devices` lists connected Android devices and booted iOS simulators, `info`
  shows what the tool reads for an app, and `clean` removes generated Android
  and iOS projects. `run` and `build` take `-r` for `--release` and pass
  `--locked`, `--offline` and `--frozen` to Cargo.

- Every example is now its own `cargo incular` app with an `Incular.toml`:
  run one with `cargo run -p incular-counter-example` or
  `cargo incular run android -p incular-counter-example` instead of
  `cargo run -p incular --example counter`. Release binaries are now
  `target/release/<example>`. Only `hello` stays an example of the `incular`
  crate.

- Rebuilds compare a child's semantics and focus metadata field by field
  only when both descriptors carry different records. Widgets without any,
  as most are, now skip that comparison: updating a keyed column of 1,000
  text rows runs about 16% fewer instructions.

- Custom Windows wgpu DX12 hosts can opt transparent paint-only surfaces
  into DirectComposition root translation and opacity with
  `WindowSurfaceTarget::with_native_animation()`. Native interpolation
  may differ from per-frame rasterization; ordinary windows are unchanged.

- Retained affine subtrees can rotate, scale, reflect and shear through GPU
  transform tables without re-uploading geometry. Custom renderers reading
  scene slots should use `SlotTable::placement` rather than just the offset.
- Undo history and layout can skip unchanged branches of an editor snapshot
  when comparing versions. Independently created text still compares by
  its exact bytes.

- Text layout no longer formats a debug label for every call it records for
  recursion reports; the label is built only when a report is written.
  Relaying out 1,000 labels after a window resize runs about 9% fewer
  instructions.
- The wgpu compositor skips isolated opacity textures for disjoint solid
  spans, including translucent colors, hard clips and eligible antialiased
  edges. Nested byte-opacity groups with the same extent can share a single
  rasterization without multiplying away intermediate rounding.
- Local edits under glass panels and inside filtered layers can now repaint
  only the affected pixels of cached Gaussian blurs and color filters.
- A text layout that misses its width's cache entry now checks the
  width-free entry with the same lookup key instead of building a second
  one. Relaying out 1,000 labels after a window resize runs about 3% fewer
  instructions.
- On native multi-draw GPUs, sparse snapped text can skip even interior
  clipped glyphs. The GPU determines the visible count and compacts in
  paint order. This restores wgpu's default indirect validation at device
  creation; the compaction pipeline itself is lazy.
- Native rendering can prepare cold glyph masks, stencil paths and mesh
  upload data alongside the renderer with at most two CPU helpers.
- Pass signals to `Opacity::bound`, `Transform::bound_translation`,
  `Transform::bound`, `ConstrainedBox::bound` and `ColoredBox::bound`.
  Mounted properties update without rebuilding widget descriptors. Position
  is a visual offset in logical pixels; use constraints to change layout.

- Grids can batch backgrounds and repeated icons across rows without
  reordering overlapping content or antialiased edges.

- In long text fields with an undo or layout snapshot, moving or deleting
  a character usually reads directly from the document. Unicode clusters
  can still cross storage boundaries.

- Focused editors reuse the native IME text buffer during unchanged frames
  and selection-only updates. Caret geometry, ranges and keyboard traits
  still refresh independently.

- With time left after a frame, the renderer prepares approaching glyphs,
  decoded images (up to two uploads and 512 KiB per frame) and, on native
  wgpu, deferred mesh and filtered-image pipelines. Memory warnings pause
  prediction across windows. This shifts work earlier, not out of the app.

- A solid rectangle or rounded card can change RGB without blurring its
  drop shadow again. The face still repaints on every color change.

- A single visible picture repaint can replace just its recording in a
  retained scene instead of copying every unchanged sibling. Readers
  holding a previous frame continue to see that frame unchanged.

- Native desktop presentation now shares one event-loop wake across a
  burst of compositor results. Each window still settles every frame in order.

- Adjacent small nearest-sampled icons can share one image upload and
  draw. Cropping and nearest-texel ties still use each icon's own bounds.

- The wgpu renderer can draw up to eight different image textures in one
  batch, including mixed sizes and nearest, linear or source-clamped
  sampling. It reuses the original uploads and preserves draw order.

- `DocumentEditor` layout snapshots share unchanged UTF-8 chunks and
  their line-break counts across edits. The controller, IME and callbacks
  still see ordinary strings.

- Moving a retained layer with gradient rectangles or gradient path fills
  and strokes can now update just its GPU translation slot instead of
  rebuilding draw batches and uploading the geometry again.

- The wgpu renderer reuses complex path coverage when the same clip or
  merged grid of clips encloses a window pass. Content still repaints, and
  moving a clip or replacing the stencil forces fresh coverage.

- Backdrop filters now reuse capture textures within a frame after the
  last filter that needs each snapshot. Panels sharing a backdrop key
  still read the original pixels within their own rendering group.

- `ColoredBox::bound(&fill).child(content)` accepts a `Signal<Color>` and
  repaints the fill without rebuilding the widget or laying out its child.
  Existing fixed-color constructors are unchanged. For low-level inspection
  of `RenderKind::Colored`, use `color.current()` to read the color.

- Native rendering now prepares independent, uncached complex fills and
  strokes on up to two helper threads. Cached paths and small draws stay
  on the renderer, which still uploads and draws in the original order.

- Backdrop blurs now reuse unchanged panels when paths or hard clip masks
  move outside their sampling regions. Changes inside the blur halo or to
  a sampled soft clip still refresh the affected panel.

- Picture repaints, fades and filter adjustments no longer rebuild unchanged
  annotation geometry. Moving and clipping annotated content still updates
  its hit regions, including translations driven by compositor slots.

- Resizing a child no longer remeasures unrelated siblings in Flow,
  measured offstage content or fixed-size alignment and overflow layouts.
  Flow still updates paint and hit positions, and changes to a forwarded
  baseline still reach the parent.

- Indexed lists now prioritize the approaching edge for glyph preparation
  when scrolling in either direction, including reversed and horizontal
  lists. This changes only speculative work, not paint order.

- Ahead-of-scroll glyph preparation now yields to late and queued frames,
  resuming unfinished work when time is available. Visible text still draws
  immediately.

- Desktop, Android and iOS memory warnings now release regenerable GPU and
  renderer caches as well as retained CPU assets. Live images and submitted
  captures remain valid, and configured cache limits survive warnings.

- Pixel-snapped text now uploads 52 instead of 80 bytes per glyph. Mixed
  and transformed draws keep the full affine layout without splitting
  atlas batches or reducing position or texture-coordinate precision.

- Small JPEG variants requested through `ResizeImage` can now decode at
  reduced resolution instead of expanding the entire photo. Eligible
  thumbnails average fine detail within JPEG blocks; their pixels can
  differ from resizing a full decode. Original-size reads are unchanged.

- Pointer hit testing now skips distant children in long ListBody layouts
  and large Wrap, Stack, Table, OverflowBar and custom layouts. It keeps
  reverse paint order and falls back to the ordinary walk for dense overlap
  or projected children.

- Repainting one child of a long list or column no longer checks every
  sibling twice. Paint skips the clean children in one pass and, unless
  something was marked for paint while it ran, rechecks only the children
  it painted. A frame that repaints one of 1,000 texts in a column takes
  about 102k instructions instead of 189k; its paint work falls from about
  126k to 40k (callgrind, `crates/incular-runtime/benches/frame_phases.rs`).
- Tab traversal through staggered rows and other vertically overlapping
  controls now caches bounds for the band scan and stops once further
  controls cannot overlap. Ordering 1,024 staggered fields was about 24×
  faster in the focus reading-order benchmark. Forms with separate rows
  keep their existing fast path. NaN coordinates no longer cause sort
  panics on long lists.
- Pointer hits over a stack with measured overlay popups now walk its paint
  order on demand. Finding the top entry over 1,024 entries and 200 popups
  takes about 0.38 µs instead of 137 µs in the widget hit-test benchmark.
- Pointer events over a scroll view built from slivers no longer cost a
  pass over every row. Each hit test re-derived the viewport's sliver paint
  order, scanning all children and, with more than one sliver, copying and
  sorting them; the order is now kept with the children when they change.
  A pointer hit on a 2,000-row list takes about 2.3k instructions instead of
  18.3k, and under a pinned header about 3.0k instead of 140k (callgrind,
  `benches/hit_test.rs`).
- Moving the caret, extending a selection and deleting a character in long
  text fields now scan from a nearby grapheme boundary when possible.
- Moving the caret over the last character of a line of Japanese text
  skips segmentation when the character is known to stand alone.
- Added synchronous and awaitable typed asset loading, including shared font
  bytes, and per-bundle path overrides for alternate resources.
- Changing text and scrolling long lists do less work. Text layout reuses
  its word and line breakers between paragraphs and walks each run's glyphs
  fewer times, and scroll views and lazy lists use a faster hash for their
  child maps. Changing all 1,000 texts in a column four times takes about
  12% fewer instructions, and scrolling a long text list by a page about 14%
  fewer (callgrind instruction counts; the scroll numbers come from
  `benches/scroll_frame.rs`).
- Rebuilding long lists is about a third faster. A rebuild checked each
  child list's keys for duplicates three times (with a SipHash set that grew
  from empty), hashed every reused child's id against the usually empty set
  of departing elements, and looked environment values up in SipHash maps.
  Keys are now checked once, in a set sized up front with the fast hasher,
  the departing set is skipped when empty, and the environment uses the fast
  hasher. Rebuilding an unchanged keyed list of 1,000 texts takes 304 µs
  instead of 467 µs, and reversing a keyed list of 10,000 texts 3.6 ms
  instead of 5.5 ms (`benches/reconciliation.rs`, four alternating rounds).
- Small scroll steps through long lists do about a tenth less work. A list
  now finds a row's stored size by dividing its index when its rows are
  stored in full blocks, instead of searching for it, and checks the
  ambient text direction once per batch of new rows instead of once per
  row. A 40 px step takes about 10% fewer instructions per frame and a
  3 px step about 9% fewer (`benches/scroll_frame.rs`, callgrind).
- Scrolling a list while its rows change redraws only the rows that
  changed. The compositor used to walk every row of a scrolled list again
  whenever anything inside it changed, because the scroll offset moved each
  row's position. It now keeps the list where it was recorded and moves it
  through the slot table, so unchanged rows are copied from the last frame,
  and removing a row no longer makes every other row walk again. A 3 px
  step takes about 5% fewer instructions per frame and a 40 px step about
  5% fewer; a page step, where every row changes, is unchanged
  (`benches/scroll_frame.rs`, callgrind).

- A page of buttons with composed labels takes 12% fewer allocations to build:
  the text in a button is gathered once and joined in one allocation.

- `checkbox::Root::build_shared` and `switch::Root::build_shared` build with a
  shared theme instead of a copy, and Material checkboxes, radios, switches
  and sliders below one theme share the theme they resolve from it.

- The accent of the control themes is a little darker, so that the white
  labels on it are readable in the dark theme and while hovered: at least
  4.5:1.

- A Material `Drawer` that wraps no page now opens in `Scaffold::drawer` and
  `Scaffold::end_drawer`, over the page and from the side of its slot. It was
  zero pixels wide there.

- The examples have a new look, in light and dark: neutral surfaces, hairline
  borders and one accent, from phone to desktop width. `examples/ui` holds the
  theme and icons they share, ready to copy into an app. The README pictures
  are new too.
- `SensitiveContent` hides its window from screenshots, recordings and shared
  screens on every Android version, Windows and macOS, together with the popups
  and dialogs of the window. On iOS it covers the app while the screen is
  recorded or mirrored and in the app switcher. Before, it worked only from
  Android 15 on, and not for screenshots. macOS 15.4 and later may ignore it,
  and say `Unknown`; Linux and browsers say `Unsupported`.
  `ContentSensitivityCapability::Unknown` and
  `ContentSensitivityNoOpReason::Refused` are new.
- Web apps can leave out the bundled Inter font. The new `web-minimal` feature
  is `web` without it and without the JPEG, WebP and GIF decoders: the counter
  example is 1.15 MB smaller, 0.5 MB compressed. `web`, `webgpu` and `webgl`
  keep the font.
- Scrolling a page of many focusable controls costs less. Where each one lies is
  worked out from what they have in common once, not for each: a scrolled frame
  with 1,000 controls takes 526k instructions instead of 3.3M, and 0.6M instead
  of 17M below 64 more widgets (callgrind,
  `crates/incular-runtime/benches/focus_geometry.rs`).

## 0.1.6 — 2026-12-12

This release adds custom `RenderBox` support, improves Flutter widget parity,
and reduces work during layout, semantics updates, rendering, and shader startup.

### Added
- Windows apps no longer compile shaders when they start. The default
  Direct3D 11 renderer embeds bytecode compiled at build time (on a Windows
  build host): on the counter example, pipeline creation went from ~1.4 s of
  FXC compiles to under 4 ms. wgpu backends start compiling the pipelines
  every frame uses on worker threads while the window opens. On DX12
  (DevTools, `dx12` builds) the renderer uses the Windows SDK's DXC when no
  other DXC is found, instead of FXC: the DevTools review's first frame went
  from over 30 s to ~3 s.
- DX12 builds embed every built-in pipeline (including image mips and the
  AMD driver bootstrap) as DXIL compiled at build time and pass it to the
  driver, so a DX12 window compiles no shader at runtime, even on machines
  with only FXC: the DevTools review passes
  in ~2.5 s with FXC (it timed out at 30 s before). The build finds DXC
  through `INCULAR_DXC` or the Windows SDK and otherwise compiles at
  runtime as before; it adds ~0.75 MB to the binary.
- macOS and iOS builds made on a Mac with Xcode embed every built-in
  pipeline as a Metal library (MSL 2.3) and pass it to the driver on
  macOS 11 / iOS 14 or newer, so Metal windows skip MSL compiles the way
  Impeller does. Builds without Xcode compile at runtime as before. Not yet
  verified on Apple hardware.
- wgpu backends no longer compile wgpu's indirect-draw validation shaders
  when the device is created, since Incular never draws indirectly (device
  creation went from ~25 ms to ~8 ms on a Radeon 610M with FXC). Set
  `WGPU_VALIDATION_INDIRECT_CALL=1` to turn the validation back on.
- The `static-dxc` feature (on `incular` and `incular-wgpu`) links DXC into
  the binary, so apps that ship on DX12 compile shaders fast on machines
  without the Windows SDK. It adds ~22 MB (the counter example grows from
  23.1 MB to 45.6 MB); its build downloads a prebuilt DXC and needs the
  Visual Studio component "C++ ATL for latest build tools".
- `scripts/bench.py ab` alternates two checkouts for several rounds and
  reports each timing's paired change (median, range, rounds slower), so a
  local change can be told from the ±10% run-to-run noise of a laptop.
- DevTools names the widgets behind a frame's draw calls. The Draw calls
  panel lists the widgets whose pictures started the most draw batches,
  which is where batching broke. `WgpuRenderer::set_draw_attribution` and
  `WgpuRenderer::draw_sources` report, per lowered frame, which retained
  picture started each batch (`DrawSource`); `HostSurface::set_draw_attribution`
  carries the top eight with each presented frame
  (`PresentOutcome::Presented::sources`), `PictureRef::layer` names a
  shared picture's layer, and `FrameRecordEvent::draw_sources` sends them
  to DevTools. Attribution is off unless DevTools is attached.
- Benchmarks run in CI. The new Benchmarks workflow runs every crate
  benchmark on each push and pull request and compares it with the previous
  commit on the same runner. Each run records the machine it measured on
  (CPU, RAM, GPUs, OS, compiler, load). `python scripts/bench.py` runs and compares
  them locally, and `benchmarks/README.md` describes the layout. The
  `message_allocations` and `retained_heap` allocation benchmarks now print
  uniquely named `metric=value` pairs. A slower timing fails the workflow
  only if a second run of its target, base first, shows it too
  (`bench.py compare --confirm-base`): one pass on a shared runner flagged
  identical code 35% slower. Counts named `misses` must not grow, like
  `allocations`.
- Text scrolling into view no longer rasterizes its glyphs in the frame
  that shows it. A flattened scene now lists the pictures it culled within
  `PREFETCH_MARGIN` (250 logical pixels, Flutter's default cache extent) of
  a clip, as `DisplayList::prefetch_pictures`. After each frame the WGPU
  renderer rasterizes up to 48 of their glyph masks, plus those of text
  runs it culled just as near, into free atlas space. Prefetching never
  evicts a page or grows the atlas budget; `GlyphAtlas::prefetch_request`
  exposes it, and `GpuCounters::glyphs_prefetched` and
  `glyph_prefetch_refusals` count it apart from the frame counters. In the
  new `glyph_prefetch` benchmark, a scrolled list's visible frames
  rasterize 205 masks instead of 1,489, and the worst frame 5 instead
  of 101.
- DevTools shows where a frame's draw calls go. The Performance view's new
  **Draw calls** panel breaks the selected frame's draws down by kind (text,
  rounded rects, rectangles, images, paths, clip masks, layers, effect
  passes) with the instances each instanced draw carried, and says what
  starts a new draw of the largest kind. The WGPU renderer counts them in
  `GpuCounters::draw_breakdown` and per frame in
  `RenderStats::draw_breakdown` (`DrawCallBreakdown`); frame records carry
  them as `FrameRecordEvent::draw_breakdown` (`DrawBreakdownWire`), which
  older targets omit and DevTools reads as zero.
- List rows that paint several kinds of draw now share one draw per kind.
  The WGPU renderer let a draw join a matching batch only when at most one
  text batch lay between them, so a row of background, icon and label cost
  three draws per row. A draw now looks back up to four draws for a batch
  of its kind and joins it when it touches nothing painted since:
  rectangle, rounded-rectangle, image, text and plain path batches all
  keep device bounds for this test, and an identical vector icon adds its
  instance to the earlier icon's batch, so all of them draw as one
  instanced draw. Pixels are unchanged. In the new `list_rows` benchmark,
  100 rows draw 3 times per frame instead of 300, with or without vector
  icons, and the frame takes 5–7% less.
- Vector paths under a rotation (with any uniform scale) now join that
  look-back too: their antialiasing fringe is as wide as unrotated, so
  their rotated bounds are exact enough to reorder past text. 100 rows of
  icons each turned a little further draw 3 times per frame instead of
  299 (`list_rows/rotated_icon_rows_recolored`, −5% frame time). Skewed
  and non-uniformly scaled paths keep their source order.
- `incular-wgpu`: a lowered frame no longer allocates its draw batches.
  The instance vectors and text line boxes of the frame it replaces are
  reused, so the 100-row recolour scenes of the `frame_allocations`
  benchmark allocate 72 and 78 times per frame instead of 84 and 103; the
  rest happen inside wgpu's submission. The benchmark now counts only the
  rendering thread: pipelines compiling in the background had added several
  hundred one-time allocations to whichever frames they overlapped.
- `incular-core`: `fast_hash::{FastHasher, FastBuildHasher, FastHashMap,
  FastHashSet}`, a fast, fixed-seed hasher for maps keyed by
  process-local values (ids, glyph keys, text layouts). It replaces three
  private copies in `incular-core`, `incular-wgpu` and `incular-widgets`.
  Don't use it for keys an attacker controls.
- Typing in a long `TextArea` is faster. Editing a paragraph now reuses
  the glyph runs of every line below the edit whose height is unchanged
  instead of copying them, and the text layout pool hashes its keys with
  the fast hasher instead of SipHash. In a 5,000-line `TextArea` with the
  caret in the middle a keystroke takes 2.6 ms instead of 3.1 ms and
  allocates 5,200 times instead of 10,100.
- Hovering and scrolling long lists of components is faster. A long Row
  or Column indexes its children for hit testing, but visited every child
  that was a `Builder` or other component on every pointer event, so a
  column of 2,000 buttons hit-tested all of them. The index now looks
  through a component's builder to the box it builds. In that column a
  hover frame takes 107 µs instead of 540 µs and a scroll frame 269 µs
  instead of 861 µs.
- `incular-rendering`: a picture layer repainted with new content copies
  it into its retained recording's buffer when nothing else holds that
  recording, instead of allocating a new copy. Resizing a screen of 125
  Material rows now allocates 934 times per frame instead of 2,014.
- `incular-core`: `TrackingGuard::untracked()` stops recording reactive
  reads until the guard drops, like `TrackingGuard::enter(|_| {})` but
  without allocating. Entering a build scope no longer allocates either,
  so rebuilding a screen of 25 Material rows allocates 12,120 times
  instead of 13,727, and rebuilding 2,000 buttons 158,800 times instead
  of 180,800.
- `incular-layout`: `layout_flex_into` lays out a flex line into a caller's
  reused buffer and returns its size. Retained `Row`s and `Column`s now reuse
  their measuring and placement buffers between frames, so resizing a
  Material screen allocates 306 times per frame instead of 934.
- Steady-state frames allocate less. Measured per step in the profiling
  scenarios:
  - Layout and reconciliation take child lists, reconciled lists, keyed
    working sets and hit-index buffers from pools on the tree. Scrolling
    allocates 172 times per frame instead of 312, hovering 85 instead of
    156, and scrolling slivers 250 instead of 276.
  - `LayerTree::set_children` returns a spare, empty list for the caller's
    next child list: its own list when nothing changed, otherwise the
    larger of the two. The widget tree rebuilds every node's child layers
    through one reused list.
  - A picture repainted empty, or recorded for the first time, reuses its
    buffer too; resizing a Material screen allocates 52 times per frame
    instead of 178.
  - Transient popup placement, the empty text field decoration list, the
    world-transform ancestor path and the WGPU renderer's lowering stacks
    stop allocating per frame, and a one-line text batch keeps its glyph
    coverage inline.
- Long lists and large screens do less per frame:
  - Paint skips clean children in the parent's loop instead of entering
    each one. Hovering a column of 2,000 buttons takes about 80 µs per
    frame instead of 107, and scrolling it 198 µs instead of 226.
  - Layout checks only the stateful layout builders whose revision moved,
    instead of every one: an idle frame with 2,000 buttons takes 2.5 µs
    instead of 17.5.
  - A group of 16 or more semantic siblings reuses its reading order while
    nothing it depends on changed. Hovering one of 2,000 buttons with
    semantics on takes 270 µs instead of 503.
  - The compositor's per-layer maps use the fast hasher, and a culled
    subtree far from the clip costs one rectangle test, which removes the
    17% slowdown glyph prefetching added to scrolling 10,000 rows.
- `TextEditingController` keeps its value behind a shared pointer, so
  notifying listeners no longer copies the text. Typing into a 290 KB
  `TextArea` copies the document 3 times per keystroke instead of 5.
- `incular-widgets`: application render boxes. Implement `RenderBox`
  (Flutter's `performLayout`, `computeDryLayout`, the four intrinsics,
  `computeDistanceToActualBaseline`, `computeDryBaseline`, `paint` and
  `hitTestSelf`) and a `RenderObjectWidget` that creates and updates it,
  then mount it with `LeafRenderObjectWidget`,
  `SingleChildRenderObjectWidget` or `MultiChildRenderObjectWidget`. The
  render object is created once per element and updated in place;
  `update_render_object` returns whether to relayout, repaint or do
  nothing. Dry queries cannot see the latest layout, a size outside the
  constraints is a layout error, and `DryLayoutUnavailable::because`
  reports Flutter's `debugCannotComputeDryLayout` reason.
  `WidgetTree::set_debug_check_intrinsic_sizes` turns on Flutter's
  `debugCheckIntrinsicSizes` dry/actual baseline consistency check.
- `incular-widgets`: `SystemContextMenu`, Flutter's widget for the
  platform's own text editing menu. Return
  `SystemContextMenu::editable_text(menu)` from a field's
  `context_menu_builder`: the runtime shows the native (iOS) menu while the
  widget is mounted, moves it with the selection, and hides it when the
  toolbar hides. `items(...)` picks the entries; untitled Look Up, Search
  Web and Share requests get the field's localized labels, and an empty list
  shows nothing. A platform dismissal hides the field's toolbar.
- `incular-platform`: `WindowKind` (`Regular`, `Dialog`, `Tooltip`, `Popup`,
  `Satellite`), Flutter's window controller classes, set with
  `WindowOptions::with_kind`. The desktop host makes popups and tooltips
  borderless and fixed-size; a tooltip floats above its owner, opens without
  focus and never reports activation. `WindowScope::kind_of` and
  `maybe_kind_of` read a window's kind.
- `incular-scroll`: `ScrollPhysics` remembers the order it was composed in.
  `chain()` lists each policy as a `ScrollPhysicsKind`, `Display` prints
  Flutter's `BouncingScrollPhysics -> ClampingScrollPhysics`, and
  `ScrollPhysics::custom(label)` makes a named application policy.
  `ScrollController::position_id` identifies the attached scroll position.
- `incular-widgets`: `WidgetTree::mark_needs_layout(render)` dirties a
  mounted render object's layout like Flutter's `markNeedsLayout`, and returns
  `false` for a detached handle instead of touching a reused slot.
- `incular-widgets`: `Diagnostics::semantics_nodes_assembled` counts the
  semantic nodes each semantics pass re-collects.
- `incular-widgets`: `WidgetsApp::bootstrap_spec_for_platform` is public.
- `incular-scroll`: `SliverPaintBounds` is public, for a sliver's
  scroll-direction-aware paint extent and clip.
- `incular-wgpu`: a headless `WgpuRenderer` renders full window frames once
  `resize` gives it a size. `render` draws through the window's retained
  caches into an owned target, and `request_capture`/`take_capture` read it
  back, so window-frame behavior can be tested without a surface.
- `incular-wgpu`: `tessellate_hairline` and `PathMesh::hard_edge_rect` are
  public, next to `tessellate_path`.

- Building blocks that custom shells and embedders can reuse, now public and
  tested from `tests/`:
  - `TargetPlatform::from_browser` (`config`): the Flutter web engine's OS
    detection from `navigator.platform`, the user agent and touch points.
  - `plan_auxiliary_window`, `AuxiliaryWindowGeometry`, `NativePlacement`
    and `bind_desktop_system_alert` (`desktop`).
  - `VelocityEstimate` and `VelocityTracker::estimate_at` (`gestures`),
    Flutter's `getVelocityEstimate`.
  - `DelayedFrameWake` (`mobile`) and the `back_bridge` module (`android`),
    whose Back ownership decoding now compiles and is checked on every host.

- **Breaking (`rendering`):** Compositor slots. A transform layer that keeps
  moving by translation alone, or an opacity layer that keeps fading strictly
  between 0 and 1, is bracketed by the new `PaintCommand::PushSlot` and
  `PopSlot` after its second update. Further updates change only the scene's
  `SlotTable` (`DisplayList::slot_table`), not its commands or
  `SceneRevision`. Exhaustive `PaintCommand` matches must handle both
  variants; code that reads a scene's commands directly should read
  `DisplayList::expanded()`, which now also applies the slot table and drops
  the markers.

- `LayerTree::animate_transform` and `LayerTree::animate_opacity` hand a
  slot a whole animation (`SlotTiming`: start, duration, and a linear or
  cubic `SlotCurve`). The layer takes its end value at once and the WGPU
  renderer evaluates every frame in its vertex shaders.
  `LayerTree::slot_animations_end` and `WidgetTree::has_running_slot_animations`
  say how long frames must keep coming; the runtime keeps requesting them.

- `OpacityController::fade_on_gpu` fades an `Opacity` widget that way: a
  linear or cubic fade between two fractional opacities runs without
  rebuilding, repainting or re-recording the scene. Other fades fall back
  to the ordinary animation. `Curve::cubic_points` is public.

- **Breaking (`wgpu`):** `GpuCounters` has `slot_table_frames` and
  `slot_table_upload_bytes`. The WGPU renderer redraws the batches of the
  previous frame when a scene only moved or faded slots, writing nothing but
  the 16 KiB slot table. Struct literals of `GpuCounters` need the new
  fields (or `..Default::default()`). Scrolling a 400-row `ScrollView`
  every frame, 116 of 120 frames are table-only and frame prepare drops
  from about 107 µs to 31 µs on D3D11 (92 µs to 19 µs on Vulkan).

- **Breaking (`wgpu`, `runtime`):** `GpuCounters::slot_instances_skipped`,
  and `GpuResourceSummary` reports it with `slot_table_frames`. A slot's
  content is recorded half a clip past its clip so it can move without a
  new recording, and every instance drawn costs vertex work even where it
  shows nothing. The renderer now leaves the glyph and rectangle instances
  at either end of a batch undrawn while the slot table keeps them outside
  the batch's clip. Scrolling a 400-row `ScrollView` every frame on a small
  integrated GPU (Radeon 610M, Vulkan), a table-only frame's main pass
  drops from about 770 µs to 560 µs, the same as a frame lowered without
  slots, and an unpaced window presents about 950 instead of 800 frames
  per second. Struct literals of either type need the new fields. A frame
  captured with `WgpuRenderer::request_capture` is now drawn the way the
  window presents it, from the slot table too, instead of being lowered
  again.

- A scroll view's overlay scrollbar thumb is a layer of its own, so a
  scroll step moves it instead of repainting the view. Views with an
  overscroll glow or a visible track still repaint.

- **Breaking (`wgpu`):** `GpuCounters::pictures_reused`. When a scene
  changes, the WGPU renderer keeps the batches of every picture that holds
  text and draws only plain shapes, text and unfiltered images. A picture
  drawn again unchanged, under the same transform and clip, is appended
  from those batches instead of resolving its glyphs again. With one row of
  a 40-row text list changing color every frame, lowering drops from about
  80 µs to 33 µs and frame prepare from 90 µs to 45 µs on D3D11. Struct
  literals of `GpuCounters` need the new field.

- **Breaking (`rendering`):** `CompositorDiagnostics::layers_reused`. A
  `LayerTree::flatten` after a change walks only the layers on the path to
  what changed: every other subtree drawn with the same world transform and
  clip is copied from the previous flatten, and the subtree generations and
  bounds of effect layers are kept until something below them changes.
  Scenes holding slots, leaders or followers are still walked whole. Changing
  one picture among 1,000 placed pictures flattens in 50 instead of 97 µs,
  and one card among 1,000 cards under three opacity groups in 127 instead
  of 574 µs. Struct literals of `CompositorDiagnostics` need the new field.

- Glyph and rectangle instances are smaller: colors are uploaded as four
  bytes, and glyphs no longer carry two unused translation lanes. A glyph
  instance is 80 instead of 100 bytes and a rectangle 20 instead of 32.
  Pixels are unchanged. A frame that edits a line at the top of 40 rows of
  text uploads 69 KB instead of 84 KB.
- `ClipRSuperellipse` accepts a custom clipper with live geometry updates.
  Painting uses the rounded shape; pointer input uses its outer rectangle.
  It can also be mounted without a child and keep its render object when
  a child is attached or removed later.

- Canvas draws indexed or unindexed triangle meshes without double-blending
  shared edges, with uniform paint, interpolated colors, or a
  gradient shader with optional texture coordinates. Exhaustive `PaintCommand`
  matches must handle `SolidVertices`, `ColoredVertices`, and
  `GradientVertices`.

- Canvas layers isolate their children and apply opacity, optional color
  filtering, and blending on restore. Exhaustive
  `PaintCommand` matches must handle `PushCanvasLayer`.

- Canvas can intersect or subtract a rectangle from the current clip,
  with explicit edge antialiasing and balanced restore. Exhaustive
  `PaintCommand` matches must handle `PushClipRectDifference`.

- Canvas draws decoded images, cropped image regions, and nine-slices
  with independent sampling, source opacity, and color filtering.

- Canvas draws typed or packed atlas sprites, with anchored transforms,
  ordered overlaps, per-sprite color blending, and validated raw arrays.

- **Breaking (`rendering`):** Exhaustive matches on `ImageSampling` must
  now handle `LinearPrecise`, the explicit bilinear Canvas sampling mode.

- `Application::with_explicit_views` accepts only a `View` or
  `ViewCollection` at the application root without changing ordinary
  single-window builders.

- Widget previews discover factories inside public modules declared with a
  literal `#[path = "..."]` within their Cargo package, and refresh when those
  files change outside the usual source directories.

- With the `preview-watch` feature, the browser preview automatically rebuilds
  on Rust and Cargo changes and preserves the previous page after a failed build.

- `Table::sparse` mounts only occupied cells in a fixed grid. Empty slots
  add no widgets, render objects, or accessibility nodes.

- Built-in ListView constructors can opt into individual row repaint layers
  without changing the shared-layer default.

- Reactive sliver layout builders can replace their nested sliver when a
  signal changes, without rebuilding the enclosing viewport.

- RawImage accepts paint diagnostic labels and animation-backed opacity
  without routing the decoded image through a provider.

- Editable text menus can forward host-provided Android text-processing
  actions and apply a returned replacement to the original selection.

- `SelectableRegion::get_selectable_button_items` exposes the default
  unstyled actions for custom selection toolbars.

- Two-dimensional scroll views expose independent horizontal and vertical
  accessibility actions. Apps can opt out without hiding cell content.

- Two-dimensional scroll views can override scroll physics on either axis
  without changing the other axis’s inherited scroll behavior.

- **Breaking (`scroll`):** Explicit `ScrollPhysics::clamping().parent(...)`
  and `apply_to(...)` keep clamping bounds and release. Use a bouncing
  receiver for bouncing bounds; a bouncing ancestor only supplies drag
  resistance and fling input defaults to explicit clamping. With a page
  ancestor, explicit clamping and bouncing no longer snap on release, but
  still block selection-edge auto-scroll. For paging with inherited
  boundaries, use the new `ScrollPhysics::PAGE` preset as the receiver.

- A NeverScrollable ancestor blocks touch without disabling implicit reveal
  on an outer clamping or bouncing policy. `allows_user_scrolling` exposes
  the local switch separately from inherited offset acceptance.

- Viewport-sized page release honors the mounted position's page fraction
  and centering origin, even if the physics has different fallback geometry.
  Oversized PageViews now also expose centered first and last scroll bounds.

- **Breaking (`widgets`):** `StateSetter::try_set_state` now returns
  `StateSetterError`. Replace matches for `StateSetterUnmounted` with
  `StateSetterError::Unmounted`. Debug builds report `DuringBuild` when
  a closure ran but its ancestor or sibling could not be invalidated.

- The browser host dispatches Flutter-compatible `flutter-first-frame`
  once, after the first settled primary canvas render.

- The browser exposes `HtmlElementView::from_tag_name`, with detached
  creation callbacks, invisible tags, and transparent hit testing.
  Registered factories also accept JSON creation parameters and retain
  their element on resize.

- FileImage can resolve through a scoped custom decoder without populating
  the shared provider cache. Empty files report an error before decoding.

- **Breaking (`widgets`):** `SelectionEvent` includes `SelectParagraph`.
  Update exhaustive matches to handle the new command. It selects a logical
  paragraph including its line break, bounded to the addressed text fragment.

- BuildContext can find its effective render object through ordinary
  builder and layout-data wrappers without running another build.

- Application startup registers bundled license notices lazily on native and
  web hosts, without duplicate collectors when opening another application.

- DecoratedBox can paint without a child and retains its background
  render when a child is added or removed.

- EdgeDraggingAutoScroller drives a mounted viewport during custom drags,
  with transformed geometry and cancellable frame-driven steps.

- ScrollableDetails can copy selected fields and produce concise viewport
  decoration diagnostics, with consistent equality and hashing.

- Custom widget notifications can use the standard single-line description
  and dispatch from an optional source context.

- DevTools protocol 5 can query a mounted widget's ancestor path or its
  immediate children. Inspector scopes can hide scaffolding and re-expose
  a nested widget in child queries.

- Retained debug layers can identify their creating widget.

- SliverResizingHeader can measure optional extent prototypes and use
  the child’s dry size when the maximum is omitted.

- SliverPrototypeExtentList supports counted and nullable lazy builders,
  explicit child lists, and typed delegates.

- Runtime debug checks catch rendering switches left on in a view.
  Layout profiling can emit nested per-object traces, including cached calls.

- Text fields can borrow a shared static input formatter without sharing
  their editing state.

- Flutter-compatible embedders can bind system messages after startup
  without losing a buffered memory warning.

- IndexedStack accepts a checked signed index without treating a negative
  value as either a valid child or an intentional empty selection.

- ScrollController offers checked position reads and commands that
  return a typed error when no viewport is attached.

- Reusable mouse tracker annotations carry live enter/exit callbacks,
  cursor selection, and a stable diagnostic identity.

- LayoutBuilder can reuse built content for unchanged build inputs
  while accepting the latest callback and independent paint changes.

- Transform accepts perspective matrices for retained WGPU painting,
  point conversion, and primary-pointer gesture routing.

- Tap callback errors expose the gesture library and handling context
  alongside the original panic payload and callback name.

- Images, decoration images and Canvas image draws can opt in to WGPU
  edge antialiasing.
  Sampling is independent and the default remains hard-edged.

- Retained PaintingContext lazily creates its picture on the first
  canvas access or cache hint and isolates incomplete recordings.

- CustomPaint supports advisory complex and will-change hints on its
  retained painter picture, and rejects set hints without any painter.

- Mounted Wrap render objects expose a one-line diagnostic with their
  measured geometry and actual layout policy.

- RawMenuAnchor and RawMenuAnchorGroup expose typed diagnostics for
  their focus, overlay and controller choices. MenuController delegates
  can wrap or replace programmatic open and close on the same handle.

- Single-use and multi-ticker providers for animation controllers,
  with inherited TickerMode policy and structured errors for duplicate
  allocation or disposal while a ticker is still active.

- Flutter-compatible embedders can send custom accessibility events
  with typed data, optional node IDs, and deterministic diagnostics.

- Custom image providers can resolve source keys before starting the
  load and send an unchanged provider-defined error message to an
  image error builder or debug framework reporter.

- Retained tree inspection can count live global keys and rejects render
  lookup on parked or unmounted elements with a typed error.

- BuildContext's debug build-phase flag distinguishes actual widget
  builds from dependency effects and external inspection.

- Opt-in global key tracing distinguishes deactivation, adoption, and
  final discard without retaining disposed widgets.

- StateSetter exposes a mounted check and a typed error for updates that
  arrive after a StatefulBuilder has been disposed.

- ObjectKey and GlobalObjectKey match shared objects by identity rather
  than equal values. Global object keys can distinguish class and state
  types without losing retained identity when moving between parents.

- Accessibility tools can submit Flutter-shaped tap-target and text
  contrast evaluation requests against a mounted Incular view.

- Accessibility tooling can sample a captured frame to evaluate the
  contrast of visible non-text controls and mounted plain text.

- On-demand accessibility checks report undersized tap targets, missing
  tap labels, important semantic leaves without a description, and a
  mounted view that lacks a Title.

- Title supports an empty-label constructor and publishes one combined
  switcher description per changed mounted title or color.

- Restorable dates preserve microseconds while live and save signed whole
  milliseconds, including dates before 1970 and explicit null values.

- RestorableEnum and RestorableEnumN store stable variant names and reject
  unsupported defaults, assignments, and saved names without changing data.

- RestorableTextEditingController restores committed text without carrying
  over a selection or composing range. The existing native editor binding
  still supports saving selection explicitly.

- RootRestorationScope can observe a pending or ready fallback store. An
  initially pending root mounts its child only when the store resolves;
  later changes update restoration without hiding the mounted child. Pending
  roots hold the runtime window's first frame until they resolve or unmount.

- `require_restoration_scope` reports when a widget needs restoration but
  no enabled scope is visible, and tracks the same scope dependency as
  the optional lookup.

- Retained element diagnostics report measured constraints, size, and
  offset, with layout and paint state at the debug level.

- Container and AnimatedContainer can paint and clip a child with shape
  and logo decorations as well as box decorations. Foreground decorations
  accept those types too.

- RichParagraph accepts a shaping locale and text-height behavior, and
  exposes its typed layout properties to diagnostics.

- Rich text accepts span recognizers without handlers. Their literal
  labels stay separate without creating empty gesture or accessibility actions.

- The focused-editor system menu can use caller-supplied items and
  callbacks while anchoring to the editor's current selection.

- Standalone selection overlays can present custom handles and a toolbar
  over a retained child without requiring an editable text widget,
  with separate drag events for the logical start and end handles.

- Legacy linear text scaling is available on TextPainter, RichText,
  and EditableText; MediaQuery can explicitly install a scoped scaler.

- Debug allocation observers report separate widget scroll activity and
  drag-contact lifetimes, including disposal on interruption or teardown.
  Editable selection overlays report their retained lifetime too.

- `ScrollController::animate_with_simulation` drives a mounted position
  from a custom time-based simulation and returns its completion. A
  movement callback can clamp or stop a sample before an overscroll
  notification is generated.

- `SliverFillViewport::delegate` accepts a lazy child delegate, including
  automatic keep-alive and key lookup across reorders.

- `SliverGrid::builder_unbounded` discovers a regular grid's end from
  its item builder instead of requiring a declared count.

- `SliverList::builder_unbounded` accepts a lazy source without an
  item count, with optional children to terminate the list.

- `SliverChildBuilderDelegate::find_child_index_callback` lets
  `SliverList::delegate` resolve a retained key after source reordering.

- `SliverList::semantic_index_offset` shifts logical accessibility
  indexes without changing physical row order or indexing separators.

- `DetachedSemantics` can inspect an ownerless accessibility tree, and
  `SemanticsConfiguration` shares plain and attributed text setters.

- Widget preview entries retain their declaration's editor location.
  Generated registries expose `gallery_entry()` and embedded inspectors
  can pass a host-owned navigator to `PreviewInspectorSelection`.
- `PreviewToolbar::with_inspector_pane` opens a resizable inspector without
  replacing the preview or dropping its focus.

- Mounted wheel rows paint and hit test through their cylindrical
  projection. The magnifier clips partial rows; outer dimming shares
  one retained opacity pass.
- The low-level display list and wgpu renderer can composite an isolated
  subtree with a perspective-correct projection. Exhaustive custom paint
  command consumers can handle the new `PushProjectiveTransform` scope
  like the other offscreen effects, terminated by `PopEffect`.
  `LayerTree::create_projective_transform` retains that stage without
  replacing its source when the projection alone changes. Custom layer
  inspectors can distinguish `LayerKind::ProjectiveTransform` from affine
  transforms.

- `RouteResult::wait` awaits one typed route result. Reading the value
  no longer allows the route result to be completed twice.

- Manual `OverlayEntry` handles report actual mount and unmount, with
  typed removal and disposal errors.

- `Overlay::host` mounts a bounded clipping overlay and exposes its
  state to entry builders through `Overlay::maybe_of`.

- `Overlay::try_insert_all` inserts an ordered group at the top or
  beside an existing entry without partially applying an invalid group.
  `Overlay::try_rearrange` can also move mounted entries without replacing
  their content, placing unlisted entries together at the chosen position.

- A Builder can follow its enclosing focus node with `Focus::is_at` or
  look up the node using `Focus::maybe_of_context`.

- `Listener::on_routed_pointer` exposes the hit-test transform alongside
  the existing raw coordinates. A held contact keeps its original transform;
  a fresh hover or wheel signal uses the current layout.

- `RestorationHandle::relocate_scope` moves inactive saved state and its
  nested scopes without overwriting an existing destination.

- `RestorationScope::take_json` returns the removed value, distinguishing a
  stored JSON null from a missing key.

- Mounted actions can opt into ancestor overrides and explicitly delegate to
  the overridden action. The same override order applies to shortcuts.
- Generic Flutter text-input clients can receive host lifecycle and editing
  notifications and replay their current editing value on reconnect. An
  exhaustive match on `FlutterTextInputClientEvent` must handle the new
  closure, focus, selector, autocorrection and toolbar variants.

- `AsyncSnapshot::require_data` distinguishes a missing value from a failed
  computation and retains an explicitly supplied stack trace. Construct
  snapshots with `nothing`, `waiting`, `with_data` or the error constructors
  instead of a struct literal.
- Futures and streams can carry an explicit failure trace to their mounted
  builders. Exhaustive `StreamEvent` matches must handle
  `ErrorWithStackTrace` in addition to ordinary `Error`.

### Changed

- `incular-wgpu` uses upstream Skrifa for vertical TrueType hinting on all
  platforms. Some small glyphs can differ from Flutter on Linux and Android,
  where Flutter uses FreeType v35.
- **Breaking (`incular-platform`):** `TextInputState::text` is an
  `Arc<str>`, so queuing the editing state for the platform shares the text
  instead of copying it. Build it with `.into()` from a `String` or `&str`,
  and compare with `&*state.text == "..."`.
- **Breaking (`incular-widgets`):** `TextFieldInputSnapshot::text` is an
  `Arc<str>` for the same reason; migrate the same way.
- **Breaking (`incular-host`):** `PresentOutcome::Presented` has a new
  `sources` field. Patterns that list its fields need `sources` or `..`.
- `incular-desktop`: on Windows and X11 a window now stays hidden until its
  first frame is drawn, as Flutter's Windows and Linux runners do, instead
  of showing an empty window for about half a second at launch. The time to
  first content is unchanged. The window's observed state reports it visible
  meanwhile, an explicit `set_visible` takes over, and a window whose first
  frame never comes is shown after two seconds. macOS still shows the
  window at once, as Flutter's runner does.
- **Breaking (`incular-platform`, `incular-widgets`):** `WindowOptions` and
  `WindowScopeData` have a new `kind` field. Struct literals without
  `..Default::default()` need `kind: WindowKind::Regular`.
- **Breaking (`incular-scroll`):** `ScrollPhysics::should_update` follows
  Flutter's `shouldUpdate`: it compares the composed chain kind by kind (and
  a bouncing policy's rate), plus custom release and deferred-loading hooks,
  instead of the resolved value. `BOUNCING.should_update(&BOUNCING.parent(CLAMPING))`
  is now `true`, and a device pixel ratio change is now `false`. Physics
  values that resolve alike but were composed differently no longer compare
  equal. A mounted scroll view given an updating policy gets a new
  `position_id` and keeps its pixels; compare `ScrollPhysics::chain()` or
  behavior instead of whole values if you relied on the old equality.

- The glyph atlas and the shared image and gradient texture caches adapt
  their budgets like the offscreen cache: when a frame keeps evicting pages
  or textures it draws again, the budget grows by a quarter (up to four
  times the configured value), and it steps back after about ten seconds
  without thrash. A screen whose glyphs need more pages than the budget no
  longer re-rasterizes them every frame: one such frame took 23.5 ms and
  now takes 0.43 µs (`cargo bench -p incular-wgpu --bench glyph_budget`).
  `GlyphAtlas::max_pages` reports the current budget; `set_max_pages` and
  `SharedTextureCache::set_limits` set the base it returns to
  (`SharedTextureCache::base_limits`). New counters:
  `GpuCounters::glyph_budget_growths`, `GpuCounters::glyph_page_budget` and
  `SharedTextureCounters::budget_growths`. `SharedTextureCache::end_frame`
  ends a frame of a cache used outside a renderer.
- A paint-only frame no longer re-collects the semantics of every top-level
  node. When nothing above the dirty subtree changed its semantics, the
  retained top-level edges are reused, the same way a retained list reuses
  its rows. One repainted leaf in a 1,000-row column took 81 µs per frame
  and now takes 26 µs (semantics alone: 57 → 4 µs).
- A text, image or other leaf whose content changes under tight constraints
  now re-lays out alone, like Flutter's relayout boundaries: its ancestors
  are laid out only when the leaf's size or baseline changes, or when an
  ancestor read its intrinsic or dry size. Changing one label in a
  1,000-row column of fixed-size rows went from 60 µs and four layouts to
  4 µs and one layout.
  This holds whatever sits between the leaf and the tight node: rows,
  columns, wraps, sizing boxes, transforms, stacks, `Positioned` children,
  routes and overlays. In a fixed-size list row of an icon and a label, a
  label change went from 171 µs and five layouts to 14 µs and two; with the
  label positioned in a stack, from 133 µs and six layouts to 10 µs and
  three. A layout whose own padding, alignment, spacing, size or decoration
  changes, or whose children are added or removed, now stops at a relayout
  boundary too: a padding change in one fixed-size row went from 124 µs and
  five layouts to 4 µs and two, and a badge added to a fixed-size row from
  119 µs and five layouts to 5 µs and two.
- `incular-wgpu` submits a frame's offscreen passes together instead of
  one queue submission per effect group. A submission costs tens of
  microseconds of driver work, so a frame of 20 blurred cards that all
  change (`effect_frames/blurred_cards`, DX12) went from 41 submissions and
  4.5 ms to 3 and 1.8 ms. Recorded passes still reach the GPU after at
  most 0.5 ms, so it starts on early groups while later ones are recorded:
  the eight offscreen groups of `clipped_frames` render 3–7% faster. Each
  group's instances and effect parameters now get bytes of their own
  until the submission. `RenderStats::queue_submissions` counts real
  submissions; `GpuCounters::effect_pass_submissions` counts effect
  command buffers.
- `incular-wgpu` records all of a frame's passes into one command encoder
  instead of one per offscreen group and effect chain: finishing an
  encoder costs as much driver work as a submission. The 20 changing
  blurred cards of `effect_frames/blurred_cards` render in 1.41 ms instead
  of 1.80 ms, and the eight offscreen groups of `clipped_frames` 6–7%
  faster. Recorded passes now reach the GPU after at most 0.25 ms.
- `incular-wgpu` stages a frame's small buffer writes (instance streams,
  effect parameters, the slot table) until its submission and hands
  writes that continue each other in one buffer to the queue as one. Each
  queue write costs about 2 µs of driver and staging work, so the 20
  changing blurred cards of `effect_frames/blurred_cards` went from 60
  writes to 4 per frame and render 8% faster (1.42 to 1.30 ms, DX12);
  `clipped_frames` is unchanged. Writes of 16 KiB or more still go
  to the queue at once, and native Direct3D 11 still writes effect
  parameters at once. New counter: `GpuCounters::queue_buffer_writes`.
- Updating a childless widget in place (same kind, same semantic
  configuration, with a semantic node of its own) rewrites only its own
  semantic node. It used to re-collect its subtree, which made every
  ancestor re-collect its child list: changing one `Text` among 1,001
  siblings re-collected all 1,001. One changed row of
  `signals/update_1k_cold_tree` now costs ~349 µs instead of ~463 µs
  (-25%), ten rows ~642 µs instead of ~751 µs. New diagnostic:
  `Diagnostics::semantics_visits`, the elements a semantics pass entered.
- Sibling path clips of the same shape share their stencil mask draws.
  Clip paths under a translation are now emitted in local space under that
  transform, so siblings reuse one path mesh, and consecutive clips whose
  scissors don't overlap increment and decrement every mask in one
  instanced draw. A grid of 384 star-clipped cells rendered in 1.04 ms
  instead of 3.27 ms. Pixels are unchanged.
- Scrolling a lazy list allocates about 40% less per frame (1008 → 597 for
  a `ListView.builder` of buttons). A child entering or leaving a list
  now re-collects only the list's own semantic child list and the new
  child, instead of every retained row. Rows with equal `MediaQuery` data
  share one set of media aspects. The child-list sync reuses its buffers.
- Resizing a window with many text fields allocates 40% less per frame:
  layers with fewer than 32 children no longer allocate and discard a
  cull-bounds cache on every recomposition.
- Rounded rectangles, borders and rounded clips upload 128 instead of 164
  bytes per GPU instance: the fill colour travels as four bytes (read back as
  exactly `byte / 255`), the translation as two lanes, and an unused second
  colour is gone. Pixels are unchanged.
- Solid-filled rounded rectangles and borders, the common case, now upload
  96 bytes per GPU instance: they leave out the gradient lanes, which only
  gradient fills read, and draw through solid entry points of the same
  shaders. A frame of 4,096 recoloured rounded rects uploads 393 instead of
  524 KB (bench `rounded_rects`). Frame time on an integrated GPU is
  unchanged; the saving is upload bandwidth. Pixels are unchanged on wgpu
  and native D3D11.
- Pointer hit testing in a long `Row`, `Column` or `Flex` (32 children or
  more) visits only the children under the pointer. The flex indexes its
  children along the main axis on the first hit after they move, and still
  visits every child that can be hit outside its box (transformed,
  translated, positioned). A pointer event over a 10,000-row column took
  about 300 µs and now takes 0.3 µs; shorter children lists walk as before.

- Blurred drop shadows keep their blur in a one-channel (`R8Unorm`) coverage
  texture instead of a full RGBA one, because the shadow composite only reads
  coverage. Retained shadow blurs and their temporaries take a quarter of the
  GPU memory and bandwidth: 12 shadowed cards held 14.1 MB of effect textures
  instead of 56.6 MB at sigma 12, and 17.5 MB instead of 70.1 MB at sigma 32.
  The output is pixel-identical.

- On Windows and Linux the desktop host's event loop now runs on whichever
  thread calls `run_application`. Winit refused anything but the main thread
  by default, which those platforms do not require; macOS keeps the check
  because AppKit does.

- The workspace's integration tests compile into one test binary, the new
  `incular-tests` package, instead of one binary per test file (about 2,400).
  Test files stay in `crates/<crate>/tests/`; each crate lists them in
  `tests/mod.rs` and sets `autotests = false`. Run them with
  `cargo nextest run -p incular-tests` (alias `cargo test-all`) and narrow a
  run with a filter such as `-E 'test(/^incular_widgets::/)'`; `cargo test -p
  <crate>` no longer runs a crate's integration tests. The
  `test-constrained` and `test-sequential` aliases are gone. `incular-wgpu`
  declares `links = "incular_wgpu"` so the test crate's build script can read
  its generated shader directory.

- **Breaking (`devtools`):** The `source` of
  `PreviewManifestError::Syntax` and `PreviewDependenciesError::Syntax` is now
  a `Box<toml::de::Error>`, which keeps the preview scaffold's results small.
  Code that reads the field keeps working through auto-deref; code that builds
  the variant wraps the error in `Box::new`.

- The WGPU renderer skips text that lies outside the window even when no
  clip encloses it. A 1,000-row column of text in a 320×120 window now
  uploads fewer than 256 glyph instances instead of 9,890, and the pixels
  are unchanged.

- Long lists under a clip flatten only the rows the clip can reach. A
  container with 32 or more children keeps its children's bounds while they
  stand still, and when they ascend along one axis (a list) the visible run
  is found by binary search. Scrolling a 5,000-row list now flattens in
  ~2.6 µs instead of ~306 µs, and the output is unchanged.

- Windows no longer redraw a frame whose scene is identical to the one they
  already show. Scenes flattened by `LayerTree` now carry a
  `SceneRevision` (`DisplayList::revision`) that changes only when the scene
  does, and the renderer settles a repeat at the same scale as
  `FrameOutcome::Unchanged` without lowering, uploading, encoding or
  presenting. On a 1100×720 window an identical frame went from a full
  render and vsync-paced present (~16.7 ms) to ~0.1 µs. Captures, resizes,
  scale changes, surface loss, unocclusion and X11 redraws still present.

- Flattening effect layers no longer re-walks their subtrees once per
  enclosing effect: subtree cache keys and source bounds are computed once
  per flatten. A 1000-card screen under three nested opacity groups
  flattens 37% faster, and flatten cost no longer grows with effect depth.

- `incular-wgpu` draws adjacent paths that share a cached mesh, gradient and
  clip (repeated icons, list bullets) as one instanced draw call
  (`GpuCounters::path_instances_merged`). It also skips re-uploading an
  instance stream that the GPU buffer already holds
  (`GpuCounters::instance_uploads_reused`), and discards clip stencil
  contents at the end of each pass, which saves memory bandwidth on tiled
  mobile GPUs. Clip stencils use the stencil-only `Stencil8` format, a
  quarter of the memory of `Depth24PlusStencil8` on Vulkan, Metal and GL
  (D3D11 and D3D12 keep a combined depth-stencil texture).
  Text and pixel-aligned or rounded rectangles that don't overlap no longer split
  each other's batches, so a list of rows with backgrounds and labels
  draws in two calls instead of two per row. The overlap test checks each
  line of text rather than the union of a whole text batch, so labels spread
  across a screen (a sidebar, a header) no longer block the backgrounds
  painted after them.
  The offscreen effect cache budget adapts to the screen: it grows (up to
  256 MB) when evicted effect textures are immediately rendered again, and
  shrinks back to 64 MB once the scene is calm or the window idles
  (`GpuCounters::offscreen_budget_growths`).

- The antialiased clip table persists across passes and frames. Each
  pass writes only the clip nodes that changed, instead of creating a
  texture, an index buffer and a bind group, and the table is reallocated
  only when a frame needs more clips than ever before
  (`GpuCounters::soft_clip_table_allocations`). A frame of 384 clipped cells
  in eight opacity groups renders 12% faster (`benches/clipped_frames.rs`).

- A stateful builder that ignores its constraints (the presentation of
  `Button` and other controls) rebuilds before layout, so its parent lays
  out again only when the new child changes size. Hovering a button in a
  column of 2,000 used to lay out the whole column; the frame's layout
  drops from 234 µs to 39 µs.

- Each render object records the element that owns it, so hit testing,
  parent data and painting find a node's element without a hash lookup.
  Hovering that column of buttons takes 17% less time per frame, and
  scrolling it 20% less.

- **Breaking (`incular-rendering`):** flattened scenes share retained
  pictures instead of copying their commands. `LayerTree::flatten` emits
  `PaintCommand::Picture { picture: PictureRef }` between the picture's
  `PushTransform`/`PopTransform`, so a dirty flatten costs per layer rather
  than per command: 1,000 pictures of 30 commands flatten 68% faster.
  Exhaustive matches on `PaintCommand` must handle `Picture`. Code that walks
  a flattened scene command by command should iterate
  `expand_pictures(list.commands())` or call `DisplayList::expanded()`,
  which yield exactly the commands the scene held before.

- **Breaking (`incular-wgpu`):** `FrameOutcome` has a new `Unchanged`
  variant, and `WindowGpuPresentation` a new `unchanged_frames` counter.
  Exhaustive matches must handle `Unchanged`: the window shows the requested
  scene, so treat it like `Presented` without statistics (`presented()` is
  `true`, `stats()` is `None`). Call `WgpuRenderer::forget_presented_scene`
  when the platform may have discarded a window's pixels.

- Desktop windows render and present on a compositor thread, so the UI
  thread no longer waits for the swapchain: with D3D11 it spent about 14 ms
  of every 16.7 ms frame blocked in present. At most two frames per window are
  queued or presenting, so vsync still paces the application. Rendering now
  overlaps the next frame's build: an unpaced Vulkan surface with 8 ms builds
  runs at 121 fps instead of 101 (15 ms builds: 65 instead of 58), and a
  vsync-paced D3D11 window whose GPU work nearly fills the frame gains
  2–7 fps. Light frames that already hold the refresh rate are unchanged. Set
  `INCULAR_COMPOSITOR_THREAD=0` to present on the UI thread; browsers, popups
  and the mobile embedder still do.

- **Breaking (`incular-host`):** `PresentOutcome` has a new `Unchanged`
  variant for frames the window already showed; handle it like `Presented`.

- **Breaking (`incular-host`):** `HostSurface` presentation can be queued on
  a `Compositor` thread (`HostSurface::threaded`, `HostSurface::settle`).
  - `HostSurface::present` takes the `DisplayList` by value and may answer the
    new `PresentOutcome::Queued`.
  - `PresentOutcome::Presented` is a struct variant: match
    `Presented { stats, gpu }`, where `gpu` replaces reading
    `renderer().gpu_frame_timings()` afterwards.
  - `HostSurface::renderer` returns a lock guard and `renderer_mut` is gone:
    use `renderer()` for both, and `idle_renderer()` for idle trimming.
  - Request captures and repaints with `HostSurface::request_capture` and
    `HostSurface::forget_presented_scene` instead of calling the renderer.

- **Breaking (`incular-rendering`):** Match `UnbalancedCanvas` as an
  enum. It distinguishes an unmatched restore from recording that
  ends with open saves, including the remaining save depth.

- **Breaking (`incular-widgets`):** Container struct literals that set a
  decoration directly must convert it to `Decoration`, for example
  `decoration: Some(my_box_decoration.into())`. Fluent and generated
  builders still accept `BoxDecoration` directly.

- **Breaking (`incular-widgets`):** Use `overlay_child_layout_builder`
  instead of `overlay_child_paint_transform_builder` and read
  `info.child_paint_transform`. The callback now runs only with a measured
  anchor. `OverlayChildLayoutInfo` literals also need `child_size` and
  `child_paint_transform`; `anchor_rect` still reports transformed bounds.

- Connected widget previews refresh the generated Cargo inputs before requesting
  a restart. Pass the unmodified host Cargo template to
  `PreviewIdeReloadHost::new` before the publication callback.

- **Breaking (`incular-navigation`):** Exhaustive matches on `PopResult`
  must handle `HandledLocally`. It means back consumed a local history
  entry without popping or completing its route.

- **Breaking (`incular-widgets`):** Ordinary inherited values now pass
  through `LookupBoundary`, matching Flutter. Use `LookupBoundary::lookup`
  or `LookupBoundary::depend_on` to stop a lookup at the boundary. Use
  `Widget::environment_boundary` to hide all outer inherited values.

- **Breaking (`incular-widgets`):** `FocusScope::autofocus(true)` focuses the
  scope itself rather than an arbitrary child. Use
  `autofocus_first_descendant(true)` to retain the previous traversal-first
  behavior, or explicitly request autofocus on a specific child.

- A raw obscured editor must be single-line. Mounting or updating an
  obscured multiline field now returns a configuration error.

- Direct widget updates now return a configuration error instead of panicking
  when the new widget type differs. Update the retained parent to replace a
  child with a different type.

- **Breaking (`incular-widgets`):** replace reads of
  `ContextMenuButtonItem.button_type` with `button_type()` or use
  `kind()` to distinguish newer actions such as Translate. Replace item
  struct literals with `ContextMenuButtonItem::new` or `disabled`, and set an
  optional label with `label`. Both constructors accept legacy button types.

- **Breaking (`incular-platform`):** exhaustive matches on
  `WindowEventKind` must handle `FocusChanged`, which carries the optional
  platform navigation direction. Existing `Focused` and `Unfocused`
  lifecycle events continue to work and report `Undefined` direction.

- `FlutterPlatformMessenger::send_platform_message` now takes
  `Option<Vec<u8>>` for its request. Existing method-channel implementations
  receive `Some(encoded_request)`; handle `None` as a true null message.

- **Breaking (`incular-core`):** `HslColor` and `HsvColor` public
  components now use `f64` so fractional animation steps round to the
  same RGBA bytes as Flutter. Constructors and setters still accept
  `f32` values. Where a caller needs an `f32` component, cast at that
  boundary; use `lerp_ref` with an `f64` factor for exact rounding.

- **Breaking (`incular-text`):** exhaustive matches on
  `TextScalerKind` must handle `System` and `ClampedSystem`. The latter
  retains its clamp bounds independently of the current factor.

### Fixed
- `incular-widgets`: a list item that a sliver viewport rebuilt during its
  own layout could leave a change inside a fixed-size box unlaid until the
  next frame, such as a child added to a row with zero size and no
  semantics node. Layout now finishes every relayout boundary queued while
  others are laid out.
- `incular-widgets` on Android and iOS: every layout, paint, semantics and
  reconciliation pass switched to a freshly mapped 2 MiB stack, because
  `stacker` cannot find the thread's stack limit on those platforms and so
  assumed the stack was full. Android's GWP-ASan, which samples
  allocations in shipped apps, unwinds through frame pointers on a sampled
  free, and it could walk off the end of that segment and crash the app
  (seen as a rare `SIGSEGV` in `android_unsafe_frame_pointer_chase`). The
  passes now read the native stack limit and stay on the thread's own stack
  until it is really short of room.
- `incular-wgpu`'s package left out `shader_source.rs`, which its build
  script needs, so a crate packaged from it could not build.
- `Simulation::capture` (and DevTools screenshots) could fail with "the
  renderer did not return a capture" when a frame already rendering on the
  compositor thread finished after the request. Only a frame that was asked
  for the capture now answers it.
- DevTools: the Performance view's "Other" phase was 87–89% of a frame
  because it held the renderer's CPU work (prepare, encode, submit) and
  runtime messages. Both are now their own phases, "Render" and
  "Messages", so the bar names where the time went.
- `incular-wgpu`: `RenderStats::draw_calls` counted only the window pass
  and presentation, so a frame with blurs, opacity groups or other
  offscreen work reported fewer draws than its `draw_breakdown`, and
  DevTools showed two different totals. It is now the breakdown's total.
- `incular-wgpu`: the native D3D11 renderer, the default on Windows, let
  DXGI queue three frames ahead of the display instead of the one its
  surface configures, so input reached the screen up to two frames later
  than on the other backends. A GPU-bound animation now keeps one frame
  queued instead of three, at the same frame rate.
- `incular-wgpu`: `RenderStats::encode_us` and `submit_us` were the same
  number, both measured from the end of lowering to presentation, so
  DevTools and the runtime's frame timings counted the renderer's encode
  and submit time twice. `submit_us` is now the time in queue submissions
  after lowering plus presentation, and `encode_us` the rest.
- `incular-core`, `incular-wgpu`, `incular-widgets`: the internal fast
  hasher lost the high bits of each 8-byte word, so short strings that
  differed in their last bytes collided (`"ab"` hashed like `"ab\0"`, and
  3,000 labels like `"label 1234"` had 112 full collisions). It is now
  foldhash with a fixed seed.

### Added

- Raw editable text exposes selection height and width styles. A configured
  selection highlight remains visible when the editor loses focus.

- Synthetic raw pointer presses and contact moves default to the primary
  button unless given an explicit button mask. Zero is not treated as hover
  by the contact-motion constructor.

- `Runtime::select_editable_position_at` selects from laid-out global points
  without requesting focus, and preserves backward selection direction.

- Laid-out editables can report local selection endpoints, including the
  direction of each visible edge and a caret fallback for invisible text.

- Preview host operations now wait for the connection, coalesce bursts,
  and keep a pending restart ahead of ordinary reloads.

- Preview hosts can inspect a source without publishing a reload. Watch
  events and inspection skip a disposed analysis context.

- Flutter-compatible embedders can acknowledge services initialization and
  request host-managed deferred assets by component name.

- Flutter-compatible embedders can install `FlutterTextInputBinding` at
  startup to acknowledge text-input messages before an editor attaches.

- `Application::observe_window_focus` forwards typed platform focus events
  with the live window ID and direction.

- `RequestFocusIntent` and `RequestFocusAction` can focus and reveal a
  mounted node. WidgetsApp supplies the default action; a local action or
  an intent callback can replace its behavior.

- `Viewport` and `CustomScrollView` support typed pixel and
  viewport-relative cache extents, including semantics reach.

- `EditableText::fixed_scroll_offset` can fix the local viewport position
  without changing the selection or giving up clipping.

- Mounted focus scopes can choose a preferred descendant scope without
  discarding its focused child or stealing focus from another branch.

- Standalone velocity trackers expose typed errors for out-of-order samples
  and empty platform fling histories.

- `OffsetPair` keeps local and global pointer positions or deltas together
  and performs arithmetic in each coordinate space.

- `Transform::scale_non_uniform` scales horizontal and vertical axes
  independently around the same center as uniform scaling.

- `Transform::flip` mirrors either or both axes about the child's center,
  including its pointer hit targets.

- Flutter-compatible text-input embedders can send full editing-state
  messages. Invalid UTF-16 ranges leave the active editor unchanged.

- `BoxDecoration::padding()` exposes border insets without resolving logical
  start and end edges prematurely.

- Directional and mixed border radii can resolve an optional text direction
  without silently guessing how to map start and end corners.

- `FocusScope` accepts independent widget settings for skipping its own
  traversal node, excluding descendants from traversal, and allowing
  descendant focus requests.

- Window semantics queries report unknown view and node IDs separately.
  Debug allocation listeners can observe matching semantics-handle lifetimes.

- Widget preview tooling can generate Rust factory registrations with
  stable import aliases, omitting sources outside importable packages. It can
  also write local scaffold connection metadata as escaped Rust constants.

- Inline text spans expose speech metadata and UTF-16 position lookup,
  keeping presentation labels separate from literal layout text. Rich paragraph
  comparisons distinguish nested inline child changes from paint-only edits.
  Inherited locale and spell-out ranges follow the spoken UTF-16 text.

- Gesture hit-test results can share a live target path and transform stack
  without adding reference counting to ordinary owned hit tests.

- Shared alignment geometry preserves physical and relative coordinates
  through interpolation and arithmetic, and diagnoses missing direction.

- Animation controllers can return an identity-preserving diagnostic when an
  already disposed controller is disposed again.

- Custom animations can track local value and status listeners and start or
  stop observing a parent only on the first or last actual registration.

- Basic platform message channels send and receive unwrapped binary, UTF-8,
  JSON, and standard-codec values. Null stays distinct from empty bytes.

- JSON platform method channels support required or optional replies, typed
  list and map results, and inbound success and error envelopes.

- Platform services can manage system text-menu ownership, target geometry,
  and custom actions using Flutter-compatible channel messages. A focused
  editor can supply the default items and its logical selection rectangle.
  Writable iOS editors honor native-menu capability and offer localized
  selection actions only for nonblank, unobscured text.

- Platform receivers can buffer early plugin messages and drain them in order
  when a local handler is installed. Each message has a one-shot reply.

- Runtime windows can override key-message routing and report callback failures
  with their original payload and key message, without losing pressed state.

- FontLoader registers asynchronously supplied faces under one family in
  declaration order, including for already mounted text.

- Core exposes opt-in synchronous timeline capture, draining and named
  duration aggregation.

- Custom shape borders can provide forward and reverse interpolation used
  by ShapeDecoration painting, clipping and hit testing.

- Mono-drag recognizers support latest-contact, summed, and frame-based
  boundary or averaged multi-touch movement.

- Standalone long-press recognizers can join an external gesture arena.

- A window can retain accessibility semantics independently of its native
  host, with listeners for effective enable and disable transitions.

- Retained editors can report their scroll extent, including wrapped lines
  below the viewport and the horizontal caret reservation.

- A mounted editor can report the local text bounds of an IME composing range.

- Retained editable text can measure its minimum and maximum intrinsic widths.
  Only maximum width includes the caret reservation.

- Automatic ShowOnScreen can reveal a mounted box or subrectangle
  through nested viewports, including coordinated scrolling animations.

- Scrollable can query an enclosing viewport's reveal offset and the
  resulting rectangle without changing the scroll position.

- A runtime window can bind a system sound host for click, tick and alert
  requests. Locked modal barriers request an alert on a completed tap.
  Unbound hosts ignore sound requests.

- `widgets::ModalBarrier` provides a transparent-by-default static veil, shared
  gesture handling with `AnimatedModalBarrier`, and guarded dismissal through
  the nearest route outlet. Both barrier types accept a notifier for
  accessibility-only bounds insets.

- Fonts can be registered under package-qualified family aliases. Existing text
  layouts refresh when the named font becomes available.

- Linear text scalers can be clamped with validated bounds.

- Predictive back can decode Flutter-compatible standard method messages.
  Invalid progress or swipe edges return typed errors.

- FractionallySizedBox and AnimatedFractionallySizedBox support childless layout.
  FractionallySizedBox and OverflowBox accept logical start/end alignment.

- LimitedBox supports an optional child. Its caps never undercut a parent minimum.

- Table supports per-cell vertical alignment, Fill, and IntrinsicHeight.
  Each row measures independently; Fill never makes its row taller.

- Accessible table rows can be revealed in an enclosing scroll view,
  using their latest layout bounds.

- Table publishes retained accessibility rows and cells. Focus changes
  update an editor inside its existing cell instead of recreating the
  surrounding accessibility nodes.

- Accessibility role values include Table, Row, Cell and ColumnHeader,
  with native AccessKit and web mappings.

- Table paints opt-in TableBorder strokes over its cells. Border defaults
  and removed borders leave no paint commands or foreground picture.

- TableBorder describes and paints physical outside edges and inside row
  and column dividers, with no stroke unless a side is supplied.

- Wrap supports painting overflow clips in the requested mode. It leaves
  fitting children unclipped and defaults to no clip.

- ScrollController and PageController expose viewport attachment and
  detachment callbacks and a live-client check.

- PageView scroll notifications expose immutable page metrics and
  support copying a snapshot with changed fields.

- Lazy PageView builders can resolve keyed pages after reordering so that
  a kept-alive page carries its state to the new index.

- incular-widgets: external FocusScope nodes can own primary focus, remember
  their last child, and restore it across nested scopes. Runtime exposes
  primary focus observers and early/late focus keyboard handlers.

- incular-widgets and incular-rendering: box-relative radial and sweep
  gradients animate and paint through wgpu. Explicit gradient positions
  can be validated with GradientStops::from_colors.

- `incular-widgets`: attributed accessibility label, value, and hint setters
  preserve UTF-16 pronunciation spans in retained and mobile projection data.

- `incular-widgets`: Stack and IndexedStack accept directional alignment and
  an explicit text direction. Positioned can be constructed from a physical
  or relative rectangle or from fixed-direction insets.

- `incular::widget_previews`: compose programmatic previews with ordered
  wrappers, themed scopes, and host metadata, without a design-system dependency.

- `incular-text`: editing values can check whether their composing range
  is present and valid for the UTF-8 text.

- `incular-platform`: hosts can report a hover device joining or leaving
  at a known position without manufacturing a pointer move.

- `incular-widgets`: animation and listenable builders can observe
  disposable ChangeNotifier instances, and listenable builders can
  observe FocusNode.

- `incular-core`: ChangeNotifier provides ordered synchronous notifications
  and explicit disposal that releases retained callbacks.

- `incular-runtime`: accessibility actions can target a logical window
  position, including custom actions on a merged or transformed node.

- `incular-widgets`: semantic tap and long-press hints describe the
  standard action without registering a second callback.

- `incular-accessibility`: the desktop AccessKit projection exposes
  labeled custom actions and validates requests against the live node.

- `incular-widgets`: Semantics can register named custom actions, including
  dispatch to the correct visible child of a merged semantics node.

- `incular-semantics`: named and overriding custom action descriptions
  now have canonical identifiers and reverse lookup.

- `incular-animation`: transient callbacks can wait for the next frame
  without requesting a new one.

- `incular-widgets`: Focus exposes focus-change callbacks and independent
  descendant focus and traversal permissions.

- `incular-runtime`: wheel hosts can be notified when no retained
  listener or viewport claims a pointer signal.

- `incular-runtime`: dispatch timestamped raw pointer samples without
  dropping synthesized motion metadata before scale recognition.

- `incular-widgets`: box-relative linear gradients resolve logical
  endpoints with text direction and reuse shaders across retained paints.

- `incular-widgets`: directional decoration radii follow inherited text
  direction in both painting and hit testing.

- `incular-widgets`: box borders expose inner and outer paths, with
  directional insets resolved before building the inner outline.

- `incular-widgets`: physical and directional borders can paint directly
  to a canvas at a supplied rectangle.

- `incular-widgets`: `BorderSide` can copy selected fields and convert to
  renderer-neutral stroke paint.

- `incular-widgets`: physical and directional borders support optional
  interpolation endpoints, including extrapolation.

- `incular-widgets`: physical and directional borders can merge compatible
  sides; directional borders expose per-side scaling and uniformity.

- `incular-widgets`: `CallbackShortcuts` accepts `CharacterActivator`
  alongside logical and physical key bindings.

- `incular-animation`: added opt-in debug frame banners and a check that
  their switches were reset.

- `incular-runtime`: added ordered window-wide hardware key handlers.
  Handled events still reach focused listeners and other handlers.

- `incular-runtime`: exposes pressed physical positions, portable logical
  keys, and lock toggles observed from the delivered keyboard stream.

- `incular-core`: added Flutter-compatible C0/C1 control classification
  for single logical keyboard labels.

- `incular-platform`: added Flutter-style overlay copies, value hashing,
  and ordered diagnostics for status and navigation bar styles.

- `incular-core` and `incular-widgets`: added merged dependency listeners
  with owned detach and `ListenableBuilder` support.

- `incular-core`: added Flutter-style signed duration interpolation in
  microseconds, including negative durations and extrapolation.

- `incular-core`: added `CachingIterable` for lazy, repeatable iteration over
  a single source, with separately cached derived sequences.

- `incular-core`: added ordered observer lists with Flutter's two duplicate
  policies and a `clamp_double` helper that maps NaN to the upper bound.

- `incular-animation` and `incular-runtime`: the UI scheduler can run
  short, prioritized tasks separately from background jobs. The default
  policy waits for animations before running idle-priority tasks.

- `incular-animation`: added a debug assertion and a recoverable check
  for a time-dilation scale that has not been reset to 1.

- `incular-animation`: `Priority` provides Flutter's idle, animation, and
  touch bands with clamped relative offsets.

- `incular-animation`: `schedule_forced_frame()` and
  `Ticker::set_force_frames` can explicitly request frames during a
  lifecycle pause when the host still supplies them.

- `incular-animation`: `current_system_frame_time()` reads the latest
  raw host timestamp without animation dilation or epoch adjustment.

- `incular-widgets`: `Container::transform_alignment` selects a physical
  or direction-relative transform pivot without changing layout.

- `incular-widgets`: `BoxDecoration::clip_path` and `hit_test` expose the
  outline and local hit geometry for rectangles, rounded boxes, and circles.

- `incular-config`: `Constraints::try_normalized` clamps negative bounds to
  zero and raises an inverted maximum to its minimum, while rejecting NaN
  and positive-infinite minimums.

- `incular-widgets`: `Semantics::accessibility_focus_block_type` blocks
  accessibility focus for a node or subtree without changing keyboard
  focus or removing the node's other actions.
- `incular-android`: mouse and stylus hover reach widgets, and mouse wheels and
  trackpads scroll the viewport under the pointer. Mouse buttons and stylus
  orientation and barrel buttons reach raw pointer listeners.
- `incular-widgets`, `incular-material`: touch text selection handles on text fields, as Flutter's `MaterialTextSelectionHandleControls`. `TextSelectionHandlesState` presents the start and end (or collapsed) handles through an overlay portal; `TextSelectionHandles::hit_test` returns the handle under a point. The Material `TextField` paints 22 px teardrops in the primary colour. A touch long press or double tap shows the range handles, and an Android touch tap in a focused field shows the caret handle. Typing, a mouse press, losing focus and a read-only field close them. A touch or stylus press on a visible handle drags it, with the Android and Apple rules of Flutter's `TextSelectionOverlay`: the handles never cross or collapse on Android, and the drag snaps to whole lines. The handle hit area is 48 px. Tapping the collapsed handle without moving past touch slop toggles the touch toolbar, and the toolbar hides while a handle moves and shows again after a range drag.
- `incular-widgets`: `RemovePadding` hides chosen safe-area sides from a subtree, as Flutter's
  `MediaQuery.removePadding`. Use it to stop a nested `SafeArea` or bar from padding a
  side that an outer widget already handles.
- `incular-material`: `AppBar::primary` and `Scaffold::primary` (default `true`), as Flutter.
- `incular-material`: `AppBar` annotates the system bars from its background, as Flutter's
  `systemOverlayStyle` does. The status-bar icons are dark on light backgrounds and light on
  dark ones, and Material 3 leaves the status bar transparent. `AppBar::system_overlay_style`
  overrides the derived style, and `ThemeData::estimate_brightness_for_color` follows Flutter's
  luminance threshold. `SliverAppBar` inherits this through its app bar. `AnnotatedRegion` and
  `SystemUiOverlayStyle` are in the facade prelude.
- `incular-platform`: `SystemUiOverlayStyle`, Flutter's status and navigation bar
  style with optional fields and the `LIGHT` and `DARK` constants. A window takes it
  imperatively with `Application::set_window_system_ui_overlay_style` (Flutter's
  `SystemChrome.setSystemUIOverlayStyle`), or an `AnnotatedRegion` over the bar sets it
  per frame, merged as `RenderView` does. On Android the icon brightness and bar colours
  follow the style; iOS, desktop and web do not apply it yet.
- `incular-android`: the shell publishes the `JavaVM` and the application
  context through [`ndk-context`](https://docs.rs/ndk-context) before the
  app's `main` runs. Crates that call into Android read them from there, so
  `webbrowser` can open links, for example.
- `incular`/`incular-android`: a `platform-verifier` feature initializes
  `rustls-platform-verifier` with the app context. HTTPS clients that verify
  through it, such as reqwest's default `rustls` backend, then use Android's
  trust store; without it they panic on the first request. Other platforms
  need no setup.
- `incular-cli`: when the app depends on `rustls-platform-verifier`,
  `incular build android` adds its Kotlin component, at the version in the
  app's lockfile, to the generated Gradle project.
- Android text input, following Flutter's `TextInputPlugin`:
  - `incular-android`: tapping a field opens the soft keyboard. An
    `InputConnection` reports the input method's whole editing state
    (composing text, autocorrect, swipe typing, backspace), and the field's
    keyboard type and action key follow its input options.
  - `incular-android`: hardware keys reach key handlers and text fields.
  - `incular-android`: copy, cut and paste use the system clipboard.
  - `incular-android`: the system back button (and the Android 13+
    `OnBackInvokedCallback`) first reaches the focused key handlers as
    `Code::BrowserBack`, then closes popups, then asks the pop-route
    observers. If none of them takes it, the activity finishes, as with
    Flutter's `SystemNavigator.pop`.
  - `incular-runtime`: `Runtime::handle_text_editing_state` and
    `Runtime::handle_back_button`, with matching `Application` and
    `MobileEngine` entry points, give embedders those two paths.
  - `incular-text`: `TextEditingDelta::between` builds the smallest edit
    between two values, so input formatters see platform edits as user
    edits.
  - `incular-mobile`: `text_offsets` converts between Android's UTF-16
    offsets and Incular's UTF-8 ones.
- Touch text selection toolbars, as in Flutter. On Android, iOS and Fuchsia,
  a long press shows a horizontal toolbar above the selection, or below it
  when there is no room above:
  - `incular-material`: `TextSelectionToolbar` and
    `TextSelectionToolbarTextButton`.
  - `incular-controls`: the themed panel.
  - `incular-widgets`: `TextSelectionToolbarLayoutDelegate` places either
    toolbar.

  The Paste item appears only when the clipboard holds text
  (`Clipboard::has_text`, Flutter's `hasStrings`).
- `incular-widgets`: `BackGestureObserver::handle_pop_route` and
  `dispatch_pop_route`, Flutter's `didPopRoute`. `Navigator` pops on it.

### Changed

- **Breaking (`incular-animation`, `incular-scroll`, `incular-widgets`):**
  Curves now implement Clone instead of Copy so runtime blends can own
  and release their operands. Clone curves when reusing owned values;
  sampling borrows them. Curve-bearing styles, tweens, transitions,
  scroll runs and ensure-visible options likewise use Clone. Build
  const styles with struct literals and the named curve constants.

- **Breaking (`incular-widgets`):** TableCell vertical alignment uses
  TableCellVerticalAlignment rather than CrossAxisAlignment. Use Top,
  Middle, Bottom or Fill in place of Start, Center, End or Stretch.
- **Breaking (`incular-layout`):** TableChild literals must supply
  `vertical_alignment` or use `TableChild::new(size)`. Exhaustive
  TableCellVerticalAlignment matches must handle Fill and IntrinsicHeight.

- **Breaking (`incular-semantics`):** Exhaustive matches on Role must
  handle the four table roles.

- **Breaking (`incular-layout`):** Table layout struct literals must supply
  `text_direction` or use `..Table::new(columns)` for the LTR default.

- **Breaking (`incular-scroll`):** ScrollMetrics struct literals must set
  `page_viewport_fraction` to `None` for ordinary scrolling or use
  `..Default::default()`. PageView notifications set the fraction for you.

- **Breaking (`incular-semantics`):** exhaustive `SemanticState` literals need
  `text_direction: None` and `text_attributes: None` unless explicitly supplying
  accessibility reading direction or pronunciation spans. Literals using
  `..SemanticState::default()` are unchanged.
- **Breaking (`incular-widgets`):** `RelativeRect::to_rect` returns container-local
  coordinates, matching Flutter. Use `to_global_rect` if you need the container
  origin applied as in previous releases.
- **Breaking (`incular-semantics`):** exhaustive `SemanticState` literals
  need `accessibility_focus_block_type: AccessibilityFocusBlockType::None`
  unless the annotation blocks accessibility focus. Struct literals using
  `..SemanticState::default()` keep the previous behavior.
- **Breaking (`incular-gestures`):** match `GestureAction::LongPress { .. }`
  instead of the unit variant. A release that catches up a missed deadline
  carries start and end details so the arena can dispatch both phases in
  order after accepting the recognizer. Existing widget callbacks are unchanged.
- **Breaking (`incular-mobile`):** `TouchSample` now requires `device`, `buttons`,
  `button`, `stylus`, and `age`. Custom embedders should pass the native device
  ID (or `0`), pressed-button mask, changed button and stylus metadata when
  available, and elapsed time since the sample was recorded (`Duration::ZERO`
  for delivery time).
- **Breaking (`incular-core`, `incular-platform`):** exhaustive matches on
  `InputEvent` and `PlatformEvent` should handle `ScrollAt` and `InputAt`,
  respectively.
- **Breaking (`incular-material`):** `MaterialScrollBehavior::wrap` takes the theme, so the overscroll indicator can follow the Material version and colour scheme. Migrate by passing `&theme` as the first argument. Added `MaterialScrollBehavior::scroll_behavior_for(&ThemeData)`, which picks the Material 3 Android stretch or the Material 2 glow in the secondary colour, as Flutter's `MaterialScrollBehavior` does. `incular-widgets` `ScrollBehavior` gains `overscroll_indicator_style` and `glow_color`.
- **Breaking (`incular-platform`, `incular-widgets`, `incular-material`):** `TextInputType::Number` and
  `TextInputTypeHint::Number` carry `{ signed, decimal }` so a numeric keyboard can offer a decimal
  point or a minus sign, as Flutter does. Migrate `TextInputType::Number` to
  `TextInputType::NUMBER` (integers only, as before) or `TextInputType::number_with_options(signed,
  decimal)`; the same for `TextInputTypeHint` (`NUMBER` / `number_with_options`).
- `incular-platform`, `incular-runtime`: `TextInputCommand::SetClient` attaches and reconfigures the field without
  showing the keyboard; `TextInputCommand::Show` shows it. Adapters that showed the keyboard on
  `SetClient` must handle `Show`.
- **Breaking (`incular-navigation`):** `Navigator::observe_back_gestures` is
  removed because a navigator now registers itself when it is created, so the
  system back pops its routes and predictive back follows the top route. Migration:
  delete the call. A navigator that is dropped stops following back. Nested
  navigators: back goes to the newest one first and falls through to the
  outer ones when it cannot pop.
- **Breaking (`incular-platform`):** `PlatformEvent` gained
  `TextEditingState` and `TextInputCommand` gained `Show` (Flutter's
  `TextInput.show`, sent when the focused field is tapped again). Add arms
  for them to exhaustive matches. Hosts without a soft keyboard can treat
  `Show` like `Update`.
- `incular-runtime`: on Android and iOS a touch outside the focused text
  field leaves it focused, with the keyboard up, as Flutter's
  `EditableText` does there. Mouse and stylus presses still unfocus it.

### Fixed
- `incular-wgpu`, `incular-host`: on macOS a window sometimes stayed empty
  until it was resized or covered and uncovered, about one launch in
  twenty. Metal reports a just-shown window occluded for a moment; the
  host parked the window until an unocclusion event, which could arrive
  before the skipped frame settled and so was lost.
  `FrameSkipReason::SurfaceOccluded` now asks for a retry with the usual
  backoff, and windows the host knows are hidden still wait without
  waking.
- `incular-wgpu`: on WebGL2, the first morphology or stretch effect panicked
  while building the coverage resample pipeline. Two integer-vector `select`s
  became `mix(ivec2, ivec2, bvec2)`, which GLSL ES 3.00 lacks; they now
  select on a scalar condition. The WebGL shader test now rejects that
  pattern.
- `incular-widgets`: resizing a `SingleChildScrollView` rebuilt every
  descendant's semantics; it now updates only bounds and hidden flags, cutting
  a 500-button resize frame from about 2,000 allocations to under 40.
- `incular-wgpu`: `FilterQuality::Medium` minification could round an exact
  half-step sample down, one 8-bit step off Flutter; it now rounds ties up
  like Flutter's raster.
- `incular-controls`: a read-only `Checkbox` or `Switch` reported itself as
  disabled to accessibility. Its declared enabled state now wins over the
  inner action surface.
- `incular-material`: an autofocused `ListTile` trapped focus in its own scope, so
  Tab could not leave it. Autofocus now goes on the tile's action node, as
  Flutter puts it on the `InkWell` focus node.
- `incular-widgets`: a `Container` with both `color` and a bordered, rounded
  `BoxDecoration` painted no fill; the decoration now uses `color` when it has
  none. `Dialog` surfaces are filled again and no longer paint an invisible
  border.
- `incular-material`: menu panels follow Flutter's `_MenuPanel`: a scrolling
  column sized to its widest item by `IntrinsicWidth`. A `MenuAnchor` with
  the default unconstrained cross axis failed layout with "Vertical viewport
  was given unbounded width".
- `incular-widgets`: transient popups are measured against the loosened
  space they may occupy, as Flutter's `_MenuLayout` does, instead of
  unbounded constraints. A shown popup's semantics leave the clip of the
  scroll view its portal sits in, so a cascading submenu beside its parent
  menu is exposed to accessibility.
- `incular-widgets`: toggling `IgnorePointer.ignoring` or
  `AbsorbPointer.absorbing` under a resting mouse now refreshes hover, as
  Flutter's `MouseTracker` does after every frame. A `Text` under a
  role-carrying `Semantics` keeps its own labelled node beside a native
  header owner instead of merging into it.
- `incular-widgets`: `NavigationToolbar` lays out like Flutter's: leading
  fills the bar height at the start edge, trailing is centered vertically at
  the end, and a centered middle is pushed clear of both. It was a
  space-between `Row`. `Container(width:, height:)` now builds Flutter's
  `ConstrainedBox`.

- `DragGestureDetector::with_kind` applies its device kind's pan slop. Each
  press used to reset the recognizer to an unknown device, so a mouse drag
  needed the 36 px touch slop instead of Flutter's 2 px precise slop.

- A Hero's placeholder under an offstage route no longer stops a frame with
  "pending paint is not recorded on every ancestor". A layout request
  carrying a repaint now marks each node it dirties as leading to paint,
  instead of stopping at a parked descendant under a hidden branch.

- `GpuCounters::draw_calls` and `text_draw_calls` count again, now for
  every encoded pass (window frames, offscreen groups and layer-image
  captures). `rectangle_instances`, `glyph_instances` and
  `image_instances` again add up each presented frame. All five had
  stayed at zero since the transparent-presentation rework.

- The effect resample shader now compiles on Direct3D 12 adapters that use
  the FXC shader compiler. Previously every morphology (dilate, erode) and
  viewport stretch effect failed with error X3500 on those adapters.

- The web build runs on WebGL2 again. Every page had failed at startup,
  because the shaders used three features that GLSL ES 3.00 lacks:
  - The antialiased clip table was a fragment storage buffer. It is now an
    `Rgba32Uint` texture on every backend.
  - Mipmapped images queried `textureNumLevels`. The shader now derives
    the highest mip from the texture size.
  - Path coverage used a `noperspective` varying. The web build now
    interpolates it linearly instead.

  A new test translates every built-in shader to WebGL2 GLSL, so these
  regressions now fail CI.
- A lone backdrop Gaussian now mirrors at the target edge when tile mode
  is omitted. Explicit tile modes and subtree blur defaults are unchanged.

- Backdrop blur now scales its horizontal and vertical kernels with an
  axis-aligned widget transform and swaps those axes at quarter turns.
  Rotated and sheared Gaussian blurs keep their local directions, even
  when a wide kernel needs prefiltering.

- Switching between the static blur shortcut and an explicit Gaussian
  filter now keeps the same retained image-filter layer.

- Foreground Gaussian filters now scale and swap their kernels with
  axis-aligned placement. Enclosing effects keep the enlarged halo.
  Unbounded Decal blurs also follow diagonal placement. Exhaustive
  `PaintCommand::PushBlur` patterns must account for `placement`.

- Bounded foreground Gaussian blurs scale and swap their kernel axes with
  widget placement while sampling inside their local bounds. Diagonal
  placement uses Flutter Impeller's target-axis projection for bounded
  foreground and backdrop filters. Bounded foreground blur uses Impeller's
  four-tap prefilter and halo bounds at full, half, and quarter resolution,
  including fractional translations of sources with whole-pixel dimensions.

- The default Windows D3D11 renderer builds the convex coverage shaders
  and uses native bindings for image and matrix filters.

- WebGL2 can start the canvas renderer and draw antialiased clips. The
  browser renderer reads clip data from a texture and uses shader
  operations available on WebGL2.

- Canvas vertex colors round consistently at partial opacity, including
  gradient-shaded meshes with ordered dither.

- Fractional Canvas image edges round premultiplied color before blending.

- Canvas atlas blends round premultiplied output before source-over.

- Projective transforms now use either sign of a finite, nonzero
  homogeneous divisor for pointer input, while retaining separate
  visibility clipping for paint.

- An unfiltered 4×4 Transform with collapsed depth no longer paints
  its child when the original matrix is singular, while invertible 2D
  pointer coordinates still reach the mounted child.

- CompositedTransformFollower now delivers pointer input to nested
  transformed content even when that content leaves its layout box.

- FittedBox no longer takes pointer input outside its layout bounds,
  even when it paints there. Transformed content inside still receives
  events at its correct local coordinates.

- Intrinsic-size and accessibility wrappers preserve both text
  baselines without changing size. IgnoreBaseline still hides them.

- ListBody now reports dry dimensions and keeps both baseline policies,
  using the appropriate child order for live and dry layout.

- Baseline-aligned Table cells now use the table's configured text
  baseline rather than always aligning on the alphabetic baseline.

- Stack, IndexedStack, Wrap, and OverflowBar calculate alphabetic and
  ideographic text alignment separately after placing their children.

- Size-change notifications and animation wrappers no longer affect
  how their text child aligns to a baseline.

- Shader masks, fractional translations, annotations, and linked layer
  widgets no longer lose their child's intrinsic size or text baseline.

- Overflow boxes now report intrinsic dimensions separately from their
  actual layout. Fixed-size overflow boxes report their requested size,
  and fractional boxes account for both axis factors. Overflow placement
  preserves the child's separate alphabetic and ideographic baselines.

- Constraint, fit, and aspect-ratio wrappers keep both text baselines in
  layout coordinates instead of dropping one or substituting the other.

- Left and Right keys sent by an Android input method now reach the app's
  shortcuts before moving the caret or selection.

- Android keeps the keyboard connection when an app edit leaves the marked
  text unchanged, even if it moves. An app that replaces or clears active
  marked text now resets the keyboard, while a keyboard committing its own
  composition does not.

- Rounded scanline crossings at triangle tips no longer leave stray
  edge pixels; the default Flutter logo golden now matches on Vulkan.

- Long, shallow convex edges now preserve coverage across several
  pixel columns in wgpu.

- Fractional vertices on small and large convex paths now preserve
  their distinct Flutter edge coverage in wgpu.

- Straight RGBA8 capture now follows Flutter’s rounding of partially
  transparent pixels without changing the rendered colors.

- Clamped, constant-hue gradients on convex triangles now use analytic
  edge coverage without an extra gradient texture or fill mesh.

- Thin diagonal edges on convex paths now match Flutter’s coverage
  across regular scanlines in the retained wgpu fill path.

- Smooth, constant-hue linear gradients on paths now preserve Flutter’s
  ordered RGB rounding without changing alpha or solid fills.

- Embedded browser views now follow the rectangular window set by a
  parent custom `ClipRect` without changing the view’s layout size.

- Android ignores delayed keyboard edits and actions from a replaced text
  connection instead of applying them to the next field.
- Browser editors reject deferred typing and composition from a retired
  textarea after switching fields.

- Exact half-covered opaque path pixels now match Flutter’s byte rounding at
  mixed-color border joins without changing other path coverage.

- A labelled group with one editable field exposes its current value and
  editing actions to accessibility while preserving password masking.

- MergeSemantics forwards explicit keyboard focus and reveal requests,
  while keeping screen-reader focus notifications separate.

- `Text.rich` and raw `RichText` keep distinct widget identity. Swapping
  them replaces local inline child state but preserves global keys.

- Paragraph diagnostics show the current locale, overflow, and both
  logical and resolved alignment, even before the first layout.

- Swapping `SizedBox` and `ConstrainedBox` with equal constraints now
  resets local child state, while a global key still retains it.

- `Expanded` stays distinct from a tight `Flexible` for child lifetime
  and parent-data diagnostics. The inspector no longer makes Expanded's
  fixed fit editable.

- `Row` and `Column` keep their own widget identity. A generic `Flex`
  can still change direction without replacing its children.

- `Center` remains distinct from `Align` in the inspector and when
  reconciling local child state, while using the same render layout.

- Persistent header delegates no longer stretch short children or
  intercept taps outside them. Use `SizedBox::expand()` to fill the header.

- Persistent sliver headers build from their live shrink and overlap
  during layout. Standalone header viewports now keep their delegate,
  and unrelated re-layouts do not repeat it.

- A failing child builder in a direct SliverGrid, SliverFillViewport, or
  fixed, prototype, or varied-extent sliver list paints an error in its
  own slot without blocking later children.

- A slider inside MergeSemantics keeps its announced values and still
  responds to accessibility increase and decrease actions.

- SliverVisibility now resets local child state when switching between
  maintained size, offstage, and ticker-gated offstage. Showing or hiding
  within one mode still preserves state.

- Merged accessibility nodes now expose and dispatch their descendants’ expand
  and collapse actions, including after the callback changes.

- A LinearBorder now reserves a Container's logical start or end space
  on the same side it paints, including during a live RTL change.

- Thick LinearBorder edges no longer panic when the box is shorter than
  the combined top and bottom insets. Oversized inside StarBorder
  strokes also preserve Flutter's signed paint geometry without panicking. A star
  inside a thick outer border now retains its signed position as well.

- Shared source can construct an HtmlElementView on native targets.
  Mounting it reports a browser-only widget error without sending a
  platform view creation request.

- Replacing the controller of a mounted SingleChildScrollView keeps its
  scroll position instead of jumping to the new controller's initial offset.
  In-flight programmatic scrolls, accepted touch drags, in-range flings,
  and released edge rebounds survive compatible controller swaps.
  A fresh mount still uses its initial offset. The replacement's attach callback can read the measured position
  and move it without that jump being overwritten by layout.

- A failed mounted widget build shows its error without losing the parent
  or siblings, including when a custom error fallback also fails.

- Images default to Medium filtering, matching Flutter when downscaled.

- Declarative application windows can change their root widget type
  without replacing the window or its reactive builder.

- Intrinsic sizing no longer runs constraint-dependent LayoutBuilder
  callbacks with speculative constraints.

- IntrinsicWidth and IntrinsicHeight size Expanded Rows and Columns
  without sending an unbounded flex layout to the child.

- A StatefulBuilder can update its own state synchronously while building
  without scheduling a redundant rebuild.

- Debug layouts now report conflicting Positioned writers and incompatible
  Stack/Flex parents instead of silently ignoring their positioning data.

- Row and Column honor a changing Expanded flex returned by an ordinary
  stateful builder without replacing the child.

- Replacing a BoxDecoration clears omitted fill, border, and corner settings
  instead of drawing parts of the previous decoration.

- Changing a DecoratedBox's paint order or switching between rectangular and
  circular decoration preserves the child, its local state, and editor focus.

- SizedBox keeps its retained child slot when dimensions are omitted or
  changed. A childless box no longer allocates a transparent drawable.

- PageController reports an exact integral page after an animation settles
  at a fractional viewport width, without masking real fractional movement.

- On a supporting host, SensitiveContent no longer mounts or paints newly
  protected content before the required native policy is acknowledged.

- TreeSliver resolves duplicate content to the shallowest matching node
  and distinguishes unassigned depth from root depth in diagnostics.

- A sliver list prototype can share a local key with its first row.
  A measured prototype still has size but has no paint transform.

- Decoration images apply paint opacity before color filtering and
  inversion, preserve antialiased edges, and do not color pixels
  outside the draw.

- Opt-in debug padding draws the physical padding of reversed slivers
  without adding a border to normal painting.

- A zero-height ListView no longer leaks its pending PageStorage offset
  to a different view that later attaches to the same controller.

- A running programmatic ListView scroll continues through a controller
  swap when the viewport’s direction and physics stay the same.

- Retained widgets reconnect inherited visibility after moving from an
  unscoped location into an IndexedStack, even when initially visible.

- A newly mounted ListView starts at its configured initial offset instead
  of keeping the previous view’s pixels. Changing controllers on a retained
  ListView still preserves its live position.

- Trackpad pan/zoom listeners retain the start hit transform even when
  a later packet moves outside a region painted in perspective.

- Mouse enter, hover, and exit now report projective local coordinates
  without changing global pointer motion or cursor routing.

- Unfiltered repeated decoration images apply opacity to each draw,
  preventing over-dark seams where antialiased tile edges meet.

- Checked intrinsic queries explain why expanding and shrink-wrapping
  viewports cannot measure every lazy child.

- Retained annotation lookup now follows projective layer coordinates
  and applies projected clips without flattening them to affine bounds.

- Scroll accessibility preserves implicit scrolling but omits metrics
  and absolute scroll actions before the position exposes dimensions.

- Ticker takeover rejects an already active destination without
  stopping either run or stranding either original future.

- Open-ended lists report an infinite accessibility scroll extent until
  layout discovers their actual end, then advertise the finite range and
  matching actions.

- An explicitly clipped Container decoration mounts a ClipPath, while
  preserving WGPU's fast rectangle and rounded geometry. With no clip
  requested, it mounts no clip and emits no clip command.

- Disposing a ScrollController releases its position listeners across
  all clones without interrupting the mounted viewport or its scroll
  notifications.

- Duplicate GlobalKeys report both known parents in declaration order.
  Use GlobalKey::with_debug_label for a diagnostic label, and add
  a parents binding or a '..' field pattern when matching
  TreeError::DuplicateGlobalKey. Duplicate sibling keys also describe the
  incoming parent and include Stack layout settings. Patterns on
  TreeError::DuplicateKey can bind parent_description or use '..'.

- InheritedModel looks through nested providers for the requested aspect
  and updates retained dependents when a nearer provider gains support. Each
  dependent is evaluated with its complete aspect set, and an unconditional
  read stays unconditional until the dependent leaves the scope.

- High raw-image quality now uses cubic WGPU sampling instead of
  silently using the same linear sampling as Low. Medium now samples
  a retained mip chain when minifying, including when a parent transform
  causes the reduction. Non-minifying images do not allocate the chain.

- FadeInImage supports memory and bundled-asset placeholders with the
  shared network loader. Separate decoded cache sizes can use physical
  pixels or inherit the mounted device-pixel ratio.

- SnapshotWidget can freeze child paint into one retained WGPU image.
  SnapshotController controls live painting and recapture; the widget
  respects device-pixel ratio, autoresize, and platform-view policies. Custom
  SnapshotPainter delegates paint live or cached content and can request
  repaint without a new capture.

- A retained widget now runs its pending dependency callback after a
  move even when its build itself has no inherited dependency.

- Explicit views reject simultaneous mounts of the same retained controller,
  even when the widgets have different outer keys.

- Accessibility point dispatch in a sliver viewport now follows actual
  sliver paint order without reordering screen-reader traversal.

- Restore the DevTools build for the interactive SemanticsDebugger.

- A text paragraph uses 1× when neither MediaQuery nor a visible View
  supplies a device pixel ratio. A LookupBoundary hides the View but
  does not discard inherited MediaQuery data. Use `View::without_media_query`
  when embedding a raw view without its own MediaQuery.

- Selectable regions build both selection handles before their toolbar
  when the same release opens all three. A tap on an overlapping,
  interactive toolbar goes to its control rather than the handle beneath.

- A supported iOS editor now includes the Live Text action in its native
  system menu when its caret and text-input state allow it.

- An OverlayPortal layout builder can return Positioned directly. Its
  offsets and dimensions are resolved in the target overlay.

- An unconstrained InteractiveViewer anchors its child at the viewport’s
  top-left, so oversized content starts at the same visible origin as Flutter.

- Always- and never-scrollable policies keep an explicitly supplied
  clamping parent on platforms where the ambient policy bounces.

- The semantics debugger does not draw borders or labels for zero-area
  nodes, or paint when the entire debugger has zero area. Its gestures
  now drive accessibility actions without reaching excluded controls.
  Labels describe checked, disabled, and editable states, preserve
  right-to-left reading order, and omit duplicate tooltips only on Android.

- Tapping either end of a text selection invokes the editor's handle
  callback without moving the selection or opening its toolbar.

- A custom scroll animation that ends on an overscroll reports zero
  activity velocity on that final sample, without changing its trajectory
  or the velocity reported by an in-flight overscroll.

- An out-of-range scroll jump no longer rebounds toward an old edge
  after the list changes size. It stops if the new range already
  contains the resting position, or retargets the spring to the new edge.

- Mounted scroll animations report Start immediately rather than on the
  first animation tick. A jump closes the old driven activity before
  emitting the jump's own notifications. The touch that stops a pending
  drive before the first tick no longer taps the content underneath it.

- Sliver delegate wrappers no longer register a child's global key
  twice. The original widget keeps its global identity, and index
  callbacks receive the original key.

- A viewport-filling sliver retains keyed child state when a kept
  child moves outside the visible range after a static reorder.

- `PageView::custom` delivers the delegate's layout completion callback
  with the final retained page range, including for an empty view.

- Arbitrary `SliverGrid` layouts no longer pre-count unbounded
  child delegates, and keep the real tile geometry when the end resolves.

- `PageView::custom` discovers an uncounted delegate's end during
  layout and can stop at a missing child before a declared count.

- `GridView::custom` and regular `SliverGrid` child delegates stay
  lazy, honor an early missing tile, and retain keys across rows when
  the application provides an index lookup.

- `SliverFixedExtentList` accepts lazy nullable child delegates without
  pre-counting them or overriding the sliver's fixed item extent.

- `ListView::custom` defers child-delegate calls until layout, accepts
  an early missing child, and uses the delegate's keyed lookup on rebuild.

- An uncounted `SliverList` child delegate no longer exhausts its
  source during construction. Returning no child ends the list
  even if the delegate declared a larger count.

- An uncounted fixed- or variable-height `ListView` no longer reports a
  guessed finite maximum scroll offset before its builder reaches the end.

- Reordering a keyed `SliverList` no longer shows a sliver of the
  next row when a newly inserted predecessor has not been measured.

- A counted variable-height sliver samples laid-out rows before clamping
  a deep configured initial offset. Rebuilding the delegate no longer
  discards the learned estimate for the retained position.

- `ListView` preserves the mounted scroll offset when replacing the
  controller. Open-ended lists measure the first row before filling the
  initial cache near the start. For builders that always return an item,
  replacing the delegate rebuilds previously cached rows before evicting
  those outside the new cache.

- Rotated bilinear matrix image filters blend transparent samples at the
  capture boundary instead of leaving a hard, opaque line. Medium
  minification also preserves fractional coverage on odd-sized captures.

- Manual overlay entries cannot be inserted into two overlays or duplicated
  in one. Use `try_insert`, `try_insert_above`, or `try_insert_below` to
  handle an already-owned entry without panicking.

- `Table::from_rows` rejects explicitly empty rows, as Flutter does.
  Use an empty list, not a list of empty rows, to create an empty table.

- Ordinary widget hit boxes include the top and left edges but exclude
  the right and bottom edges. Zero-width or zero-height boxes cannot
  intercept a pointer.

- Replacing a mounted overlay portal's controller keeps its popup state and
  stacking order. A newer show queued on the replacement raises the popup
  without remounting it.

- Removing or replacing a restoration child scope preserves the parent's
  saved value if it has the same name as the child.

- A removed `Restorable<T>` stays unregistered when any clone is edited.
  Old clones cannot overwrite or remove a newly registered value.

- `WidgetsApp` maps unmodified Escape to the typed `DismissIntent` by
  default. An open tooltip still gets the first Escape without moving focus.

- A disabled `RawTooltip` no longer leaves a hidden controller active or
  shortens another tooltip's hover wait.

- Nested `RawTooltip` anchors show only the innermost tooltip for a mouse
  without suppressing ordinary mouse-region callbacks.

- `RawTooltip` keeps its popup visible until the last hovering mouse
  leaves. A second mouse entering while the popup is hidden restarts the
  hover wait instead of letting the first mouse's timer fire early.

- `OverlayPortalController` rejects a second mounted owner even across views.
  Removing its owner clears the old visibility without preventing a later
  detached show from opening a new portal.

- Single-axis drag detectors keep one gesture across multiple contacts
  instead of restarting, ending, or canceling on the wrong finger.

- Nested widget transforms route pointer hits to the mapped child instead
  of clipping them at an intermediate layout rectangle.

- `Transform::rotation` uses exact matrices at the standard quarter turns,
  avoiding tiny offsets at edges and centered pivots.

- `DecoratedBoxTransition` preserves foreground paint order for shapes and
  mixed decoration tweens without blocking child taps.

- `GridPaper` now paints the engineering grid above its child, with the
  configured spacing and distinct primary, medium, and fine lines.

- `Placeholder` fills bounded space and uses its fallback sizes only along
  unbounded axes. It can paint behind an optional interactive child,
  and preserves hairline and subpixel stroke widths.

- Scope lookup follows a focus boundary's explicitly assigned focus parent
  rather than returning a scope from its widget ancestry.

- Retained annotation lookups preserve a shared clip edge when a reflection
  makes it the included edge of both shapes.

- Border-side diagnostics honor the current Flutter-compatible precision.

- Due long-tap callbacks run by deadline and then contact registration order.

- Star borders morph from and to circle borders instead of switching abruptly.
  Stadium and rounded rectangle transitions use the staged circle path.

- Physical touch scrolling follows the inherited multi-touch strategy and
  keeps one scroll activity until the last contributing contact leaves.

- Disposing a pending long press now reports cancellation after its down event.

- Native text input anchors the IME at the logical selection start in either
  direction and uses the editor’s actual cursor size.

- Centered viewports respect both axis and growth direction in sliver
  padding. Reveal queries account for the edge of a pinned header.

- Hidden, unlinked followers no longer receive new taps. Moving a leader
  updates stationary hover and focus geometry for its linked followers.

- Scale gestures distinguish contacts from separate devices, preserve
  first-in-route drag competition when a finger joins, and report focal
  movement in the recognizer's local coordinates.

- Shaping and retained text caches now honor word spacing.

- Text and rich spans draw their background behind the measured glyph runs.
  Background paint takes precedence over plain background color.

- Text styles honor a solid foreground paint over plain color. Foreground paint
  tweens switch at the midpoint instead of blending the paint.

- One failing back gesture observer no longer stops the remaining observers.

- Semantics containers combine compatible hints and a single value. Conflicting
  values and explicit child nodes stay separate.

- Locale-only semantics are retained. Hints, tooltips and values preserve
  their reading direction even when the node has no label.

- A blocked accessibility subtree combines compatible labels without dropping
  explicit child nodes or their actions.

- Changing text direction during AnimatedAlign or AnimatedFractionallySizedBox
  repositions the child without restarting the animation.

- AnimationStyle blends sampled forward and reverse curves, including
  nested blends and linear fallback for an absent interior override.

- AnimationStyle interpolates forward and reverse durations in
  microseconds, while preserving an absent value at its endpoint.

- A train hop publishes the new status and value before calling
  onSwitchedTrain, regardless of observer registration order.

- Derived animation observers notify only when their own value or status
  changes. Repeated train notifications and equal ProxyAnimation swaps
  no longer duplicate observer callbacks.

- MouseRegion cursor and hit-policy updates replay paint in their shared
  region while preserving independent repaint boundaries and hover state.

- MergeSemantics advertises and dispatches activation through its first
  eligible descendant instead of dropping the action.

- Wrap keeps fractional children together when they fit within coordinate
  rounding, while still breaking the run at a genuine overflow.

- Table flex columns use their share of the width budget even when cells
  prefer more space. Tables without flex columns grow to a tight minimum
  width. Layout skips the preliminary cell measurement when width does
  not depend on the contents.

- A Table column-count change preserves cells within surviving rows
  instead of reusing state from a different or removed row.

- Table lays columns out right to left when requested by Directionality
  or an explicit setting, without remounting the cells.

- Scroll metrics distinguish exact edges from overscroll and report how
  much of the viewport still lies inside the content range.

- PageView preserves the selected page when its controller changes while
  collapsed, and applies the new centering origin to oversized pages when
  resized, whether or not snapping is enabled.

- PageController reports no page inside the view's first child build, until
  PageView has laid out its content. Later builds read the retained page.

- incular-widgets: text length enforcement follows the target platform
  unless explicitly overridden. Choose MaxLengthEnforcement::Enforced
  to keep strict truncation while composing on all platforms.

- incular-runtime: a surviving sibling no longer gains focus when an
  unkeyed focused child is removed. Programmatic focus wakes an idle runtime,
  and focus requests respect mounted scope permissions without changing the
  child's own setting.

- `incular-widgets`: merged accessibility labels retain the reading direction
  of individual phrases in mixed-language text.

- `incular-widgets`: IgnoreBaseline keeps its child’s size without letting
  its baseline push down adjacent children in a baseline-aligned row.

- `incular-widgets`: a Positioned child without any insets or explicit size
  contributes to Stack sizing instead of forcing the stack to fill its parent.

- `incular-widgets`: list-wheel selection callbacks follow scroll updates
  or completed activities instead of waiting for a layout pass.

- `incular-widgets`: replacing a controller on a mounted list wheel keeps
  its current item and offset instead of applying the new initial item.

- `incular-widgets`: a reused fixed-extent wheel controller starts a new
  position at its initial item using the new viewport’s actual item size.

- `incular-widgets`: ListWheelScrollView participates in the retained
  drag arena and uses its configured wheel physics on release.

- `incular-widgets`: MouseRegion opacity defaults and stationary hit-test
  changes now match Flutter; synthetic touch hover stays separate from
  contact movement.

- `incular-runtime`: touch input no longer changes the mouse cursor or
  hover position. Relayout refreshes every pointing device independently.

- `incular-widgets`: MouseRegion callbacks report local positions and
  deltas, and exits keep the previous hit transform after layout moves.

- `incular-runtime`: a retained build dependency now requests the next
  frame when it changes, even when nothing else needs drawing.

- `incular-animation`: canceling a transient callback no longer withdraws
  a frame that was already requested.

- `incular-runtime`: windows opened while the app is suspended no longer
  reenable animation ticks before the app resumes.

- `incular-runtime`: app lifecycle observers now receive supported
  intermediate states when a native event skips directly across them.

- `incular-runtime`: desktop app deactivation parks focus and restores it
  on resume only if the target is still mounted and nothing else took focus.

- `incular-runtime`: focus requests made before attachment now settle during
  the first layout that mounts their target, before competing autofocus.

- `incular-runtime`: replacing text programmatically repairs the selection
  immediately in a focused editor, but leaves it unset when unfocused.

- `incular-runtime`: desktop text fields select all on external focus by
  default without overwriting pointer, autofocus, or resume caret placement.

- `incular-gestures`: a focus request made before attachment stays
  pending without publishing a primary-focus grant.

- `incular-runtime`: a newly mounted autofocus control can take focus
  after the previously focused control is removed.

- `incular-gestures`: a late rejection can no longer revoke an already
  accepted arena member.

- `incular-gestures`: synthesized pointer samples no longer distort
  release velocity for retained drags.

- `incular-gestures`: synthesized scale moves update the focal point
  without creating release velocity.

- `incular-gestures`: release velocity estimation no longer allocates
  temporary buffers for its bounded history.

- `incular-rendering`: public path bounds enclose Bézier control points
  like Flutter; layout, paint damage and wgpu culling retain tight bounds.

- `incular-rendering`: rectangular paths now contain their exact edges
  and corners, including the right and bottom boundaries.

- `incular-widgets`: debug painting rejects unsupported non-uniform
  border geometry instead of silently drawing a square inside border.

- `incular-widgets`: omitted directional border sides no longer paint
  a default line. Physical and directional border dimensions count only
  the inset portion of each stroke.

- `incular-widgets`: mounted shortcut registrars apply Num Lock policies
  using the runtime hardware keyboard state.

- `incular-widgets`: character shortcuts now distinguish the case of
  the produced character, as Flutter does.

- `incular-widgets`: callback shortcuts preserve single-activator Num Lock
  policies and run every distinct binding that matches.

- `incular-runtime`: irregular keyboard transitions still update and reach
  handlers; per-window opt-in diagnostics show the event and before/after state.

- `incular-text`: malformed IME replacement ranges no longer silently
  clamp into a different edit. Checked APIs expose the rejection.

- `incular-mobile`: invalidate the system bar style delivery cache when
  the host surface detaches or is replaced, so equal styles can be resent.

- `incular-core`: a failing dependency observer no longer prevents other
  live observers from being notified. Callers can collect the original
  panic payloads instead of resuming the first failure after delivery.

- `incular-animation`: ticker callbacks run in scheduling order with
  other frame callbacks. Unmuting during dispatch waits for the next
  frame, and a ticker started muted begins elapsed time with its first tick.

- `incular-widgets`: a childless Container with only one fixed dimension
  fills the other bounded axis. Alignment is ignored for childless
  Containers unless their explicit constraints are tight.

- `incular-widgets`: containers accept taps on background or foreground
  decoration geometry without implicitly clipping the child. Layout-only
  containers remain non-interactive.

- `incular-widgets`: interpolating a `BoxDecoration` with itself retains
  its blend mode. Its validity check now requires a color or a gradient
  for background blending; a decoration image alone does not qualify.

- `incular-widgets`: `Container` paints ordinary decorations supplied by
  its typed builder. With an explicit `BoxDecoration`, an opt-in clip
  follows the decoration's shape and leaves shadows and outside strokes
  unclipped.
- **Breaking (`widgets`):** `Container::decoration` no longer copies
  decoration properties into `color`, `background`, `border`, or
  `radius`. Inspect the `decoration` field for those properties instead.

- `incular-gestures`: long-press callbacks run in Flutter order: start,
  long press, end, then up.
- `incular-mobile`: Android and iOS gesture timing uses native touch timestamps.
  Batched Android samples keep their original spacing for fling velocity.
- `incular-widgets`: the Android overscroll indicator is now selected from the ambient `ScrollBehavior` and the Material theme (the stretch under Material 3, the glow otherwise) as Flutter does, and scroll views (`ListView`, `SingleChildScrollView` and other viewports) now paint it: dragging past an edge on Android stretches the content under Material 3 or draws the glow, which recedes on release.
- `incular-runtime`: a touch or stylus drag on a text field follows Flutter's gesture rules. iOS never extends the selection with a touch drag, and Android extends it only from a field that already had focus when the press went down. Mouse drags are unchanged.
- `incular-material`: the touch text selection toolbar has its Flutter surface again. Without an ambient `Theme` it fell back to a transparent card with black labels; it now uses the light default (white, or `#424242` on dark, as Flutter). The corner radius is the 22-pixel pill of Flutter, the content padding above the anchor matches `TextSelectionToolbar.build`, and the end button padding is 14.5 as in Flutter.
- `incular-runtime`: a touch or stylus double tap on a text field shows the selection toolbar for the selected word. A mouse double click still does not show it, as Flutter `shouldShowSelectionToolbar`.
- `incular-runtime`: changing a text field's text, by typed text or by an IME edit, hides its open selection toolbar. A selection-only change keeps it open, as Flutter `updateEditingValue`.
- `incular-runtime`: on Android and iOS a finger tap on another text field moves focus to it. Only a
  tap outside every text field keeps the focused field focused, as Flutter's `onTapOutside` does.
- `incular-android`: changing a focused field's configuration, such as a password field's visibility toggle, no longer reopens a keyboard the user dismissed. Focusing a field still shows it.
- `incular-android`: after Rust pushes a selection or text change, the next input method edit that lands on the same state is reported again instead of being dropped as a duplicate.
- `incular-android`: hardware keys without a physical-key mapping, and numpad digits and operators, type their characters as Flutter does.
- `incular-material`: `Scaffold` and `AppBar` apply the safe insets like Flutter. The app bar
  pads its toolbar by the status-bar inset and its background covers it; the body drops the
  top inset under an app bar and the bottom inset when a navigation bar is present; the FAB
  sits 16 pixels above the bottom region and the bottom inset. `NavigationBar`,
  `BottomNavigationBar` and `BottomAppBar` add the bottom inset to their height. Slivers
  do not change yet: their extents need a `BuildContext` that `Sliver::build` lacks.
- `incular-material`: `Material` tints its surface with Flutter's Material 3 elevation opacity table
  (none at elevation 0, 5 % at 1 up to 14 % at 12). A transparent `surface_tint_color` no
  longer greys the surface, so the app bar matches the status bar behind it.
- `incular-android`: safe insets that arrive before the surface reports its density are
  rescaled when the density arrives, instead of staying in physical pixels.
- `incular-widgets`: `Text` and editable text follow the system text scale by
  default (Flutter's `MediaQuery.textScalerOf`); pass `text_scaler` to opt out.
- `incular-android`: the back button pops `Navigator` routes and `WidgetsApp`
  and `Router` stacks instead of closing the app, and the predictive back
  gesture follows the top route. `incular-widgets`: `RootBackButtonDispatcher`
  registers with the back gesture observers when its first callback is added.
- `incular-android`: the app is no longer active from `onStart`, before the
  activity resumes. It becomes active in `onResume` only, as in Flutter.
- `incular-android`: the app reports dark mode, font scale, bold text,
  reduced motion and locales, as Flutter does, and updates them when the
  configuration changes (`onConfigurationChanged`) or the activity resumes.
  `incular-mobile`: `MediaQuery`-style `safe_insets` now subtract the soft
  keyboard from the persistent padding (`max(0, view_padding - view_insets)`)
  instead of adding it, so a shown keyboard reduces the safe bottom edge.
- `incular-widgets`: touch-drag scrolling now matches Flutter's gesture arena
  in two cases that left pages unscrollable on phones:
  - A `GestureDetector` above a scroll view (an app-wide tap or keyboard
    listener, say) no longer hides it. The scroll views that join a touch
    are now found from the hit widget, not from the innermost gesture
    detector.
  - A drag that starts on a scroll view nested inside one on the other axis
    (a horizontal poster row in a vertical page) scrolls whichever view
    matches the drag's direction. Before, only the innermost view could
    take the drag.
- `incular-wgpu`: debug builds no longer crash at startup in the Android
  emulator with host-GPU rendering. wgpu's debug object labels
  (`vkSetDebugUtilsObjectNameEXT`) segfault in the emulator's gfxstream
  Vulkan driver, so Android instances leave `InstanceFlags::DEBUG` off.
- `incular-android`: the app owns `tracing` again. The shell installed a
  global subscriber before the app's `main` ran, so an app's own
  `tracing_subscriber` setup failed with "a global default trace dispatcher
  has already been set". Like iOS, the shell now installs its logcat
  subscriber only as a fallback, after `main` returns.
- `incular-cli`: Android builds of apps whose dependencies compile C with
  CMake (opus, aws-lc, …) work on Windows. The tool exports the NDK it found
  as `ANDROID_NDK_HOME`/`ANDROID_NDK_ROOT`, sets `ANDROID_PLATFORM` to the
  minimum API level, and uses the SDK's newest CMake package with its Ninja
  instead of the Visual Studio generator. Variables you set still win.
- `incular-cli`: apps that enable Incular's `mobile` feature through a
  non-default feature of their own (`mobile = ["incular/mobile"]` beside a
  default `desktop`) no longer fail with "incular-android is not in the
  dependency graph".
- `incular-widgets`: choosing an item in a text field's context menu no
  longer unfocuses the field first. The menu counts as part of the field
  (`TextFieldTapRegion`), so after Paste the caret and keyboard stay.
- `incular-widgets`: a single-line field brings its caret back into view
  when the field narrows, as Flutter's `didChangeMetrics` does when the
  keyboard resizes the view. Before, text typed into a field that a sibling
  then squeezed stayed scrolled to the old width, with its end hidden.
  Scrolling also keeps the caret out of the right content padding, and the
  glyphs are clipped to the area inside the padding.

## 0.1.5 — 2026-11-22

This release adds Android and iOS app hosting, the mobile CLI, and Direct3D 11
rendering on Windows. It requires Rust 1.99.

### Added

- `incular-host`, the shell-independent host core. `HostSurface` owns one
  window's renderer, layout metrics and presentation retry pacing, and
  `HostSurface::present` settles presentation, render metrics and simulation
  captures with the runtime. The Winit shell and the Android and iOS
  embedder present through it.
- Android and iOS run Incular apps (mobile phase 1, see
  [system-design/MOBILE.md](system-design/MOBILE.md)). Apps keep their
  `fn main() { incular::run(app) }`; build with the facade's new `mobile`
  feature (`--no-default-features --features mobile,controls,material`).
  - `incular-mobile`: `MobileEngine`, the FFI-free engine both shells drive.
    It binds the application's first window to the native view, presents
    through `incular-host`, and forwards touches, insets and lifecycle.
  - `incular-android`: a Kotlin `IncularActivity` over a `SurfaceView`, JNI
    entry points registered from `JNI_OnLoad`, `AChoreographer` frames and
    logcat logging. Requires Android 8.0 (API 26). Application data, such
    as `RestorationConfig::file_backed` snapshots, lives under the app's
    `Context.getFilesDir()`.
  - `incular_platform::set_application_data_root` lets an embedder choose
    where `application_data_local_directory` places application data.
  - `incular-ios`: Rust-defined UIKit app and scene delegates and a
    `CAMetalLayer`-backed view driven by `CADisplayLink`. Requires iOS 16.
  - `incular` CLI (`tools/incular-cli`): `incular build|run android|ios
    --example <name>` builds APKs and simulator bundles, installs them, and
    saves screenshots and logs. Install it with
    `cargo install incular-cli --version 0.1.5`.
- The `incular::motion` API adds state-driven animations, enter and exit
  transitions, layout animations, typed drag and drop with keyboard
  reordering, shared elements, and scoped view transitions.
- Accessibility projections now publish all semantic roots, including under
  layout-only widgets with multiple semantic children.
- CI is two workflows. `Build` builds, lints and documents every platform:
  desktop on stable and the MSRV, wasm32, Android APKs and iOS bundles.
  `Screenshots` runs every example on Linux (Xvfb), Windows and macOS, in
  headless Chrome (WebGL2), on an Android emulator and on an iOS simulator,
  and uploads a screenshot and log per example as one artifact per platform (`scripts/screenshots.py`, `scripts/web-smoke.py`).
- `incular_core::IdGenerator`, a `static`-friendly counter that hands out
  unique `u64` identities (`next`, `try_next`). The framework's own identity
  counters now use it instead of about 25 hand-written `AtomicU64` copies.
- Fallible forms for public panic contracts, each paired with the panicking
  form (which now documents `# Panics`): `CatmullRomSpline::try_new` and
  `try_with_handles` (`CatmullRomSplineError`), `try_set_time_dilation`
  (`InvalidTimeDilation`), `ForcePressGestureRecognizer::maybe_pressures`,
  `Canvas::try_restore` and `try_finish` (`UnbalancedCanvas`),
  `Memo::try_get`, `try_get_untracked`, `try_with` and `try_with_untracked`
  (`MemoCycleError`), `Size::maybe_new`, and
  `reactivity::try_assert_mutation_allowed` (`ReactiveMutationError`).
  `Rect::intersection` no longer panics on infinite rects.
- Fallible forms for `incular-widgets` and `incular-material` panic
  contracts, each paired with the panicking form (which now documents
  `# Panics`): `DraggableSheetExtent::try_new` and
  `DraggableScrollableSheet::try_extents` (`DraggableExtentError`);
  `TwoDimensionalViewport::try_new`, `try_set_axis_directions` and
  `try_set_cache_extent`, and `TwoDimensionalScrollable::try_set_axis_directions`
  (`TwoDimensionalConfigError`); `WheelProjection::try_new`,
  `ListWheelViewport::try_new`, `try_set_magnifier`,
  `try_set_over_under_center_opacity`, `try_set_rendering_policy` and
  `FixedExtentScrollController::try_with_item_extent` (`WheelConfigError`);
  `MultiChildLayoutContext::try_layout_child` and `try_position_child`
  (`MissingLayoutChild`); `FlowPaintingContext::try_paint_child`
  (`FlowPaintError`); `RectDragBoundary::try_nearest_position_within_boundary`;
  `RawMagnifier::try_magnification_scale` (`MagnifierScaleError`);
  `StarBorder::try_points`, `try_inner_radius_ratio`, `try_point_rounding`,
  `try_valley_rounding` and `try_squash` (`StarBorderError`);
  `SliverVisibility::try_build` and `try_create_render_sliver`
  (`SliverVisibilityFlagError`); and `StateProperty::maybe_resolve`.

### Changed

- **Breaking (`incular-desktop`):** `PresentationRetry` moved to `incular-host`.
  Import it as `incular_host::PresentationRetry`.
- **Breaking (`incular`):** The default desktop renderer uses Direct3D 11 on Windows,
  Metal on macOS and Vulkan on Linux. The Windows renderer submits the same
  display lists through the system D3D11 driver and DirectComposition. Enable
  `dx12` to select the previous Windows renderer. To restore all previous fallbacks, add
  `features = ["dx12", "metal", "vulkan", "gl"]` to the Incular dependency.
  The `incular::linux` re-export is now Linux-only. Gate platform imports with
  `#[cfg(target_os = "linux")]`.
- **Breaking (`incular-text`):** Windows builds now use the system ICU word
  and line dictionaries. Enable `bundled-dictionaries` for deployment before
  Windows 10 version 1903 or to use the same dictionary version across systems.
  Native builds with bundled data share the layout dictionaries for editing.
  Word selection can change with the dictionary version.

- **Breaking (all crates):** the minimum supported Rust version is now 1.99
  (was 1.89). Update your toolchain with `rustup update stable`.

- **Breaking (`incular-rendering`):** `mask_transform` in
  `PaintCommand::PushShaderMask` and `LayerKind::ShaderMask`, and `stage` in
  `PaintCommand::PushMatrixFilter`, are now `Arc<Transform>`. This shrinks
  every paint command from 160 to 128 bytes, and an unchanged effect reuses
  its transform when the scene is flattened again. Code that builds these
  variants directly passes `transform.into()`; code that reads them
  dereferences (`*mask_transform`).

- **Breaking (`incular-rendering`):** the `image_filter` field of
  `PaintCommand::PushBackdropFilter` and `LayerKind::BackdropFilter` is now
  `Option<Arc<ImageFilter>>`, which shrinks every paint command and layer
  slot. Code that builds these variants directly writes
  `Some(filter.into())`; code that reads the field uses `as_deref()`.
  `LayerTree::update_backdrop_image_filter` still takes an `ImageFilter`.

- **Breaking (`incular-assets`):** `CachingAssetBundle::load_structured_data`
  no longer panics when the key is cached as another type; it returns the new
  `AssetError::TypeMismatch { key }`. `AssetError` is now `#[non_exhaustive]`,
  so `match`es on it from other crates need a wildcard arm.

- `RenderKind` changes below are in `incular_widgets::internal`, which is not
  public API; they are listed for code that builds render kinds directly.

- `RenderKind::Text` and `RenderKind::SelectableText` accept a shared style.
  Pass `Arc::new(style)` when constructing either variant directly.

- Direct constructors of `RenderKind::BackdropFilter` can pass
  `Some(filter.into())` to its shared `image_filter` field.

- **Breaking (`incular-controls`):** `ButtonStyle::mouse_cursor`, the Material
  `ButtonStyle`, `MenuStyle`, `MenuButtonStyle` and icon-button theme
  `mouse_cursor` fields and setters now take a typed `MouseCursor` instead of
  a string, and `incular_controls::styles::mouse_cursor_from_name` is removed.
  An unknown cursor name used to panic at build time; it is now a compile
  error. Migrate `.mouse_cursor("grab")` to `.mouse_cursor(MouseCursor::Grab)`
  (`"pointer"`/`"click"` is `MouseCursor::Click`, `"default"`/`"basic"` is
  `MouseCursor::Basic`, `"forbidden"`/`"not-allowed"` is
  `MouseCursor::NotAllowed`, `"ew-resize"` is `MouseCursor::ResizeHorizontal`,
  and so on).

### Fixed

- `incular run ios` retries the simulator launch when FrontBoard has yet
  to register a freshly installed app.
- macOS window-state observation now leaves undecorated and fixed-size
  windows' native styles intact. For these windows the observed maximized
  state is unavailable.
- macOS apps run from a bare executable (such as `cargo run --example`)
  no longer abort at startup: UserNotifications raises an Objective-C
  exception outside an app bundle, so notifications now report
  `Unsupported` there instead of touching the notification center.
- macOS apps no longer panic in winit (`tried to get a delegate that was
  not the one Winit has registered`) on the first event. Open-file,
  open-URL and reopen handling now extends winit's application delegate
  instead of replacing it.
- Browsers that expose WebGPU without an adapter (blocklisted or GPU-less
  machines) now render with WebGL2 when both backends are enabled.
  `incular-wgpu` checks browser adapter availability before creating the
  surface so the canvas is still available for WebGL2.
- `incular-wgpu` clamps the requested device limits to what the adapter
  supports, so renderer startup no longer fails on adapters just below WGPU's
  defaults (the iOS simulator allows 15 inter-stage shader variables, not 16).
- Scroll layout and tree reconciliation no longer call `std::time::Instant::now`
  from a leftover timing probe, which panicked on `wasm32` and added a timer to
  every frame. The probe module and its `scroll_probe` bench are removed.
- App back dispatch, route-provider subscription, `DraggableScrollableSheet`
  inner scrolling and `TreeSliver` row building no longer hold a `RefCell`
  borrow while application callbacks run, which could panic with
  `BorrowMutError` when a callback called back into the same object. A
  `TreeSliverController` mutation made from inside a row builder is now
  ignored.
- Panics on out-of-range application input now saturate or clamp instead:
  `SplitView` and fling limits with a minimum above the maximum,
  `motion::secs` and `Transition::scaled` with durations too large for a
  `Duration`, a `TapAndDragGestureRecognizer` throttle frequency that
  overflows the deadline, `INCULAR_MEMORY_LOG` set to a huge value, and a
  Material `Date` with `month` outside 1 to 12 when formatted.
- `AtlasEntry::allocation_rect` no longer underflows for zero-area glyph
  entries (spaces).

- `incular-rendering`: `gaussian_kernel_weights` no longer allocates billions
  of weights or overflows `i32` (a debug-build panic) for a very large finite
  blur sigma. Sigma is now clamped to 512 physical pixels, the largest the GPU
  renderer can distinguish (1/16 downsample x 32-pixel kernel radius cap);
  results for smaller sigmas are unchanged.

- Opening a restorable window whose `WindowOptions` have a minimum size larger
  than the maximum now returns `WindowOptionsError::MinimumExceedsMaximum`
  instead of panicking when a saved window state matches. Options are
  validated before restored state is applied.

### Performance

- Retained UI updates skip unchanged subtrees, index callback and semantics
  lookups, skip idle tickers, and reclaim completed route scopes.
- Native RGB8 and RGBA8 image decoding writes directly into the shared
  pixel buffer. Text layout keeps short-line cluster data inline and streams
  cluster offsets for prefix matching.

## 0.1.4 — 2026-11-16

### Added

- Memory breakdowns in DevTools: the Memory view shows process totals (private
  and resident bytes, Rust heap, GPU memory in use and reserved) and what
  holds the memory by owner: GPU allocations by resource label, renderer
  caches, the largest retained layer textures and CPU-side owners. The A/B
  comparison lists the owners that changed most.
- `INCULAR_MEMORY_LOG=<seconds>` writes the same breakdown to stderr from a
  target built with the `devtools` feature.
- `incular::core::memory::CountingAllocator`, an opt-in global allocator that
  lets memory snapshots report the live Rust heap, and
  `incular_image::live_image_stats` for decoded pixels alive on the heap.
- `GpuResourceSummary::backdrop_filters_rendered` and
  `backdrop_filters_reused`.

### Changed

- Backdrop filters keep their result while nothing they read changes, so a
  repaint elsewhere in the window no longer captures and blurs the backdrop
  again or splits the frame into extra render passes.
- Rectangles without corner radii draw through a lighter pipeline, and solid
  fills that are fully transparent are not drawn.
- An opacity layer over a single image fades the image directly instead of
  rendering it into a layer texture.
- The renderer holds less GPU memory: recycled render targets are reused by
  size and released by age and budget, retained layer textures expire after
  30 unused frames, GPU memory blocks are a fixed 4 MiB, a frame with backdrop
  filters composes in its presentation target, and an idle window releases
  the targets only the next frame would use.
- DevTools protocol: `ResponsePayload::MemorySnapshot` boxes its snapshot,
  and `MemorySnapshot` gains `process` and `buckets` (both optional on the
  wire; the protocol version is unchanged).
- Native text layout enables dictionary and model line breaking for Chinese,
  Japanese, Thai, Lao, Khmer and Burmese.

## 0.1.3 — 2026-11-15

This release corrects widget and animation behavior against Flutter 3.41.7,
adds image-loading and host-integration APIs, and reduces retained rendering
and semantics work. The [parity summary](audits/flutter-parity/SUMMARY.md)
records the coverage and remaining behavioral differences.

### Added

- Image streams and completers, plus provider-backed images through
  `Image::provider`, with frame, loading and error builders, gapless playback
  and color blending. `FadeInImage` also accepts providers, error builders
  and per-image colors.
- `ScrollAwareImageProvider` and deferred image loading based on the nearest
  scrollable's velocity, with resolution resumed on later frames as it slows.
- Viewport `center` and `anchor`, including slivers growing before the center
  and negative minimum scroll offsets. Clamping, ballistics, range changes
  and scrollbars honor the minimum; `ShrinkWrappingViewport` accepts a
  controller, axis and reverse direction.
- Child back-button dispatchers with explicit priority for nested routers,
  and `PageTransition` / `TransitionDelegate` decisions for declarative page
  updates. The default delegate animates the new top page and the removed
  route above it.
- `DeviceGestureSettings` for platform-provided touch and pan slops, inherited
  from the nearest `MediaQuery` by widget gesture recognizers.
- `CustomPainter::semantics_builder` and `CustomPainterSemantics` regions,
  ordered around the painted child and rebuilt when its size changes.
- `NetworkAssetBundle`, asynchronous asset loading and an injected
  `AssetFetcher` transport, including relative URL resolution and HTTP status
  errors. Applications supply the network client.
- Spell-check services, suggestion spans and `SpellCheckConfiguration` for
  editable text, with stale-result reconciliation and configurable
  misspelled-word styling. A native checker requires a service implementation;
  the default service returns no results.
- Host-reported predictive back gestures that drive the current route's
  animation, commit a pop or animate back on cancellation.
- Platform-view identities, controllers, surfaces, pointer forwarding and
  per-window placement/command reports. Displaying and compositing native
  views requires host integration; current desktop services discard these
  placement commands.
- Platform undo/redo events routed to the focused text field's history, and
  per-window undo-state commands for host adapters. Native undo-manager
  integration requires the host to handle those commands.
- `AnimatedSize::reverse_duration`, forwarded to its size controller.
  Following Flutter's animated-size behavior, size changes still run forward
  and use the forward duration.
- `GpuCounters` adds `backdrop_capture_texels`, `blur_output_texels` and
  `effect_pass_submissions`.

### Changed

- Text input formatters and `on_changed` callbacks apply to user edits.
  Programmatic controller updates preserve the supplied text without running
  user-edit transforms or callbacks.
- Floating headers snap at scroll end by default; `.snap(false)` opts out.

### Fixed

- Animation graph notifications and direction latching, ticker-mode
  inheritance, implicit animation geometry and transition timing. Gravity
  simulations with negative acceleration now complete by absolute distance.
- Gesture-arena resolution, drag slop and local coordinates, drag feedback,
  and reorderable-list long-press, gap, proxy and drop-animation behavior.
- Directional keyboard focus traversal and page/line scrolling of focused
  views, while text fields retain their editing key behavior.
- Intrinsic and constrained layout, table sizing and alignment, odd-turn
  `RotatedBox` dimensions, consumed `SafeArea` insets, clipping and shape-border
  painting behavior.
- Rich-text run styles and embedded spans, editable-text geometry and
  selection, long-press selection and selectable plain text in selection
  areas. Forms save field state and callbacks even when a field is invalid.
- Scroll-jump activity notifications, floating-header timing, varied-extent
  sliver sizing, kept-alive children, shrinking `SliverFillRemaining` content
  and draggable-sheet handoff to its inner list.
- Hero flights on route pops and overlay portals escaping ancestor clips.
- Merged and label-only semantics, the default enabled state and semantic
  actions exposed by gesture detectors. Android/iOS adjustment projections
  immediately show the increased/decreased value after an accepted action.

### Performance

- **Backdrop blurs cost about what their clip shows.** A `BackdropFilter`
  blur produces only the pixels its parent clip can show and copies only
  those plus the kernel's reach from the target, as Impeller's coverage hint
  does; without a clip it still covers the whole target. Stages sharing a
  `BackdropGroup` share one capture covering all of them.
- **Gaussian blurs downsample as Impeller does.** Every blur (backdrops,
  `ImageFiltered`, box shadows) runs at the power-of-two scale that brings its
  physical sigma near 4 (at most 1/16), with a box-filtered downsample and a
  bilinear upsample. The blur shader loops only to the kernel radius and
  merges adjacent taps into one bilinear fetch, and each blur is one queue
  submission. The pixel harness stays within its previous error against
  Flutter at 1, 1.25, 1.5 and 2x, and the clipped backdrop scene gets closer.
- Retained instance staging and batched GPU uploads, fewer redundant scissor
  and stencil changes, cached rectangle/oval paths and faster resource-map
  lookups. Lifted popup scenes avoid unnecessary flattening.
- Incremental semantics invalidation follows geometry changes, including
  moving sliver children, with less shared-metadata copying. Text-field input
  paths avoid copying text when only editing state is needed.

## 0.1.2 — 2026-11-12

This release rebuilds animation on Flutter's scheduler and controller model,
adds route and Material page transitions and button ink, and brings layout,
hit testing, popups and rasterization closer to Flutter 3.41.7. It also
fixes the problems found while building an application on 0.1.1: tooltips
painted under later widgets, clicks swallowed by transparent layers and
outer gesture detectors, panics on infinite constraints and on signal writes
during a build, and off-centre button labels.

### Upgrading from 0.1.1

- **Proxy widgets pass their constraints through, as in Flutter.**
  `DecoratedBox` (and `Container` with a colour or decoration), `Transform`,
  `FractionalTranslation`, `Opacity`, `BackdropFilter` and the other effects,
  `GestureDetector`, `Visibility`, selection and semantics wrappers and
  `RawScrollbar` used to loosen their child's constraints. Under a tight
  parent the child is now sized tightly too. Layouts that relied on a child
  keeping its natural size inside a tightly sized wrapper change; place the
  child with `Align` (or `Center`) to keep it at its own size.
- **Empty layouts no longer take hits.** A childless sized `SizedBox` or
  `Container`, and an empty `Column`, `Row`, `Stack` or `IndexedStack`, pass
  pointer events to what is below them, as Flutter's render boxes whose
  `hitTestSelf` is false do. To make an empty area catch taps, give its
  `GestureDetector` `HitTestBehavior::Opaque` or give the area a colour.
- **A button inside a `GestureDetector` wins the tap.** The outer detector's
  `on_tap`, `on_tap_down`, `on_tap_up` and `on_tap_cancel` no longer fire for
  taps on an enabled button below it, as Flutter's `InkWell` wins the tap
  arena. The outer detector's drag, long-press and scale callbacks still
  compete, and a drag that wins cancels the button press.
- **A signal written during a build no longer panics.** The write is reported
  once per widget on stderr and through `tracing`, the value changes at once,
  and the widgets that depend on it rebuild in the next frame. Builders should
  still not write state; move the write to an event callback, `Effect`,
  `Action` or `scheduler::add_post_frame_callback`.
- `AnimationController` follows Flutter's runs. An interpolation ends on the
  first frame strictly past its duration; `animate_to` and `animate_back` set
  the direction as Flutter's do; `repeat` starts from the current value; and
  `fling` uses a critically damped spring.
- `PageTransitionsTheme` gains a `builders` field, so struct literals need
  `..PageTransitionsTheme::default()`.
- `SimulationError` gains `AppPanicked`; exhaustive matches need an arm for it.

### Added

#### Animation

- A Flutter-style frame scheduler (`incular_animation::scheduler`): `Ticker`,
  frame, post-frame and persistent callbacks, and the current frame time.
  Tickers started during a frame use that frame's time, and the runtime ticks
  animations before the build, so an animation started or read in a build
  loses no time.
- `AnimationController` rebuilt on Flutter's semantics: `animate_to` and
  `animate_back`, `repeat(count, reverse)`, `fling`, `toggle`, reverse
  duration, velocity (a central difference, as in Flutter), status listeners,
  and vsync controllers that tick themselves. Every run returns a
  `TickerFuture` that completes when the run ends and is cancelled when it is
  stopped or replaced; `or_cancel` reports either outcome.
- The remaining Flutter curves (`decelerate`, the elastic curves, `Interval`,
  `Threshold`, `SawTooth`, `Split`, `ThreePointCubic`, ...), `Curve::flipped`,
  and `Curve2D`, `CatmullRomSpline` and `CatmullRomCurve`, whose samples match
  Flutter's to 1e-8.
- The animation graph: `CurvedAnimation` with its direction latch, `Reverse`,
  compound, proxy and train-hopping animations, `AlwaysStopped`, curve,
  constant, step, reverse and chained tweens, and `AnimationStyle`.
  `incular-widgets` re-exports these types.
- `AnimatedBuilder`, `ListenableBuilder` and `Listenable`; fade, scale,
  rotation and slide transitions driven by an animation on the compositor
  alone; `AlignTransition`, `SizeTransition`, `PositionedTransition`,
  `RelativePositionedTransition`, `MatrixTransition` and `RelativeRect`.
- `TickerMode` publishes an inherited scope; `TickerMode::of` reads it, and
  implicit animations under a disabled mode are muted.
- `ScrollController::animate_to` runs a curved scroll in the widget tree; a
  zero duration jumps, and reduced motion jumps.

#### Navigation and Material

- Route push and pop animations: `RouteTransition::Animated` carries a
  route's controller, secondary animation and transition builder.
  `RouteOutlet` runs pushed routes forward, keeps popped and replaced routes
  on top while they reverse, and hides the routes below only once a page's
  animation completes.
- Material page transitions: `PageTransitionsBuilder` (zoom, fade-forwards,
  fade-upwards and Cupertino) with Flutter's per-platform defaults, through
  `PageTransitionsTheme` and `ThemeData::page_route_transition`.
- Buttons show Flutter's `InkRipple` or `InkSplash` press feedback, chosen by
  the style's splash factory (sparkle falls back to the ripple), for pointer
  presses and keyboard activation.

#### Layout, input and tooling

- `Constraints::at_most(max_width, max_height)` and `with_min_width`,
  `with_max_width`, `with_min_height` and `with_max_height` build constraints
  with unbounded maximums ("at most this wide, any height"), which a `Size`
  cannot hold.
- `PointerSignalResolver` lets a listener claim a wheel event away from the
  scroll views below it, as in Flutter.
- `Simulation` reports a panic on the application's UI thread: the waiting
  call and every later one return `SimulationError::AppPanicked` with the
  panic message and location.
- `Transform::coefficients`, the inverse of `Transform::from_coefficients`.
- DevTools has a reworked workbench: a grouped sidebar with error badges, a
  Ctrl+K command palette, Overview insights, console level counts and repeat
  grouping, a network waterfall with request details, and memory snapshot
  history. Streamed frames redraw only the views that changed.
- The repository's `harness/` folder holds the Flutter parity harnesses: a
  frame-by-frame comparison of geometry, transforms, opacity, colour and
  sampled values against the same scenario in Flutter, and the pixel
  comparison, moved from the `incular-desktop` tests. Both are opt-in and
  the `incular-parity-harness` package is not published.

### Changed

- The WGPU renderer rasterizes like Skia: glyphs are hinted with the TrueType
  interpreter, oversampled and preblended with Skia's mask gamma; rectangles,
  rounded rectangles and borders get Skia's analytic edge coverage; and blurs
  up to sigma 32 device pixels run at full resolution.
- Button state overlays fade as `InkWell`'s highlight does (50 ms, 200 ms when
  pressed), and elevation and shadow animate over
  `ButtonStyle::animation_duration`.
- `AppBar` puts its toolbar and `bottom` slot in one `Material`, as Flutter's
  does, so the bottom slot gets the bar's background, elevation and hit
  surface.
- `Container` sizes as Flutter's does: its `width` and `height` are clamped
  into its `constraints`, and an infinite `width` or `height` fills the
  parent's maximum.
- The modal barrier fades through an animated widget, and `Stack` lays out the
  unconfigured axes of positioned children with unbounded constraints
  (Flutter's `layoutPositionedChild`).

### Fixed

- Tooltips, menus and other `OverlayPortal` popups shown inside the window
  painted in tree order, so the widgets after their anchor covered them. They
  now paint above everything else, as entries of Flutter's `Overlay` do, and
  an ancestor's clip no longer cuts them off.
- Showing or hiding an `OverlayPortal` remounted its anchor, losing the
  anchor's state.
- A `Button` with a `height`, a `minimum_size` or a tight parent drew its label
  at the top-left of its content box instead of centring it.
- A `Text` or other shrink-wrapping child under a tightly sized
  `GestureDetector` or decoration only took taps on its own natural bounds.
- A transparent layer above a click-away barrier swallowed clicks outside its
  content, and a full-size `Align` or `Padding` swallowed taps meant for the
  widgets behind it.
- `Container::width(f32::INFINITY)` and `height(f32::INFINITY)` panicked.
- Each scroll view reads the mouse wheel on its own axis, as Flutter's do: a
  vertical wheel over a horizontal list scrolls the page around it, and Shift
  turns the wheel horizontal.
- Box shadows were clipped to the decorated box, cutting off offset shadows.
- Blurs were shifted by one pixel and dropped the first source row and column.
- Text shadows did not paint, and aligned text in a shrink-wrapped box could
  sit outside the box.
- `Icon` maps an icon set's path by its authoring canvas (`view_box`), keeping
  the set's built-in padding, and outline icons scale their stroke with the
  icon.

## 0.1.1 — 2026-11-10

This release brings Incular much closer to Flutter 3.41.7. It adds a browser
target and about a hundred Flutter widgets, gesture recognizers and Material
components. Framework defaults now match Flutter's values. It also adds a
chainable developer-experience layer and a large round of performance work.

Several changes are not source compatible with 0.1.0 (see
[Upgrading from 0.1.0](#upgrading-from-010)). Most of them follow Flutter's
behaviour where 0.1.0 differed from it.

### Upgrading from 0.1.0

- **A text direction is required, as in Flutter.** `Text`, `EditableText` and
  `Banner` with no `text_direction` and no ancestor `Directionality` now fail
  to mount with `TreeError::MissingDirectionality`. Horizontal `Row`/`Flex`
  and `Wrap` need one, in debug builds only, wherever Flutter asserts. 0.1.0
  silently assumed left-to-right. Wrap a bare `Application` root in
  `Directionality::new(TextDirection::Ltr, ...)`. `MaterialApp` and
  `WidgetsApp` provide a direction already: MaterialApp takes it from the app
  locale, then the platform locale, then LTR.
- `BuildContext::text_direction()` returns `Option<TextDirection>` (Flutter's
  `Directionality.maybeOf`). `TextAlign` gains the physical `Left` and `Right`;
  `Start` and `End` resolve against the paragraph direction.
- `AnimationStatus` has Flutter's four values (`Dismissed`, `Forward`,
  `Reverse`, `Completed`); `Idle` and `Stopped` are gone. Controller values
  clamp to their bounds, `animate_to` scales its duration by the remaining
  distance, and `Curve` output is no longer clamped, so `easeInBack`,
  `easeOutBack` and the elastic curves overshoot as in Flutter.
- `GestureDetector::on_pan_update` receives `DragUpdateDetails` instead of an
  `Offset`. Use `details.delta`. Gesture details now carry positions in the
  detector's local space; in 0.1.0 local positions equalled global ones.
- `LinearGradient`, `RadialGradient` and `SweepGradient` gain a public
  `tile_mode` field, and `RadialGradient` gains `focal` and `focal_radius`.
  Struct literals must set them; `LinearGradient::new` sets a clamped gradient.
- `DecoratedBoxTransition::new` and `DefaultTextStyleTransition::new` take a
  `TweenAnimation`, and `DualTransitionBuilder::new` takes a controller and
  forward and reverse builders. In 0.1.0 they only passed their child through.
- `Dismissible::threshold(f32)` is replaced by
  `dismiss_threshold(direction, f32)`. The per-direction default is Flutter's 0.4.
- `Semantics::toggled` sets the toggled state (`hasToggledState`) instead of a
  checked state.
- `TextClusterSpan::start` and `end` are `u32` byte offsets.
- Hand-written error types now derive `thiserror`. `ControlState`,
  `Invalidation`, `TextDecoration` and `ShortcutModifiers` are `bitflags` types,
  and their `Debug` output lists flag names.
- **Mouse drags no longer scroll.** As with Flutter's `ScrollBehavior`, scroll
  views drag only for touch, stylus, trackpad and unknown pointers. The mouse
  scrolls with the wheel and the scrollbar. `ScrollConfiguration` with a
  custom `ScrollBehavior` restores mouse dragging.
- **Default values now match Flutter's** and change layout and appearance:
  - The default font size is 14.
  - `TextHeightBehavior` applies the height to both ends of a line.
  - `Shadow` and `BoxShadow` default to black.
  - Pan and drag slops depend on the pointer kind.
  - Scrollbars default to 6 px with an 18 px minimum thumb, and are hidden at
    rest.
  - `PageView` builds only the visible pages.
  - Material components use Material 3 metrics (see *Changed*).
- Colours are composited in encoded sRGB, as in Flutter, instead of linear
  light. Translucent colours over other content therefore look darker than in
  0.1.0, and now match Flutter.

### Added

#### Browser target

- `incular-web` runs applications on `wasm32-unknown-unknown` through the
  same Winit event loop, input, renderer and accessibility paths as the
  desktop hosts. The first window fills the viewport (or a canvas the page
  provides); later windows float over the page. Enable it with the facade's
  `web` feature, which turns on `web-host` and both the `webgpu` and `webgl`
  backends. `desktop-host` and `web-host` share a `runner` feature.
- In the browser:
  - Input methods and on-screen keyboards edit through a hidden textarea at
    the caret.
  - Screen readers get ARIA elements mirrored over the canvas once the hidden
    "Enable accessibility" button is activated.
  - `BrowserRouteInformationProvider` connects routers to session history.
  - The clipboard keeps HTML and images as well as text.
  - Restoration snapshots persist to `localStorage`.
  - Noto fonts for scripts the bundled fonts do not cover load on demand.
  - `Intl.Segmenter` supplies word boundaries.
- Inter Regular and Bold are bundled behind the default `default-font` feature.
  Browsers expose no system fonts.
- WGPU gains `webgpu` and `webgl` backend features.
- `incular_core::time` (also `incular::time`) provides clocks that work on
  wasm32 as well as native. `incular_runtime::sleep` is a portable timer.
- Every example runs in the browser except `issue_tracker_memory_profile`.
  `scripts/web-smoke.py` loads each example in headless Chrome with WebGPU and
  WebGL2.
- Text hooks for hosts without system fonts:
  - Layouts report characters drawn with the missing glyph.
  - Registering a font lays the tree out again.
  - Hosts can supply their own word segmenter
    (`incular_text::set_word_segmenter`).
- Desktop platform services can apply text-input commands, deliver input
  events from outside Winit, and present semantics through the stable-ID
  projection.

#### Widgets (Flutter parity)

- Implicit animations: `AnimatedContainer` (including
  `foreground_decoration`), `AnimatedPadding`, `AnimatedAlign`,
  `AnimatedFractionallySizedBox`, `AnimatedPositioned`,
  `AnimatedPositionedDirectional`, `AnimatedScale`, `AnimatedRotation`,
  `AnimatedSlide`, `AnimatedOpacity`, `AnimatedDefaultTextStyle`,
  `AnimatedPhysicalModel`, `TweenAnimationBuilder` and `SliverAnimatedOpacity`.
- `AnimatedSwitcher`, `AnimatedSize`, `AnimatedCrossFade`, `FadeInImage`,
  `RepeatingAnimationBuilder` and `SliverFadeTransition`.
- `DecoratedBoxTransition`, `DefaultTextStyleTransition` and
  `DualTransitionBuilder` now animate, through `TweenAnimation`.
- Stateful builders keep their state across descriptor updates, like
  Flutter's `State` across `didUpdateWidget`.
- Tweens:
  - Animation: `ColorTween`, `IntTween`, `RectTween`, `SizeTween`,
    `Matrix4Tween` and the generic `LerpTween`.
  - Widgets: `AlignmentTween`, `BorderRadiusTween`, `BorderTween`,
    `BoxConstraintsTween`, `DecorationTween`, `EdgeInsetsTween`,
    `TextStyleTween` and the directional variants.
  - `Lerp` for `Transform` and `Constraints`.
- `Hero`, `HeroMode` and `HeroController`. Heroes fly between page routes on
  push.
- `FutureBuilder`, `StreamBuilder` and `StreamBuilderBase`. They read
  UI-thread `UiFuture`/`UiCompleter` and `UiStream`/`UiStreamController`
  values that executor work completes through `spawn_into`.
- Custom layout:
  - `CustomSingleChildLayout` with `SingleChildLayoutDelegate`.
  - `CustomMultiChildLayout` with `MultiChildLayoutDelegate` and `LayoutId`.
  - `Flow` with `FlowDelegate`.
  - `PositionedDirectional` and `IgnoreBaseline`.
- Inherited data:
  - `SharedAppData` and `InheritedModel`, with per-aspect dependencies.
  - `InheritedNotifier`.
  - `CapturedThemes`.
- `NotificationListener::on::<T>`: notifications of any type bubble from
  descendants (`NotificationDispatcher`).
- Size and layout utilities:
  - `SizeChangedLayoutNotifier` and its notification.
  - `DragBoundary`.
  - `MetaData` (`WidgetTree::hit_test_meta_data`).
  - `DisplayFeatureSubScreen` and display features on the environment.
  - `View::of` and `View::maybe_of`.
- `FlutterLogo`, in its mark, horizontal and stacked styles.
- Shapes:
  - `ShapeDecoration`, `DecoratedShapeBox` and `ClipPath::shape`.
  - `StadiumBorder`, `StarBorder`, `RoundedSuperellipseBorder` and
    `RoundedRectangleBorder`, behind a `ShapeBorder` trait.
  - `BorderSide` stroke alignment.
  - `PathBuilder::conic_to`, `rounded_rect` and `rounded_superellipse`.
- Backdrop filters:
  - `BackdropFilter` blur and matrix filters now run on WGPU.
  - Backdrop keys and `BackdropGroup` share one backdrop capture.
  - `RawMagnifier`, `MagnifierInfo`, `TextMagnifierConfiguration` and
    `ToolbarOptions`.
- Menus and overlays:
  - `RawMenuAnchor`, `RawMenuAnchorGroup` and `MenuController`, with Flutter
    3.41's focus and close behaviour.
  - `OverlayPortal::overlay_child_layout_builder`.
- `PhysicalModel` and `PhysicalShape` are exported from `incular-widgets` and
  the prelude.
- `SliverSemantics` and `SliverEnsureSemantics`. `SliverChildBuilderDelegate`
  and `SliverChildListDelegate`, with delegate constructors on `SliverList`
  and `SliverGrid`.
- `StretchEffect`, `StretchingOverscrollIndicator` and
  `GlowingOverscrollIndicator`. Clamping physics report overscroll.
- `ScrollBehavior` and `ScrollConfiguration` follow Flutter's per-platform
  policies: physics, drag devices, scrollbars, overscroll indicators and
  velocity trackers. `TargetPlatform` moved to `incular-config` and gained
  `Fuchsia`.
- Scroll physics:
  - Flutter-exact ballistics: `ClampingScrollSimulation` and
    `BouncingScrollSimulation`, with spring hand-off at the extents.
  - `ScrollDecelerationRate`.
  - Tolerance scaled by device pixel ratio.
  - Momentum carried into caught flings.
  - Presets `ScrollPhysics::CLAMPING`, `BOUNCING`, `NEVER_SCROLLABLE` and
    `ALWAYS_SCROLLABLE`.
- Widget options from Flutter 3.41:
  - Drag start, clipping and hit testing:
    - `drag_start_behavior` on gesture detectors, scroll views and
      `Dismissible`.
    - `clip_behavior` and `hit_test_behavior` on scroll views.
    - `PageStorageKey` scroll offsets.
  - Pages and visibility:
    - `PageView::pad_ends`.
    - `Visibility::maintain_interactivity` and `Visibility::maintain`.
  - `Dismissible` is a full port of Flutter's.
  - `Draggable` and `DragTarget` gain affinity, axis, anchor strategies and
    drag callbacks.
  - `InteractiveViewer` with `TransformationController` and `PanAxis`.
  - Gradient tile modes and two-point conical gradients.
  - `AnimationController` gains `animation_behavior`, `unbounded()` and
    `animate_with(simulation)`.
  - Raw pointer events gain deltas, local positions and scroll deltas.
- Text and text input:
  - `TextHeightBehavior` is applied, and `DefaultTextHeightBehavior` is added.
  - `EditableText` keyboard traits: `autocorrect`, `enable_suggestions`,
    `text_capitalization`, `keyboard_appearance`, `autofill_hints` and
    others, through `TextInputTraits`.
  - `scroll_padding` caret reveal and `cursor_opacity_animates`.
- `MediaQueryData` accessibility and text values: bold text, inverted
  colours, 24-hour time, accessible navigation, system gesture insets,
  navigation mode and the line-height, letter, word and paragraph spacing
  overrides. `Text` and `EditableText` apply them.
- Semantics gains toggled, hidden, live region, tooltip, link URL and
  identifier, all exported to AccessKit.
- `AssetBundle` (in-memory, directory and caching) and `DefaultAssetBundle`.

#### Gestures, keyboard and focus

- New recognizers:
  - `MultiTapGestureRecognizer` and `SerialTapGestureRecognizer`.
  - `TapAndHorizontalDrag` and `TapAndPan`.
  - `ForcePressGestureRecognizer`.
  - The immediate, horizontal, vertical and delayed multi-drag recognizers.

  Each follows Flutter's arena protocol, and `RawGestureDetector` accepts
  them through `ArenaGestureRecognizer`.
- `ScaleGestureDetector` ports Flutter's scale state machine and accepts past
  `kScaleSlop`. Its details gain horizontal and vertical scale, rotation and
  velocities.
- A `constants` module with every value from Flutter's
  `gestures/constants.dart`.
- Timing follows Flutter:
  - `onTapDown` waits for `kPressTimeout`.
  - Long press starts on its timeout.
  - Double tap uses Flutter's slops and timings.
  - Velocity uses Flutter's least-squares tracker.
- `FlingLimits`: scrollable physics set the fling velocity and distance
  limits.
- `DragStartDetails`, `DragUpdateDetails` and `DragEndDetails` are in the
  `incular` prelude.
- `ShortcutRegistry` and `ShortcutRegistrar` (included in `WidgetsApp` and
  `MaterialApp`) and `CharacterActivator`.
- `LogicalKeySet` and `FocusOrder`. `FocusTraversalOrder` accepts a lexical
  order (`FocusTraversalOrder::lexical`) as well as a numeric one.
- Per-platform text-editing shortcut tables (`DefaultTextEditingShortcuts`):
  - Word, line, paragraph and document movement.
  - Transpose.
  - On Apple platforms, Home/End/PageUp/PageDown scroll the field.

  `SelectableText` uses the same tables.
- Desktop text gestures: double-click selects a word, triple-click selects a
  paragraph, and shift-click extends the selection, all per platform.
- Text context menus: `EditableText`'s `context_menu_builder`, with
  `ContextMenuButtonItem`, `ContextMenuButtonType` and
  `TextSelectionToolbarAnchors`.
  - Controls fields show a themed popup.
  - Material fields show `DesktopTextSelectionToolbar`, or
    `CupertinoDesktopTextSelectionToolbar` on macOS, chosen by
    `AdaptiveTextSelectionToolbar`.

#### Navigation and runtime

- `RouteObserver` and `RouteAware` (with `RouteAwareCallbacks`) report
  pushes and pops relative to a subscribed route. `ModalRoute::of` and
  `ModalRoute::settings_of` find the presenting route once
  `RouteOutlet::set_modal_route_scopes(true)` is set.
- `RestorableInt`, `RestorableDouble`, `RestorableBool`, `RestorableString`
  and their nullable `…N` variants.
- The route observers, shortcut registry, focus order, `LogicalKeySet`,
  inherited notifiers, text context menu types, named tweens and typed
  restorables are in the `incular` prelude.

#### Material

- Material catalog:
  - Tables: `DataTable` and `PaginatedDataTable` (with `DataTableSource`).
  - Pickers:
    - `CalendarDatePicker`, `DatePickerDialog`, `DateRangePickerDialog` and
      `TimePickerDialog`.
    - `show_date_picker`, `show_date_range_picker` and `show_time_picker`.
  - Search and selection: `SearchBar` and `SearchAnchor` (with
    `SearchController`), `SegmentedButton` and `ToggleButtons`.
  - Steps and expansion: `Stepper`, `ExpansionTile` and `ExpansionPanelList`.
  - Lists and grids: `CarouselView`, `ReorderableListView`, `GridTile`,
    `GridTileBar` and `TabPageSelector`.
  - App bars and banners: `FlexibleSpaceBar` and `MaterialBanner`.
  - Sheets and refresh: `show_modal_bottom_sheet` and `RefreshIndicator`.
  - About: `AboutDialog`, `AboutListTile`, `LicensePage` and
    `LicenseRegistry`.
  - Icons and ink: `AnimatedIcon`, and the `InkRipple`, `InkSplash`,
    `InkSparkle` and `NoSplash` splash factories.
- Menus:
  - `MenuAcceleratorLabel` (Alt mnemonics such as `&File`) and
    `MenuAcceleratorCallbackBinding`.
  - Shortcut labels on `MenuItemButton` (`shortcut_label`,
    `character_shortcut_label`).
  - `CheckboxMenuButton` and `RadioMenuButton`.
- `MaterialScrollBehavior` follows Flutter's.
- The catalog, menu accelerators, menu buttons and desktop text toolbars are
  in `incular::material_prelude`.

#### Developer-experience layer

- `WidgetExt` adds chainable modifiers to every widget:
  `Text::new("Hi").padding_all(8.0).background(color).on_tap(...)`. Each
  modifier wraps the receiver in the widget Flutter code would write by hand.
- `AnimateExt::animate()` builds effect chains, after `flutter_animate`:
  - Effects: `fade_in`, `slide_y`, `scale`, `rotate`, `blur_in`, `shake` and
    more.
  - Ordering: `then()` sequences effects, and `delay` postpones one.
  - Repeats and targets: loop and ping-pong repeats, and `target` for
    state-driven effects.
- Responsive layout, after `responsive_framework`: `ResponsiveBreakpoints`,
  `ResponsiveValue`, `ResponsiveVisibility`, `ResponsiveRowColumn` and
  `ResponsiveScaledBox`.
- All of these are in `incular_widgets::extensions` and the `incular`
  prelude.

#### DevTools and tools

- `devtools_playground` example: one app that exercises every DevTools feature
  (continuous motion, jank and rebuild-storm toggles, keyed editable widgets,
  named editable signals, scroll/layout/clip/transform layers, text and
  semantics samples). Run with `--features devtools`.
- `incular::devtools::log(LogLevel, target, message)`: application log messages
  appear in the DevTools Console. Records go to a bounded, thread-safe queue
  (1024 entries, oldest dropped and reported, 4 KiB per message) that the
  desktop host forwards as `Log` events and wakes for while idle. It is a no-op
  without the `devtools` feature.
- `devtools_playground` Console page with buttons that log info, warning, error
  and a 100-message burst; `INCULAR_PLAYGROUND_LOG_DEMO=1` adds a background
  heartbeat log.
- DevTools UI: typed in-place property editors (number steppers, drag-scrub and
  arrow keys, colour swatch/palette/hex, enum segmented/menu/3x3 alignment grid,
  linked inset fields, switch, text) with override markers, per-property Undo,
  Reset all overrides and inline rejection messages; the dark-theme tree row
  hover is now a subtle accent wash instead of mid-grey.
- `DocumentEditor` in Controls: a `TextArea` for long documents such as source
  files and logs. It lays its text out line by line through the new opt-in
  `EditableText::paragraph_layout`, so an edit lays out only the lines it
  changes. Text gains `TextDocumentLayout` (`TextEngine::layout_paragraphs`)
  and the `TextGeometry` trait that it and `TextLayout` implement; `TextLayout`
  keeps its Flutter-shaped API.
- DevTools protocol 3 (older protocol 1 and 2 peers still connect): read-only
  `GetRuntimeDiagnostics` (widget pipeline, full text-cache, semantics and
  compositor counters), bounded `GetSemanticsTree` and `GetLayerTree`,
  `GetWorkCounts` (per-element rebuild ranking) and `HighlightRect`. `Hello`
  gains `take_over`, and `ErrorCode` gains `SessionBusy`.
- DevTools protocol 4 (protocols 1 to 3 still connect): `DebugProperty` gains
  `options`, `min`, `max` and `step` editor metadata, and `DebugOption` gains
  `PerformanceOverlay`; every addition decodes with a default on older peers.
- DevTools property editing: Text (text, fontSize, color), DecoratedBox and
  Container (background, borderWidth, borderColor, radius), Padding (padding),
  SizedBox and ConstrainedBox (width, height, min/max extents), Row and Column
  (mainAxisAlignment, crossAxisAlignment, mainAxisSize, spacing), Wrap spacing,
  Align (alignment), Opacity, Visibility and Box (color). Each edit reaches the
  retained element through the normal update path, so it invalidates exactly
  what the property affects. An override is re-applied when the application's
  own rebuild replaces the widget, until it is reset. Editable properties carry
  `options`, `min`, `max` and `step`.
- DevTools target overlays: phase flashes now fade out over about 500 ms
  (the host keeps redrawing the window until they finish) and draw a 2 px
  outline per changed element with a light fill on the innermost ones; Repaint
  Rainbow draws a persistent outline whose colour rotates on every repaint;
  layout bounds and the other geometry overlays are outlines instead of stacked
  fills; the selected or hovered node is highlighted Chrome-style (blue content
  box, green padding band, edge outline and a `Type  W x H` label); and a new
  Performance overlay draws a CPU and GPU frame graph in the window's top-right.
- DevTools UI connection life cycle: a single state (searching, connecting,
  connected, session busy, taken over, disconnected with a retry countdown)
  drives the header badge, status text and console. Plain disconnects reconnect
  with 1 to 8 s backoff; a busy or taken-over session never reconnects on its
  own and offers an explicit take over. Failures are logged once per change
  instead of on every dropped request. The UI also stores the v3 diagnostics,
  semantics, layer and work-count responses and polls diagnostics while the
  Rendering view is open.
- DevTools UI views for protocol 3: Rendering (text cache, widget pipeline,
  semantics and compositor counters with per-second deltas, plus a Top rebuilds
  table that opens the widget in the inspector) and searchable Semantics and
  Layers trees with details panes whose selection outlines the node in the
  target window. The offline workspace lists every live target with Connect,
  Take over and Refresh list.
- DevTools UI light theme (header toggle, `INCULAR_DEVTOOLS_THEME`), view
  shortcuts (Ctrl+1 to Ctrl+0, Ctrl+PageUp/PageDown, Ctrl+R, Ctrl+E), a Layers
  toggle that hides identity transforms, and a theme pass in the visual review.
- DevTools UI 2x and 4x animation speed presets next to slow motion; targets
  accept time scales up to 4x (`MAX_ANIMATION_TIME_SCALE`).

### Changed

- Material components use Flutter's Material 3 defaults:
  - Buttons:
    - At least 64x40 and stadium-shaped.
    - The padded tap target centers the button in a 48x48 box instead of
      growing the visible surface.
    - Icon buttons are 40x40.
  - Selection controls: the `Switch` track is 52x32, `Checkbox` corners are
    2 px, and the `Slider` track is 4 px.
  - FAB and `Card`:
    - The FAB uses per-size corner radii, and extended FABs are 56 tall.
    - `Card` has radius 12, a 4 px margin and no padding.
  - Dialogs: elevation 6, radius 28, a 280 px minimum width and Material 3
    paddings.
  - `Drawer` is 304 wide with 16 px end corners.
  - `Divider` and `VerticalDivider` take 16 px of space.
  - `Tooltip`:
    - It shows at once, for 1.5 s, 24 px from its target.
    - Padding, height and font size depend on the platform.
  - Progress indicators: the circular one is 36 px with a 4 px stroke, and
    the linear one is 4 px tall.
  - `Chip`: radius 8, 18 px icons and Material 3 padding.
  - `ListTile`: padding 16 at the start and 24 at the end, and a leading
    slot of at least 24 px.
  - `AppBar`:
    - It is 56 tall, with a 56 px leading slot.
    - The title centers by default on iOS and macOS when there are fewer than
      two actions.
- `Container` and `PhysicalModel` round each corner by its own radius.
  `Container` and `DecoratedBox` paint a whole `BoxDecoration`: shadows,
  circles, images and non-uniform borders. `Container` also pads its child by
  the border width and gains `foreground_decoration`.
  `BoxDecoration::lerp` and `BoxShadow::lerp` follow Flutter.
- Layout follows Flutter:
  - Flex and Wrap flip start and end for RTL and `VerticalDirection::Up`.
  - Baseline alignment uses ascent and descent.
  - Flex 0 is inflexible, and stretch tightens the cross axis.
  - A `Stack` of only positioned children takes the biggest size.
  - `Transform::scale` and `Transform::rotate` pivot about the center, and
    `Transform` and `FractionallySizedBox` gain `alignment`.
- Scrollbars:
  - `RawScrollbar` `thumb_visibility` is tri-state.
  - The thumb fades in over 300 ms, fades out 600 ms after activity, and
    stays while hovered or pressed.
  - Touch presses use a padded hit area around the thumb.
- Reverse viewports lay slivers out in scroll space and mirror painting. A
  reversed list or page view shows its first child at offset 0.
- Bouncing physics hold back the first 3.5 px of a drag and use Flutter's
  friction factor; drag updates are incremental (`DragStartBehavior::Start`).
- Text fields:
  - Arrow keys move in the string's logical order, even in RTL text.
  - Copy and cut are blocked for obscured fields and collapsed selections.
  - Alt+Arrow, Alt+Backspace/Delete and Shift+Delete follow Flutter's
    non-Apple table.
  - A field reveals its caret only when its value or focus changes.
- `onTapCancel` fires only after `onTapDown`, and also when another detector
  wins the arena, as in Flutter.
- `DragStartBehavior` moved to `incular-core` and `TargetPlatform` to
  `incular-config`. The old paths re-export them.
- `incular-widgets` may depend on `incular-assets`, and the architecture
  contract describes the browser host.
- DevTools Performance view redesigned: profiler mode as a segmented control
  with a prominent Record/Stop toggle, a fixed-width per-frame chart stacked by
  phase (build, layout, paint, semantics, composite, other) with a budget line,
  jank flags, legend and click-to-select frames, a selected-frame breakdown
  table, and a proportional flamegraph and ranked work list that show widget
  type names.

- Upgraded Parley from 0.7 to 0.12 and passed resolved paragraph direction into
  text shaping, including mixed-script bidirectional text.
- Trailing non-breaking spaces retain width; trailing ideographic spaces no
  longer affect alignment width, matching Flutter.
- `TextClusterSpan::start` and `end` are `u32` byte offsets, like
  `GlyphPosition::cluster`; `TextClusterSpan::range` returns them as a
  `usize` range.
- DevTools UI: header shows live FPS (trailing-second frame count that decays
  to 0 and reads "idle" when the app stops redrawing) with a frame-time
  sparkline; Performance labels its chart LIVE or RECORDING.
- DevTools UI: Overlays tab regrouped (Hover highlight, Layout, Hit test &
  semantics, Repaint & rebuild, Performance, Animation speed) with short
  descriptions, and also available from a header Overlays menu in every view.
- DevTools UI: Incular brand mark in the header, connection and empty states
  and as the window icon; accent shifted to the brand violet in both themes
  (success states stay green); hover, pressed and focus colours centralised in
  the palette with a visible keyboard-focus ring.

### Fixed

- Ctrl and Command chords no longer type their character into text fields.
  Ctrl+Alt still types, since it is AltGr on Windows layouts. Key events
  without a physical key take their code from the logical key, so shortcuts
  still match.
- In the browser:
  - Paste waits for the page's paste event.
  - Browser shortcuts (reload, zoom, F5, F11, F12) are not swallowed.
  - File drops do not navigate away.
  - A hidden page flushes restoration.
  - Closed windows remove their canvas.
- A `Stack` of only positioned children no longer collapses under loose
  constraints.
- Text baselines placed by proportional leading are compared within float
  tolerance.
- `GestureDetector` reports local positions, deltas and velocities in its
  own space instead of global coordinates.
- The overlay scrollbar hit-tests by pointer kind; only a hovering mouse
  reveals a faded scrollbar.
- Clippy and rustdoc failures on newer stable toolchains. Formatting checks
  run one package at a time (`scripts/check-format.py`), because
  `cargo fmt --all` exceeds the Windows command-line limit.
- Dispatching UI work from another thread no longer panics in debug builds
  when the UI thread drains the message before the sender counts it; the
  queue counter is incremented before sending.
- Reading-order focus traversal no longer panics with "comparison function
  does not correctly implement a total order" on staggered layouts; members
  are grouped into rows before being ordered left to right.
- DevTools: `SetAnimationSpeed` and `SetProfilerMode` replies now serialize
  (as `{"scale": …}` / `{"mode": …}`) instead of failing with
  `InternalError`, and the animation time scale accepts speeds up to 4×
  (`MAX_ANIMATION_TIME_SCALE`) as well as slow motion.
- DevTools UI: the target is outlined only while the pointer is over a row
  (with a Highlight on hover toggle); selecting a widget no longer leaves a
  persistent tint over the application. The overlay clears on leaving, view
  switches, scrolling and disconnects.
- DevTools UI: the widget picker, which makes the target swallow all clicks, now
  ends on view switches, Escape, a second click and disconnects, and is shown as
  "Picking… (Esc)" in the header, toolbar and status bar. A panic while the
  inspector model is locked no longer silently disables every later UI update.
- DevTools Select Widget mode no longer lets an unpaired pointer release reach
  the application after a pick, swallows every pointer event while active,
  keeps selecting after a press over empty space, ends when the window loses
  focus, and draws a border around the captured window.

- DevTools UI polish: janky frames are marked on their own bar instead of a
  full-height band, profiler modes are Basic/Timings/Deep so "Performance" is
  unambiguous, a cold text cache is no longer shown as a red 0.0% hit rate,
  and the compositor card reads "Live layers".
- DevTools UI prunes stale discovery records on Windows with a real process
  liveness check (`OpenProcess` + exit code) instead of probing the recorded
  loopback port; macOS keeps the port probe.
- DevTools UI no longer sits on "connecting" next to an OFFLINE badge with a
  stream of `request admission failed` errors when the target is busy or gone;
  discovery records of exited processes are also pruned on Windows and macOS by
  probing the recorded loopback port.
- DevTools targets no longer leave a second inspector hanging: a concurrent
  authenticated client is told immediately that the session is busy (or takes
  it over with `take_over`). Stale discovery records for exited processes are
  skipped and removed, and the memory view now reports compositor layers.
- EditableText now honors its resolved direction for alignment, painting,
  caret and pointer geometry, selection, and native input snapshots.
- Hover follows content that moves under a still pointer. After a frame whose
  layout or scroll offsets changed, the runtime hit-tests the last pointer
  position again, as Flutter's `MouseTracker` does: `MouseRegion` enter and
  exit callbacks fire and button hover moves to the new row after a
  programmatic or wheel scroll, with no hover event sent.
- Editing long multi-line text no longer retains every edited version. The
  text engine kept each composed document in its paragraph cache, which grows
  with the longest file, so every keystroke in a 5,000-line `TextArea` kept a
  full copy of the text and its layout alive. Only the four most recent
  compositions are now kept.

### Performance

- `Stack` layout no longer allocates intermediate vectors, and two-child
  offsets are stored inline. A 1 px resize over 50 text fields with their
  context-menu portals takes 562 allocations a frame.

- The semantics pass is incremental: invalidation marks render objects and
  the path to them, and the pass enters only marked subtrees, keeping every
  clean subtree's retained nodes. An idle frame of 2,000 buttons with
  semantics on allocates 13 times instead of 16,040. The AccessKit and mobile
  projections read only the nodes changed since their last sync instead of
  copying and comparing the whole tree.
- A resize frame no longer copies each render object's child list, allocates
  an offset vector per node, formats a text-call label per text layout, or
  re-records unchanged pictures: paint records into one reused buffer and a
  layer keeps its picture when the content is equal. 2,000 buttons resize
  with 4,020 allocations instead of 60,024 (semantics off).
- Text layouts of files longer than 2,048 lines no longer reshape every
  paragraph on each layout: the cache is now LRU, grows to fit the longest
  document, and returns unchanged documents whole. `TextEngine::with_shared`
  gives application measurement code a cache that persists across frames.
- Editing unwrapped multi-line text with `Clip`/`Fade` overflow and a fixed
  width reshapes only the changed paragraph instead of the whole string.
- The WGPU renderer skips glyph runs wholly outside the active clip before
  atlas lookup, instead of emitting an instance per off-screen glyph. A long
  scrolled document no longer costs GPU preparation for every line per frame.
- Caret placement in a long text layout derives caret stops for the one line
  it needs instead of every line of the document after each edit.
- A pointer event hit-tests the tree once and shares the result between
  mouse regions, listeners, tap regions, gestures, text fields, selectable
  text and buttons; it used to walk the tree up to six times. The cursor
  lookup after input walks it once instead of twice. A pointer move that
  changes nothing over 2,000 buttons in a scroll view fell from about
  0.47 ms to 0.08 ms, and the cursor lookup from 0.16 ms to 0.08 ms.
- Relayout of many labels no longer reshapes them all: text layout pools
  grow when their working set does not fit, and a single unwrapped,
  start-aligned left-to-right line is reused at any width it still fits.
  Resizing a window over 3,000 labels fell from about 90 ms to 7 ms a frame.
- Paragraphs that wrap keep their shaped layout, so a new width re-breaks
  lines instead of reshaping the text.
- Text layout pools are bounded by approximate bytes as well as entries
  (32 MiB by default, `TextEngine::set_cache_byte_budget`), and pools grown
  by a burst shrink back once a smaller working set hits steadily. After a
  burst growing the pools to 20,000 labels, the engine's retained memory with
  a 100-label working set fell from 32.8 MiB, never released, to 3.3 MiB,
  with no extra misses for that working set. A document being composed keeps
  its paragraphs regardless of the budget.
- Editing a long document carries the lines before the edit from the previous
  layout instead of rebuilding them; typing at the end of a 5,000-line field
  fell from about 9 ms to about 1 ms a keystroke.
- A multi-line `EditableText` paints only the lines inside its viewport. In a
  5,000-line field, arrow keys, drag selection and caret blinking now cost a
  quarter or less of what they did.
- Typing in a 5,000-line `DocumentEditor` costs about 0.4 ms a keystroke
  wherever the caret is, against about 10 ms near the top of a `TextArea`.
- Paint enters only the render subtrees that hold a pending repaint, and
  flattening culls a whole off-screen layer subtree by its memoized picture
  bounds instead of testing every picture inside it. A frame over 2,000
  buttons in a scroll view spent about 3.8 ms in paint whether idle or after
  a hover; it now spends about 0.08 ms idle and 0.11 ms after a hover.
- Controls and Material widgets read their theme through the new `Builder`
  (Flutter's context-only builder) and `Widget::stateful_builder` instead of
  a `LayoutBuilder`, so they rebuild when the theme or their state changes,
  not when their constraints do. Resizing a column of 308 controls rebuilt
  2,156 elements a frame and now rebuilds none; layout fell from about
  2.3 ms to 0.3 ms a frame.
- Shaped cluster spans take 20 bytes instead of 32, so a laid-out line no
  longer spends more on cluster spans than on glyphs. A 59-glyph label
  retains about 3.3 KB in the text engine instead of 4.0 KB.
- Text layout cache hits no longer allocate: lookups hash and compare a key
  that borrows the text, and only an insert copies it. A layout reused at a
  new width it still fits is no longer inserted again under that width. Over
  2,000 labels, a pass of cache hits fell from 2,000 allocations to none,
  and three resize passes from 18,005 to none.
- Undo history stores each step as the edited range instead of a full copy
  of the text. A hundred keystrokes in a 5,000-line field retained 28.8 MB of
  history and now retain 0.3 MB. A text field without a restoration binding
  no longer serializes its whole text on every commit.
- Moving, resizing or scrolling content updates only the bounds of semantic
  nodes whose role, text, state and actions did not change, instead of
  rebuilding every node below the change. A resize or scroll frame over 500
  Controls buttons fell from 3,023 allocations to 23.
- Input events no longer format a diagnostic label each time; the label is
  rendered only when a recursion report needs it. A pointer move that
  changes nothing now allocates nothing.
- Reconciliation no longer copies child lists while invalidating sliver
  measurement, validating new subtrees or materializing layout builders, and
  checks a few keyed children without a hash set. Scrolling a 10,000-row
  builder list fell from 763 to 588 allocations a frame.
- An unchanged scene no longer rebuilds its flattened display list every
  frame: display lists share their commands, and flattening reuses a retained
  buffer and returns the previous list when nothing changed. Scrollbar fade
  pumping and flex layout also stopped allocating temporary vectors. An idle
  frame over 300 buttons fell from 12 allocations to 1, a 1 px resize from 22
  to 16.
- Text fields no longer copy their whole editing value in every layout and
  paint, and `TextStyle::default` no longer allocates. A 1 px resize over 50
  text fields fell from about 712 to 512 allocations a frame. The new
  `TextEditingController::with_value` lends the value without copying it.

## 0.1.0 — 2026-10-10

First release.

- Declarative native UI with reactive state, retained layout and painting,
  input, scrolling, text, navigation, and optional Controls and Material
  presentation.
- Shared Winit/WGPU desktop host and native Windows, Linux and macOS adapters.
- Android and iOS semantic adapters. Full mobile host integration is still
  pending.
- Opt-in local DevTools and a separate, unpublished desktop inspector.
- Opt-in `hot-reload` feature: debug builds served by `dx serve --hot-patch`
  patch edited code into the running app and rebuild every window in place.
  `examples/hot_reload` is a ready-to-serve playground.
- Self-contained crate packaging, a published hello example, user guides,
  docs.rs metadata, and build-only desktop CI.
- DevTools discovery files use private exclusive temporary creation. Idle HTTP
  upgrades time out and cancel on shutdown, and browser-origin upgrades are
  rejected.
- Minimum supported Rust version is 1.89, to include the Linux notification
  stack.

The 0.1 API is experimental. Patch releases preserve compatible application
APIs; breaking changes require a new 0.x minor line.
