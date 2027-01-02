# incular-mobile

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Mobile embedder engine: view binding, surface lifecycle, touch, insets and frame pump shared by Android and iOS. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Partial; touch, surfaces, lifecycle and insets. Text input, accessibility bridges and native services follow the mobile spec phases. |

`MobileEngine` is the engine a native Android or iOS shell drives. It has no
FFI: `incular-android` and `incular-ios` translate native callbacks into calls
on it, and it presents through `incular-host`, like the Winit shell.

`MobileEngine::touch` accepts native touch, mouse and stylus samples with
their device ID, button state, metadata and age. Report the age of each
historical sample so a batch preserves its spacing for gesture velocity.
`MobileEngine::scroll` takes the wheel position and delta in physical pixels.

On a platform memory warning, call `MobileEngine::memory_warning` on the
main thread. It drops regenerable renderer and shared device caches even
when the view is detached, then clears runtime asset caches and notifies
observers. The bundled Android and iOS shells forward these warnings.

The engine binds the application's first window to the native view and
refuses further windows with a typed `unsupported` error. All methods run on
the platform main thread; `MobileEngine::frame` is called from the platform's
frame callback (Choreographer, `CADisplayLink`) and returns whether another
frame is needed.

With the optional debug-only `devtools` feature, the shell can call
`MobileEngine::enable_devtools` with its own private app directory. Without
a valid one-shot launch request, this does not start the transport or the
background runtime. The shared host's command pump runs in the existing
main-thread wake, diagnostic overlays and actual frame records use the
mobile presentation path, and a single delayed wake flushes a final
throttled tree sample. The authenticated CLI lifetime connection must
remain open; its closure revokes the shared state without requiring the
app itself to exit. No display refresh budget is invented when the mobile
shell does not supply one.

On mobile the app's `main` does not own the event loop. `incular::run(app)`
calls `install_application`, and the shell takes the application with
`take_application`. See the [mobile spec](https://github.com/FabortLabs/incular/blob/master/system-design/MOBILE.md).
