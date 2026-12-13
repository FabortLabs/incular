# A scrolled-off autocomplete must not leave a popup behind

Both original `widgets/autocomplete_test.dart` registrations passed all
six pinned Linux Flutter tester target-platform variants. Desktop
targets (Linux, macOS and Windows) do not reopen the options after an
outside touch drag returns the field; mobile targets (Android, iOS and
Fuchsia) do. In each target the offscreen field has no visible menu.

Before the native fix, the out-of-view anchor could still place a
minimum-height popup against the window edge. Hiding the visuals alone
then left a second problem: generic popup dismissal closed autocomplete
during the mobile outside touch even though the same editor still owned
focus. The fix suspends this layout-owned popup from composition and
interaction while its anchor is outside the paint viewport, without
forgetting requested visibility. Autocomplete defers outside-touch
policy to its editor; generic OverlayPortal users retain their existing
detached overlay behavior.

The native test mounts a real list, focuses the field with touch, jumps
it out of view, drags it back and verifies both final geometry and actual
new option draws. A separate nested-viewport control distinguishes the
last one visible pixel from touching the clip edge with zero visible
area, even when the anchor is still inside the window. It preserves
the focused editor through the hidden frame. All 48 focused native
autocomplete and generic portal tests passed in the final check.

- **:2782 paired:** Linux, macOS and Windows leave the menu closed on
  their native desktop paths and in Chromium.
- **:2888 paired:** Android, iOS and Fuchsia restore the menu on native
  mobile, but leave it closed in Chromium.

```sh
desk='when field scrolled offscreen, options are hidden and not reshown when scrolled back on desktop and web'
mob='when field scrolled offscreen, options are hidden and reshown when scrolled back on mobile'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  "$desk (variant: TargetPlatform.linux)" "$desk (variant: TargetPlatform.macOS)" \
  "$desk (variant: TargetPlatform.windows)" "$mob (variant: TargetPlatform.android)" \
  "$mob (variant: TargetPlatform.iOS)"
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  "$mob (variant: TargetPlatform.fuchsia)"
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_geometry --test flutter350_raw_autocomplete_focus \
  --test flutter_overlay_portal_upstream_parity -- --test-threads=1
```

## Browser outside-touch policy

The unchanged desktop original :2782 passed in Chromium with Linux,
macOS and Windows target overrides. The unchanged mobile original
:2888 also passed in Chromium with Android, iOS and Fuchsia overrides.
It explicitly expects the popup to stay closed in the browser, unlike
the native mobile path. The same native and WASM fixture lays out and
paints the options, scrolls away without changing the editor's focus,
and then checks the outside touch-down and subsequent scroll back. A
distinct ink command confirms whether options actually draw.

Incular initially kept the Android-targeted browser editor focused
and reopened its popup. Outside-touch focus preservation now applies
only on native mobile. Browser touch outside the editor blurs it at
press time without changing mobile text gestures inside the field.
An explicit outside handler or matching tap region can still keep
focus. The native mobile control still reopens the popup, and the
returning field stays visible on all targets.

The browser probe loads the real Incular WASM runtime into Chromium,
using its default browser policy. It dispatches framework touch packets
and checks retained layout and display-list output; this is not a DOM
IME, device keyboard, or GPU pixel test. All 63 focused native
autocomplete and editor focus cases and the Chromium probe passed.
Only :2782 adds an upstream registration; :2888 was already paired
on native mobile.

```sh
export CHROME_EXECUTABLE=/path/to/chrome
desk='when field scrolled offscreen, options are hidden and not reshown when scrolled back on desktop and web'
mob='when field scrolled offscreen, options are hidden and reshown when scrolled back on mobile'
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" web-autocomplete widgets/autocomplete_test.dart \
  "$desk (variant: TargetPlatform.linux)" "$desk (variant: TargetPlatform.macOS)" \
  "$desk (variant: TargetPlatform.windows)"
bash "$r" web-autocomplete widgets/autocomplete_test.dart \
  "$mob (variant: TargetPlatform.android)" "$mob (variant: TargetPlatform.iOS)" \
  "$mob (variant: TargetPlatform.fuchsia)"
bash audits/flutter-3.50.0-parity/native-probes/browser-selectable-region/run.sh "$CHROME_EXECUTABLE"
```
