# Android keyboard restarts during framework edits

Flutter 3.50.0, `ab2912035e160d9cad6306df307576da6128ebdb`.
Engine-only evidence; this is not one of the framework registration sites.

- The pinned engine's `TextInputPluginTest.setTextInputEditingState_restartsIMEOnlyWhenFrameworkChangesComposingRegion`
  expects the same input connection to survive prepending text that only
  moves the composing range. Finishing the composition from the input
  method also does not restart. The framework clearing active composition
  without changing the string does restart.
- Incular previously compared the whole text, reversing the prefix and
  same-text clear decisions. It now compares the marked UTF-16 text against
  the last state known to the framework, including edits sent by the IME.
  A restart retires the old connection and its buffer before installing the
  new mirror, while an ordinary edit preserves the connection and its
  selection and monitoring notifications. Opening a new client still
  restarts independently.
- A custom span with the composing flag was invisible to Android's
  `BaseInputConnection.getComposingSpanStart/End`, which look for
  Android's own marker. Framework updates now install the marker through
  `BaseInputConnection.setComposingRegion` on a separate writer, like
  pinned Flutter's `ListenableEditingState`. This lets the active IME
  replace the marked range instead of falling back to the selection.
  See [Android 15 BaseInputConnection](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/view/inputmethod/BaseInputConnection.java#L138).

Verification: the focused JVM test failed with the old comparator at the
prefix case and now passes; it also checks the sequence of retirement,
mirror installation and restart, equal-length supplementary-character
changes, length changes, reversed selections, and edits when there was no
active composition. `run-android-ime-jvm.sh` compiled the actual Kotlin
shell against Android API 35 and passed the three focused JVM suites.
The pinned engine was inspected, not run on this host. The JVM harness uses
recorded notifications and a test buffer, not the Android framework's
`Editable`, a device, or a physical keyboard.

## Horizontal key routing is a separate contract

The authored pinned `android_editor_horizontal_key_route_test.dart` passed.
When the app handles a left arrow, the mounted Android-policy editor keeps
its 4→10 selection. If the app ignores that key, Flutter's framework
shortcuts collapse the selection to offset 4.

The Android engine's `InputConnectionAdaptor.sendKeyEvent` offers a key to
the framework first. Its own fallback, tested by
`testSendKeyEvent_leftKeyExtendsSelectionLeft` and
`testSendKeyEvent_rightKeyExtendsSelectionRight`, instead moves the active
end while retaining the anchor. The two paths are not interchangeable.
The Flutter widget probe covers the first path, not Android's fallback or
JNI. Incular's Kotlin input connection currently handles horizontal arrows
before its Rust app sees them. A native comparison must preserve both
framework precedence and fallback semantics; simply changing Kotlin's
unconditional arrow handling would risk changing normal editor behavior.
No native comparison or extra registration credit is claimed yet.
