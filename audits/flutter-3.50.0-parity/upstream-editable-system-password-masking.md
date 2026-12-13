# Mobile password reveal, expiry and focus

The pinned Linux Flutter tester passed all three target variants (iOS,
Android and Fuchsia) of `widgets/editable_text_test.dart:5632` and
`:18939`, plus `widgets/editable_text_cursor_test.dart:1135`. With the
host preference on, the last BMP character of a one-character platform
edit appears briefly. After three 500 ms ticks the text is fully masked.
Turning obscuring off and back on does not restore a previously visible
character. Under :1135, changing the system preference does not itself
repaint the old span, but the next 500 ms tick hides it.

Incular accepts an explicit host preference and keeps it off when no
trusted host supplies it. Android reads `Settings.System.TEXT_SHOW_PASSWORD`
and observes changes while resumed, as the pinned Flutter Android engine
does. If Android cannot observe or read the setting, Incular leaves the
echo off. Its main-thread delayed frame wake respects the earliest
runtime deadline without a continuous frame loop. iOS and Fuchsia runtime
policies were tested in-process; this audit does not claim that an iOS or
Fuchsia native host reports such a preference.

The mounted runtime tests used actual host editing packets and inspected
glyph commands, caret hit geometry, and accessibility. With permission on,
a single insertion at the old caret is visible even just before its 1500 ms
deadline, and is gone at the deadline even with a deterministic cursor.
The stored editing selection and native render identity do not change.
The accessibility value and the textual inspection API always contain
bullets. An OS preference change, blur, programmatic value replacement,
or toggling obscuring retires the echo without restoring it on re-enable.
Desktop, bulk changes and supplementary characters stay masked. The
echo shapes with an ephemeral layout: only offsets and a deadline are
stored by policy, and the transient display string never enters the text
layout pools. The normal masked path retains its normal cache.

- **:5632, paired mismatch:** matching mobile runtime paint and expiry for
  the tested insertion, with deliberate fail-closed behavior when a real
  host does not supply a preference. No visual echo is claimed for
  unbridged iOS/Fuchsia hosts, composition or partial surrogate input.
- **:18939, paired match:** a live mounted editor with the host preference
  enabled can reveal a new glyph, then leaves every glyph masked after
  obscuring is restored, without replacing the editor or changing its
  selection.
- **:1135, paired mismatch:** the setting prevents any future echo, and
  Incular removes the previous echo on the next render without waiting
  for the next cursor tick. This is a deliberate privacy difference.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_password_echo --test flutter350_obscured_editor \
  --test flutter350_password_editor_semantics --test flutter350_editable_host_configuration \
  --test flutter350_full_text_input_channel -- --test-threads=1
```

A separate required WGPU/Vulkan readback on llvmpipe rendered a masked
baseline, a genuinely different revealed frame, then compared the expired
picture byte-for-byte with the baseline. The test uses a hidden cursor and
a retained repaint boundary. A second regression moves focus from inside
layout and checks that the old editor's glyph is already masked in that
same frame, rather than on the frame after it.

```sh
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 -p incular \
  --no-default-features --features vulkan --test flutter350_password_echo_pixels \
  -- --test-threads=1
cargo check --locked --offline -j1 -p incular-android --target aarch64-linux-android
```

The authored UTF-16 control compares a single insertion after a
supplementary character in the middle of a focused field. Both the
Flutter platform-input probe and the Rust JSON channel test turn
`A😀B` into `A😀WB` and display `•••W•`, not a revealed final glyph.
They retain caret 4 in the wire's UTF-16 units. The native retained graph
uses the corresponding model byte offset, 6, and publishes only bullets
as its value. A separate insertion of the two-unit emoji remains
entirely masked. This authored fixture does not add an upstream
registration to the audit count.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe password_echo_utf16_test.dart
cargo test --locked --offline -j1 -p incular-runtime --test flutter350_password_echo \
  -- --test-threads=1
```
