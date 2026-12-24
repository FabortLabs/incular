# Autocomplete result announcements and view routing

The three exact pinned Flutter originals passed on Linux. Native tests
mount editable autocomplete fields and send real standard-codec envelopes
through `SemanticsService` to an injected platform messenger.

- **:3308:** No announcement while the initial field is unfocused.
  First focus announces “Search results found”. Changing the text while
  results are still nonempty sends nothing additional. The empty result
  sends “No results found”. Turning off the view capability suppresses
  announcements without altering the popup's behavior.
- **:3384:** A real malformed acknowledgement byte (255) is rejected
  by the standard message decoder. The host receives the error with
  the widget-library context `while sending semantics announcement`.
  The field and successful options remain mounted.
- **:3493:** In a distinct mounted view with ID 1, the message is encoded
  with exactly that view ID, while the primary view's transport stays
  silent. Focusing the primary view then independently produces ID 0.

Announcements go to the window's host: UIKit's announcement on iOS, an
AccessKit live node on desktop and a live region in a browser. A
`SemanticsAnnouncementHost` replaces that for its subtree, and resolves
the nearest explicit `View` or its fallback view ID. It can use the application catalog for translated messages, and delivers
asynchronously after the retained build. This verifies emitted events, not
physical speech from a screen reader.
Thirty-three focused native tests passed across announcements, focus and
asynchronous options.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'Autocomplete Semantics announcement' \
  'Autocomplete reports error when SemanticsService.sendAnnouncement fails' \
  'Autocomplete Semantics announce in multi-view'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_autocomplete_announcements --test flutter350_raw_autocomplete_focus \
  --test flutter350_raw_autocomplete_async -- --test-threads=1
```
