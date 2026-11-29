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

- **:2782 partial:** all three native desktop target policies agree with
  the pinned native Flutter run. Browser behavior was not measured.
- **:2888 paired on its native mobile branch:** Android, iOS and Fuchsia
  restore the menu after the same touch/scroll sequence. The alternate
  browser branch is not claimed.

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
