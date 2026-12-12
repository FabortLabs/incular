# Editable selection with raw and combined keyboard events

Both unchanged pinned registrations at `widgets/editable_text_test.dart:7957`
and `:7972` passed on Android, Fuchsia, iOS, Linux, macOS, and Windows
policies. These use raw-only delivery or paired key data plus the original
platform raw message, respectively.

A separate recorder stages source copies from the same Flutter revision.
It keeps the original keyboard helper and assertions, and observes
the actual raw messages, dispatched typed events, and the editor and
clipboard state around each helper invocation. All twelve instrumented
variants also passed. The native test replays 2,480 packets grouped
into 486 checkpoints through the real platform decoders, key transit,
and a mounted right-aligned EditableText with pinned FlutterTest metrics.
It checks the reference selection, collapsed-caret affinity, text, and
clipboard after every group. The original's explicit controller writes
are replayed; an unexpected native result is never used to reset the
selection for the next step. Combined playback does not infer the
typed key from the raw packet.

The initial native run passed the eight non-Apple profiles but failed
both Apple transit modes at step 37. Option+Shift+Down crossing a
backward paragraph selection collapsed to the correct offset 10
with downstream affinity instead of upstream. Flutter returns the
old base TextPosition when it crosses the anchor, not a default
collapsed offset. The native word/paragraph reversal helper now
preserves that base affinity in both directions.

All twelve full native profiles pass after the fix, along with
29 adjacent tests. The horizontal word control asserts both
downstream and upstream reversals. The two original registration
sites add paired coverage, not twelve sites or 486 new cases.

```sh
bash audits/flutter-3.50.0-parity/record-editable-raw-keyboard-linux.sh
# Use the directory printed by the recorder and extract the pinned font.
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py .tmp/flutter .tmp/FlutterTest-embedded.ttf
INCULAR_EDITABLE_RAW_TRANSCRIPTS=/path/to/recorded/directory \
INCULAR_FLUTTER_TEST_FONT_PATH="$PWD/.tmp/FlutterTest-embedded.ttf" \
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_raw_selection --test flutter350_raw_keyboard_platform_sequences \
  --test flutter350_editable_home_end --test flutter350_editable_vertical_arrows -- --test-threads=1
```
