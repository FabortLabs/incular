# Flutter full editing-state channel

The exact pinned `services/text_input_test.dart:259` passed. Flutter
rejects the incoming range 2–3 for text of UTF-16 length 1 before
delivering it. The Rust fixture mounts and attaches a focused editor
containing `test3`, sends the actual JSON method, and confirms that
the typed error names the range start (2) and the text length (1).
The controller value, focus and outgoing edit state remain unchanged.
Both the active real ID and Flutter's debug-only -1 path are exercised.

Native controls preserve reversed selection order across an astral
character, convert composition to byte boundaries, reject partial
sentinels, malformed metadata and composing endpoints inside a
surrogate, and check stale client identity before decoding the state. Diagnostics
do not include the supplied editing text. A valid update uses the
existing platform-to-controller path, so it does not echo the same
state back to the host.

The byte-addressed editor represents Flutter's absent selection as a
collapsed end caret. The initial comparison only verified affinity and
directional wire types. The application of those flags is verified below.

## Retaining the visual edge through platform edits

The optional `TextInputClient.updateEditingState` adapter previously
discarded the supplied affinity and directional flag. It now commits both
with the UTF-8 selection and composing range in one controller change.
For the same text, collapsed status and selection start, Flutter keeps
the local visual edge instead of trusting an affinity-only change from
the platform. Otherwise it uses the incoming edge. Unrecognized string
values default to downstream, as in `TextEditingValue.fromJSON`.

The pinned authored `editor_platform_selection_affinity_test.dart`
sends the actual JSON channel messages to a focused editor. The native
tests reproduce both the ignored duplicate and a moved selection that
must use the new visual edge, preserve directional reverse selection
through an astral character, and verify no formatter for selection-only
changes, one formatter for the text change, no duplicate caret revision,
and no echo. The default native IME and delta adapter paths were not
changed. Four focused native targets passed 29 tests. This is authored
coverage and adds no upstream registration count.

## Physical keyboard selection callbacks

Without waiting for an IME JSON message, physical Right Arrow moves
the mounted editor from offset 2 to 3 and Shift+Right selects 3→4.
Both the pinned `editor_keyboard_selection_cause_test.dart` and retained
Rust dispatch report `Keyboard` once for each changed selection. Native
typed text replacing that range reports its resulting collapsed selection
as `Keyboard`; key release and direct controller setters do not add
notifications. The shared comparison does no selection snapshot work when no
callback is installed. Three focused native targets passed 27 tests.
No original registration count was added for the authored cases.

## Live interactive selection configuration

The pinned editable-text configuration test changes
`enableInteractiveSelection` from true to false on the mounted multiline
editor. The Rust regression verifies the same switch in the actual
keyboard command. It uses the same client ID, selection and text, does
not re-show or close the keyboard, and does not resend its unchanged
configuration on the next frame. All six focused native tests passed.

## View identity in mounted keyboard configuration

Pinned `widgets/editable_text_test.dart:1286`, “EditableText sends viewId
to config,” passes for view IDs 77 and 88. Incular's opt-in Flutter channel
now gets that ID from its host binding, not from a native window slot.
The native test starts with view 77, moves the same mounted editor to view
88, and checks the actual JSON `TextInput.setClient` configuration together
with the new multiline and selection policy. A separate runtime remains
on view 99.

A view-only update reissues configuration without changing the client's
ID, editor focus, selection, or keyboard visibility. A pending attachment
is not duplicated, and changing a view ID then reverting it before the
frame sends nothing. The default native path does not acquire a Flutter
ID. The test uses two retained runtimes and their protocol bindings, not
two OS window surfaces. Three focused native targets passed 14 tests.

## Collapsed UTF-16 editing origin

The pinned Flutter VM control
`reference-probes/test/full_input_utf16_interior_test.dart` delivers
whole editing values through the focused platform channel. A collapsed
offset between two surrogate code units survives. An affinity-only
update at that same raw origin keeps the current visual affinity and
does not notify again. Moving to a distinct UTF-16 offset that projects
to the same byte still changes the selection and trusts the incoming
affinity.

The mounted native control verifies all four updates, their programmatic
notifications, unchanged focus, and no redundant native IME editing
command. This control is authored supplemental evidence, not an additional
upstream registration.

Noncollapsed selection endpoints can also fall inside a surrogate pair.
The full-state channel stores the original oriented UTF-16 range and uses
a scalar-aligned covering range for the native editor. Reversing the range
keeps its direction; changing only a raw offset still changes the wire
selection even when both values use the same byte range. Host-originated
updates do not echo. Endpoints outside the text and invalid composing
boundaries remain typed errors. The pinned authored
`full_input_utf16_range_test.dart` verifies the same three wire
selections, unchanged focus and no equivalent-state echo.

## Repairing an unset selection from an attached input client

The authored pinned `editor_focused_unset_selection_test.dart`
observes the actual platform editing-state correction. On Android
an incoming unset selection collapses at the text end; the native
desktop select-all default instead selects the whole text. Composition
is retained only when the resulting selection fits inside its bounds.
A valid host caret is not changed or echoed. The runtime previously
projected the missing selection without normalizing its composition.

The repair happens after the formatter sees the incoming composing
range. The deferred-length case first accepts the sixth grapheme then
clears the incompatible range, matching the pinned mounted editor.
An existing accepted state returned by a rejecting formatter is left
intact. The retained-controller replacement path still publishes its
separate unset wire selection as before.

Pinned `widgets/editable_text_test.dart:12276` also passed. The native
fixture reaches the same active -1/-1 selection through a supported
retained controller replacement instead of the Flutter test subclass.
Real Android Delete down/up does not crash, lose focus, or delete from
the wrong location; an ordinary Delete after setting a caret still
edits. Forty-one focused native editing tests passed.

## Copying a selection that divides a surrogate pair

The pinned authored `editor_partial_utf16_copy_test.dart` measures
the actual platform-channel clipboard call. In `a😀b`, the raw
selection 2→4 and its reverse copy UTF-16 units `de00 0062`;
0→2 and its reverse copy `0061 d83d`. Whole-scalar and plain
ASCII controls are unchanged. Both Ctrl+C and toolbar Copy preserve
the text, exact selection and focus.

Before the fix Incular copied `😀b` for 2→4, including an unselected
half of the character. The controller now returns the selected raw
units, and a UTF-16 clipboard host can send them with
`FlutterClipboardCodec::set_data_utf16_request`. The Rust fixture
verifies the exact JSON output and a pinned Flutter codec control
decodes those same escape sequences back to the original code units.
Plain UTF-8 hosts replace only the unpaired unit with U+FFFD;
they cannot transport an invalid Unicode string. Ordinary selections
continue to use the existing UTF-8 path.

All 37 focused native tests and both pinned authored tests passed.
No original registration was credited, and Cut and Paste behavior
were not changed.

## Retired host clients after changing editors

A pinned authored test opens editor A and then B, and delivers A's
late whole editing state and Done action through the actual Flutter
text-input channel. Neither field changes, B keeps focus, and no
submission fires. B's current client can still edit and submit,
including a value ending in a surrogate pair.

The portable runtime now offers equivalent connection-scoped platform
events in addition to the existing ownerless desktop forms. It rejects
a retired client before altering editing state or handling an IME
action. The mounted native test exercises the same two-editor
handoff and confirms the active client still works. This verifies the
runtime boundary, not delivery from a real Android keyboard.

### Android mirror ownership

The Android embedding passes the configured client ID through JNI
and captures it when creating the input connection. Replacing or
restarting a connection retires its adapter and, before replacing
the text, separates the new editable buffer from any old reference.
Old adapters cannot mutate, submit, move selection, or use the
clipboard on behalf of the replacement editor. A state or action
that reaches Rust is still checked against the owning window's
current client. The ownerless desktop path is unchanged.

The pinned and native tests also keep B's live composing range when
A's old batch arrives. Native coverage checks the routed application
event and returning to A with a fresh ID. The pinned probe and
22 focused Rust tests passed. Kotlin 2.1.0 compiled against Android
API 35, the resulting JVM descriptors matched the JNI signatures,
and the Rust Android crate passed its ARM64 target check with
NDK r27c. This does not establish physical-device IME scheduling
or behavior.


### Browser queues and DOM attachment replacement

The real Chromium textarea probe queues an edit while editor A owns
the browser connection, then moves the mounted Wasm runtime's focus
to B before draining input. Before the fix, B's selected value was
replaced with `late`. The queue now tags synthesized key and IME
events with their text client, and the runtime settles pending focus
before deciding whether that client still owns the editor.

The browser uses a distinct hidden textarea for a new attachment ID
and removes the retired element's handlers. A delayed composition end
dispatched to A's old textarea cannot affect B. B still accepts regular
typing and its own completed composition. Read-only reconfiguration of
the same client retains its DOM element, focus, and selection policy.
The browser probe dispatches delayed events to the real DOM adapter; it
does not claim to reproduce the timing of a particular OS keyboard.

The unchanged authored stale-channel probe also passed on pinned
Flutter Web, and 23 focused Rust input and read-only cases passed.
The native window-route test checks both a retired and a current
queued IME event. These are authored results, separate from the
upstream registration count.
