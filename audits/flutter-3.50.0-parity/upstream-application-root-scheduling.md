# Root changes from input and first warm-up

Both unchanged pinned Flutter 3.50.0 originals executed and passed:
`widgets/run_app_test.dart:9` and `widgets/run_app_async_test.dart:44`.
The first reattaches the app via runApp from a tap on GO, finds Done
after the tap, and throws no exception. A native host-window down/up at
the measured GO position drives the real application-root builder. On
its next frame, the accessibility projection retires GO and publishes
Done at the exact viewport center (400, 300). There are no native
window-close or window-create commands.

Flutter's second original observes no root synchronously after runApp;
flushing pending timers attaches the root and drives warm-up. Incular's
cold Application instead calls the root builder and mounts immediately.
Before any frame the native window has live elements but no presented
frames. One explicit warm-up request is accepted (duplicates are not),
and its initial draw paints the text and publishes its semantics
without another root build or a host presentation. This compares the
real scheduling boundary rather than claiming that Flutter's global
runApp and the native Application builder are the same API.

Both are recorded as paired architecture differences. All nine
focused native window, metrics and application root tests passed.
