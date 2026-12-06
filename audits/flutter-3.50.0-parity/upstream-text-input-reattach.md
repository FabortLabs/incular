# Host requests the existing text-input connection

Pinned originals `services/text_input_test.dart:205` and `:226` both
pass. Flutter only handles a replay while a connection is active. It
resends the same client ID and configuration, followed by the current
editing value; it does not show the keyboard again. Despite its name,
the second test supplies a non-null, empty `TextEditingValue`. The
generic native controls counterpart replays the same ID and the exact
empty JSON state, including `-1` at all four unset offsets. It emits no
show request. The separate normalized native editor can still represent
an empty selection as a caret at 0 and no composition as `None`.

An authored pinned probe and its native counterpart use a live client
whose value differs from the last published snapshot. Both replay the
original attachment configuration, even after an update, then read the
live value. An explicitly absent value sends only the attachment, and an
inactive connection sends nothing. All 19 focused controls tests passed.

Incular previously had no event by which the host could request this.
`PlatformEvent::RequestExistingTextInputState` now emits one
`SetClient` carrying both pieces of data (the Incular command already
combines them) without a `Show`. The focused Runtime tests verify both
original text cases, that no client means no reply, and that a
programmatic edit made since the last frame is replayed with its
reversed selection and composing range. The idle following frame does
not resend the value. This is verified at the normalized host boundary;
native adapters' behavior upon OS-specific reconnects was not tested.

## Host closes the connection and requests focus again

Four original `widgets/editable_text_test.dart` registrations pair at
the runtime/host boundary, with one partial because automatic keep-alive
lifecycle is not yet paired. Closing the current host connection also
ends the editor's focus. It does not submit, complete editing, change
committed text, or send Hide/Clear back to a host that already closed
the connection. An eligible mounted editor can regain focus on a
matching host request, including a retained Offstage editor. An
unmounted or no-longer-eligible editor cannot.

Client identity now denotes a **single attachment**, separate from the
element identity used for mounted autofill tags. Refocusing assigns a
fresh ID, so delayed close and focus messages cannot disturb the same
editor's new connection or a different focused field. The existing
state-resend path still reuses the current attachment. Both the optional
Flutter JSON adapter and the normalized host-close event were exercised.
This does not imply that each operating system's default adapter
generates these events for the same native interactions.

Five pinned Flutter and 32 targeted Rust cases passed, including
autofill, editing/IME gating, and client-state replay controls.

## Reopened connections after a tap or viewport eviction

The lazy-list original pairs. Once the host closes the connection, the
unfocused row can be evicted. Neither its old element ID nor the old host
connection can refocus it, even after it remounts. A direct focus request
for the new mounted editor succeeds and attaches a fresh client without
losing the draft.

Both tap-to-reopen originals ran. Incular matches the active input
client, focus, and editing-value transitions, but does not yet claim
Flutter's focus-driven automatic keep-alive policy. Flutter's
second-field fixture also shares one FocusNode between both fields;
the native control uses separate retained focus nodes and a shared
editing controller. These two cases and the previous close case that
asserts `wantKeepAlive` are therefore partial. Three pinned Flutter and
seven targeted Rust cases passed.

## Automatic keep-alive follows editor focus

The pinned authored Flutter control keeps the same editor state
and primary focus when its lazy row leaves the viewport cache. When the
host closes input, that row can be evicted without submitting, echoing
a host command, or changing the draft. Incular now routes a focused
editor's automatic retention through the materialized sliver ancestry.
It releases only that automatic request; an explicit KeepAlive
continues to retain the row. A non-editor lazy focus target still
detaches as before. The authored Flutter probe and 16 targeted Rust
cases passed.

Together with the close and native tap controls above, this completes
the single-editor close and reopen cases. The other-field original also requires a shared FocusNode across two
fields; the targeted comparison is below.
The original that inserts a large item before a kept keyed editor
passed on Flutter only; keyed remapping plus offscreen repaint is still
a distinct comparison.

## Shared focus keeps both editor rows alive

Pinned `widgets/editable_text_test.dart:2445` now pairs. The runtime
uses the same FocusNode and editing controller for two real fields in
a scrolling scope. A tap on the first attaches a Text client and
sends the new draft. The host closes silently; tapping the other
field attaches a fresh Phone client and delivers the next edit.
Stale client messages cannot affect the replacement.

The pinned authored `shared_focus_editor_connection_test.dart` proves
both already mounted editors retain their identities outside a
zero-extent cache while their shared node is focused. It also covers a
second editor first mounted during the existing focus. Native had
retained only the active target. The hosted focus chain now retains
the other live observers' rows without attaching another input client
or painting a second active caret. Clearing focus releases both
automatic holds. The single-node path does not scan all editors.
The two authored Flutter cases and sixteen focused runtime tests
passed.

## Keyed editor rebuild with skipped layout

The previously open `editable_text_test.dart:2514` now pairs. The
pinned original and an additional Flutter control insert 6,000 px of
content before a focused keyed editor while changing alignment and
cursor visibility. The editor keeps its original state and focus
without changing the scroll offset or draft. The native regression
also checks the same input attachment persists and right alignment
takes effect when the editor returns to view.

Explicit ListView children now resolve a kept key's new index on
delegate replacement. The key map is built only if a kept keyed child
actually needs lookup. Both fixed and measured row paths carry the
automatic retention request only to the matching widget. The original
Flutter case, one authored Flutter case, and 18 focused Rust cases
passed. Builder callbacks for arbitrary lazy data remaps are separate.

## Lazy ListView key and item index lookups

The pinned `list_view_test.dart:81,115` originals pair for builder and
separated lists. The supplied callback receives the previous live key
when the delegate is replaced, even when the row is not kept alive and
the callback returns no new index. It does not run on initial layout
or normal scrolling. Native callbacks use the immutable keyed widget's
original key. The compatibility child-index hook counts separators;
the item-index hook maps item indices to the even child slots.

An authored Flutter control moves a focused editor from item 0 to 90
while the viewport stays at zero. The callback preserves its state,
text, and focus even though it now needs to park outside the viewport.
Closing the host connection releases the kept row. Both originals,
the authored control, and 20 focused Rust tests passed. This does not
claim that all sliver classes expose these ListView hooks.

## Do not replay composing ranges after blur

Two authored Flutter cases pair. A keyboard close or ordinary focus
transfer ends the old composing range without changing text or the
caret. When the same draft controller is shared with a phone field,
its fresh client receives the existing draft and an empty composing
range. Closing an already-retired client stays silent.

Incular previously cleared only native preedit overlays, leaving an
IME range supplied as part of a whole editing state active. Blur now
clears that committed controller range before taking the next client
snapshot. Composing-only operations preserve an unset selection and
do not notify when there was nothing to clear. Twenty runtime/host
tests and ten controller/state tests passed; these authored cases
do not add pinned registrations. The shared-FocusNode fixture above
still has a separate ownership difference.

## Moving outside composition

Pinned `widgets/editable_text_test.dart:11647,11670,11719` pass. The
controller formerly kept composition even when the caret or selection
left it. A moved or explicitly assigned selection now preserves the
range only when both endpoints are inside it, including exact
boundaries and backward selections. Moving outside changes neither
the text nor the selected offsets.

Native checks preserve all pinned inside/before/after positions, add
backward and partially overlapping selections, and verify the same
mounted client receives its updated selection and composing range
without a new attachment or keyboard show. Thirteen focused text
tests and 21 runtime/host tests passed.

## Keyboard close restores scope focus

An authored Flutter control focuses two editors successively in one
scope, then closes the second client's keyboard. The nearest scope
itself takes primary focus, its child history is cleared, and neither
editor becomes active. No hide or clear command is echoed. Requesting
focus again attaches the first editor to a fresh client with its own
draft. Previously Incular cleared primary focus entirely even with a
mounted scope. The native scope counterpart plus 19 focused lifecycle
and focus-scope tests passed. The scope test is authored.

## Platform lifecycle requests and the focused editor

The three services originals at :777, :799, and :826 ran successfully.
The generic `FlutterTextInputControls` counterpart sends the same JSON
method calls to an attached recording client. The closure notification
does not unilaterally detach that client. A client can explicitly
acknowledge a host closure without sending clear or hide, and the host
can request focus from that same client before or after the acknowledgement.
Focus requests propagate the client's boolean result without implying
that it reattached. Superseded IDs do not dispatch to the replacement.
All 14 focused native controls tests passed.

The authored pinned mounted-editor control and all 11 focused Incular
tests pass. While already focused, the mounted editor declines the
request without a second attach or show. Closing leaves the committed
text unchanged and sends neither submit nor completion. The eligible
editor can subsequently refocus with a fresh client ID, and the old ID
cannot refocus or close that new connection. Flutter can also refresh
its caret geometry during the active frame; the control distinguishes
that from a connection or visibility change.

The services selector-delivery original :876 is described below.

## Native editing selector batches

The pinned Flutter selector table now routes supported commands to
the existing editing, scroll, dismissal, and focus actions. A message
must come from the active input attachment. The full payload must
contain strings before any edit is applied; unknown names are ignored
by a mounted editor, as in Flutter. A Tab focus change cannot cause
a batch sent by the previous client to edit the new field.

The authored pinned and native mounted-editor comparisons apply the
same ordered sequence to `AB😀C`: move left, ignore an unknown
selector, delete the whole emoji, and extend by one character to
select C. A final backspace leaves `AB`, and a stale client cannot
edit it. All 17 focused lifecycle/private-command tests passed.
The original :876 passes. The native generic controls test registers a
recording client and sends the same JSON selectors `selector1` and
`selector2`. Both are delivered in order, even though neither names
a supported editing intent. A stale sender and an invalid selector
array do not dispatch any callback. All 17 focused controls tests passed.

A second authored reference control starts with two mounted editors.
Tab from A focuses B on a new client ID. An old A message cannot
move focus; Backtab from B returns to A with a third client ID.
Both values remain unchanged. All 13 focused native lifecycle cases
and both pinned authored selector controls passed. No new original
registration credit accompanies this control.

## Host selection toolbar

The pinned services :1078 fake-client registration ran. A mounted
native editor now handles `showToolbar` from the active attachment
without synthesizing a pointer gesture or changing selection. It
shows the configured toolbar once and ignores a stale sender or
repeated request. The authored pinned mounted-editor control and
all four native toolbar tests passed. The native generic controls
counterpart also delivers one callback directly to the recording client
for the exact `[1, 0, 1]` message. The trailing arguments are ignored
and no selection, attachment or keyboard action is synthesized. The
mounted adapter does not alter browser context-menu ownership.

## Reparenting a focused editor and swapping its controller

Pinned :448 passes. The neutral native test starts with a focused
read-only editor, moves the globally keyed field under a new fractional
translation and changes it to writable with a replacement controller.
The frame opens the writable input client without throwing or losing
focus. Typing updates the replacement controller, not its former owner.
The native adapter can keep a read-only client for geometry and focus;
the assertion is about the writable attachment after reparenting.

Pinned :10368 also passes. The native same-renderer test observes one
native edit update per replacement, no new client or duplicate follow-up,
and passes the full `new text` and `new new text` past a six-character
user-edit formatter. The controller's logical selection stays unset.
The generic native command exposes a usable caret offset. The signed
wire behavior and size/transform are covered by the later section below.
All six focused native controller tests passed.


## Flutter wire snapshots from the mounted editor

Pinned :4643 and :10368 now pair. The opt-in Flutter host binds the
runtime's active client ID and publishes the laid-out editor directly
through the existing text input controls. A replaced controller sends
`Wobble` with signed selection/composing bounds of -1, downstream
affinity and an unset direction flag. The measured 800×14 editor's
column-major matrix translates it to (0, 293). Moving the same editor
to the top sends geometry alone. No unchanged snapshot is resent.

Each :10368 swap sends exactly one complete wire value without applying
the six-character formatter to programmatic content; no reattachment or
follow-up is fabricated. The native IME's usable caret offset remains
unchanged as a separate contract. Controls refuse stale attachment IDs
and remember incoming platform values to avoid echoing identical state
back to the host. All 37 focused native controls, wire error, runtime
input and mounted autofill checks passed.

## Controller listeners publish only the final edit

Pinned :10290, :10322 and :10349 pair. Through the mounted Flutter
bridge, a native full-value edit and a direct user replacement both
apply the six-character formatter, the controller listener, the
application's change callback and then the listener again. Only the
final `remote listener onChanged listener` value with its collapsed
caret gets an editing-state message. Receiving that value back does
not produce a second message. A programmatic text change bypasses the
formatter and change callback and sends one full value ending in
`listener`. The native assertions compare the complete wire value.

Pinned :11115 pairs through the mounted editable delegate. It receives
`1` and `12` without focus, and the reentrant controller listener sets
the text and then the caret separately. The final value is `5.5555`
with selection collapsed at 6, with no focus or keyboard request.
This path shares the whole-value editing transaction with attached
input, but does not replace another editor's published host state.
An additional check verifies that read-only targets follow the
platform's input-connection policy and never accept replacement text.
The unchanged upstream case and all 25 native full-input checks passed.

## Clear and empty text updates

Pinned :10977 and :11013 pair. Setting the controller text to an
empty string removes the previous three dots from the retained paint
without acquiring focus. After a real tap, an incoming host edit
produces no echo, then explicit Clear sends exactly one empty wire
value with a valid caret at zero and no composing range. An unchanged
frame sends no further message.

A separate native regression found that unmounted Clear left the
selection unset. It now sets a valid caret at zero and clears
composition even without a focused editor; assigning the empty
string through the text setter still leaves an unfocused selection
unset. All 42 focused controller, copied-value, runtime input and
undo checks passed.

## A direct update cannot replace the element's type

The controller reparenting audit exposed a debug panic in the Incular
public scheduling API when a mounted TextField itself was replaced by
a wrapper. Flutter's element update also requires a compatible type;
its normal parent reconciliation performs the replacement. A direct
Incular update now rejects this misuse with a configuration error
before touching queued work or retained state. The regression checks
both the queued and immediate APIs, then types into the same original
editor without losing focus. A stable parent still allows reparenting.
All 18 targeted scheduler, focus and controller cases passed.

## Corrected input and a retired client

Pinned :10812 and :10894 pair. Submitting the same rejected host value
twice produces the corrected `Flutter is the best!` value and caret
offset 20 once for each packet. Publishing again without another packet
does not resend it. In the separate blur scenario the valid host value
does not echo; closing the retired client sends Flutter's clear then
deferred hide. Repeating the value after blur emits nothing and does not
reopen the keyboard or reacquire focus. All 15 focused native input
checks passed.

## Keyboard show after the next editor's initial state

Pinned `widgets/editable_text_test.dart:10466` passed. Two mounted
native editors are actually tapped in sequence. The new client
carries its own editing value before the native Show command.
The optional Flutter host now has a single ordered show operation:
after closing and attaching the new client, it publishes editor
size and transform, marked-text rectangle, style, and editing
state before Show, then requests eligible autofill and sends
the caret rectangle. The native test checks the exact nine-method
wire sequence and confirms the second field's text is not the first.

An old client cannot request a show, the delayed hide cannot
dismiss the replacement, and re-showing the same attachment does
not replay its initial geometry or style. This is a real retained
runtime and mock Flutter host, not an Android keyboard driver run.
The focused runtime channel, style and lifecycle targets passed.

### Editor size and transform at keyboard show

Pinned :6174, :6216 and :6344 passed. A tightly constrained editor
sends 800×600 and the identity matrix. Switching from a 14 px editor
to a ten-line 140 px editor at y=214 and back sends each client its
own exact size and matrix. A retained editor translated by (10,20)
sends the updated matrix without repeating its editing state.

The 14/140 px fixtures use the extracted pinned FlutterTest font,
not the host's default metrics; all 18 focused geometry, style and
platform control tests ran with that font.

### Live composing geometry and degenerate transforms

Pinned :6720, :6758 and :6779 passed. With no marked range, showing
the keyboard sends the narrow caret rectangle at offset zero. A
subsequently composed ten-character range replaces it with actual
laid-out text bounds. The periodic rectangle publisher skips the
identical next frame without reopening the client or emitting new
commands. A programmatically focused editor inside a zero-size
FittedBox still sends finite composing geometry. All 16 focused
native runtime and platform cases passed.

## Composition-only frames and late metrics

Pinned `widgets/editable_text_test.dart:17235,17259` both passed.
The mounted native editor disables its cursor and tickers and is isolated
behind a repaint boundary. Moving its parent composition to x = 42
publishes exactly one size/transform update for the same client after
the very next frame. No editor pulse or extra frame supplies the update.

A second native test removes a focused editor, confirms the native client
was cleared, and then delivers both window metrics and a larger keyboard
inset. The next frame has no focus, no reopened input connection, and no
wire update for the old client. All five focused native geometry tests
passed.

## Partial grapheme selections

Pinned `widgets/editable_text_test.dart:17194` passes. The mounted
native fixture enters `12345` first, then applies the local user edit
with keyboard cause and exactly UTF-16 selection 0→1 inside the first
surrogate pair of `👨‍👩‍👦`. The two-line, right-aligned editor retains
focus, lays out and paints the glyph, and builds both visible
selection handles with finite coordinates. The selection callback
sees the keyboard cause and the controller already exposes the exact
wire offsets. The test uses a neutral handle builder, not Material
widgets or artwork. All 35 targeted native editor tests passed.

The host-input companion test accepts the same range without echoing
it back. It also checks the 0→2 update (same native byte range) and
reverse 1→0 update. Native layout and editing receive a scalar-safe
covering range; the Flutter wire and explicit user API retain the
UTF-16 endpoints.

## A retained editor covered by another route

The original at `widgets/editable_text_test.dart:2165` is explicitly
skipped by Flutter, so it is not counted as paired. An authored pinned
probe removes the Material scaffolding but keeps the mounted editor,
host connection close, and actual navigator push. In
`editor_hidden_route_reattach_test.dart` Flutter returns true and the
covered editor actually becomes primary focus and attaches a text
client after a frame, even though its route is still not current.
It stays focused when the cover is popped.

The native mounted Navigator/RouteOutlet test keeps the same editor
element while it is covered and checks that the host's refocus request
is refused without sending new keyboard commands. Popping the cover
does not invent a focus request. The next real host request refocuses
that same editor, restores its text, and creates a fresh connection.
The authored Flutter observation and all six focused native route tests
passed. The native guard is kept rather than copying a skipped behavior.

## A plain empty editor has no chrome when focus changes

The authored pinned probe uses an undecorated EditableText in a neutral
TapRegionSurface. A mouse click attaches one text-input client and paints
only a 2×12 red caret at (16, 19) in a 96×64 capture. The unfocused and
outside-click frames are entirely white. There is no border, fill, or
extra line from the editor in any frame.

The native wgpu capture originally placed the same caret seven pixels
lower, vertically centering the raw editor inside a 28 px slot. Now the
raw editor starts at its top padding. The shared content origin also
drives hit testing, text-input caret rectangles, and selection geometry,
so those paths follow the paint. Existing styled fields opt into their
previous single-line centering; the explicit control still paints at
(16, 26) and reports that same host caret rectangle. Both native modes
attach on an actual mouse click, detach on an outside mouse click, and
assert every captured pixel. Toggling the native alignment policy while
focused moves the caret and host rectangle without replacing the editor
or reconnecting the input client. No upstream registration was added.
