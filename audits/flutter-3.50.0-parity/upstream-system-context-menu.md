# System text-context menu controller

## Controller ownership and platform commands

The pinned Flutter 3.50.0 `services/system_context_menu_controller_test.dart`
registrations compare against native `flutter350_system_context_menu`:
- :34 initial hidden state, exact logical target rects, duplicate show/hide
  suppression, rectangle updates, and ability to reshow after hiding.
- :128 inbound platform dismissal clears visibility, calls the system-hide
  handler exactly once, and does not issue a redundant outbound hide.
- :210, :248 one visible controller at a time, rejection of a second
  simultaneous distinct menu, and transfer of control after owner hide.
- :336 the ordered cut, copy, paste, select-all, and customized search-web
  title go on the wire. Identical items at the same target are a no-op;
  replacing the items at that target republishes the menu.
- :410 an empty item list is rejected before visibility or the wire changes.
  An additional native control checks the active text-input precondition.

Native tests decode the emitted JSON method bytes, including the channel,
method, rectangle and nil hide arguments. Built-in item IDs are unused by
the pinned iOS engine; the JSON preserves their numeric legacy field with
a placeholder rather than copying Dart object hashes. Custom actions have
separate opaque wire IDs.

The platform-service controller does not implement an iOS menu host.
Native errors use typed Rust results rather than Dart asserts.

## Action lifetime and late platform messages

The pinned :537, :590, :650, :703, :726, and :767 registrations passed.
Native tests obtain IDs from the emitted JSON, send actual platform
method bytes, and ensure only the intended action runs. Owner changes,
platform dismissal and explicit hide revoke old actions, an unknown ID
cannot invoke anything, and replacing an existing menu revokes its IDs.
IDs are opaque and not derived from Rust pointer addresses or Dart hashes.

Pinned :687 now pairs at the channel boundary. The exact original
returns normally, and an authored Flutter probe confirms the reply is
an `error` envelope with null details in a checked build. Incular's
`reply_to_platform_message` sends one equivalent envelope through its
real inbound messenger without aborting delivery or consuming other
platform services. The native test also rejects an unknown ID, invokes
the current action once, then leaves it untouched after hide. Direct
controller calls still return typed errors. The diagnostic wording is
runtime-specific. Release behavior is implemented from the pinned code;
the comparison ran in checked builds only. All 26 focused native menu
and receiver tests passed.

## Mounted editor defaults and selection rectangle

The exact pinned :459 registration passed. The native runtime pairs its
autofocused, right-aligned multiline editor and retains a real text input
connection. The platform command uses the default Cut, Copy, Paste, and
Select All items in that order, opens the controller, and does not shift
text focus. A control rejects menu requests without a focused editor.

The authored Ahem fixture verifies replayed rectangle geometry
to 0.002 logical pixels on both frameworks, with a translated, right-aligned
400-wide editor at (13, 17). A caret sends approximately
`(390, 17, 0, 10)`, a partial one-line selection sends
`(380, 17, 20, 10)`, and a multiline selection sends `(13, 17, 400, 20)`
in either selection direction. This uses the selection, not the visible
caret's painted width. The system and existing in-widget toolbars share
the four standard button gates. Legacy controls use the declared options;
modern controls account for selection and clipboard state.

No claim is made for actual UIKit display, automatic widget lifecycle,
additional platform-only actions, complex bidi/soft-wrap endpoint
resolution, or the other `widgets/system_context_menu_test.dart` cases.

## iOS selection actions and read-only eligibility

The exact pinned widget registration :1179 focused a writable iOS-mode
editor, selected `Hello` in `Hello world`, and checked the platform's
show message for Share. Incular now sends that built-in item after
Look Up and Search Web for the same focused, retained selection.
Selecting blanks, collapsing the selection, or obscuring the field
suppresses those actions. A native localization control checks that
the nearest application catalog can change the Share title instead of
sending a hard-coded label. The three optional catalog keys are
`widgets.look_up_button_label`, `widgets.search_web_button_label`, and
`widgets.share_button_label`, with Flutter's stock English defaults.

Both pinned iOS variants at :728 passed. The mounted editor's support
query combines iOS policy, inherited media capability, and writability
without needing focus. A capable iOS view cannot opt a read-only field
into the native menu. No actual UIKit presentation is claimed.

## System menu and iOS title diagnostics

Four pinned services originals pair. A new controller reports visible
false, callback present true, hidden by system false, and disposed
false in the prescribed order. Showing it updates visibility, system
dismissal sets the hidden flag, and showing it again clears that flag.
Disposal removes the visible menu once and prevents later shows.

Look Up, Search Web and Share each expose just their supplied title
as a diagnostic property. No custom callback or platform action is
invoked by collecting diagnostics. Fourteen focused native context-menu
tests passed.

## iOS item data and capability query

The twelve item representation, parser, and diagnostics registrations
at `widgets/system_context_menu_test.dart:558`–`:658` passed. The
native check sends all eight built-ins through the real system menu
controller and decodes its outbound method bytes. Copy, Cut, Paste,
Select All, and Live Text carry no title. Look Up, Search Web, and
Share preserve their title; the mounted-editor checks above supply the
default and translated titles through the actual localization path.
Live Text uses `captureTextFromCamera`, not a custom callback ID.
A typed test decoder recognizes that tag from the emitted data,
matching Flutter's test-only reader. The three diagnostic checks read
the title only; neither showing a menu nor invoking an action is
required to read its diagnostics.

The iOS :667 original and all six :695 variants also passed.
On a writable mounted editor, the native query reports false by
default and true only when the iOS target and inherited media
capability are both present. That query and the platform replays
do not require focus or claim to show UIKit on Linux.

## Eligible Live Text in a focused system menu

The authored `live_text_system_menu_defaults_test.dart` probe gets
the pinned Flutter framework's default items for a real iOS-mode
editor, sends them through its system-menu controller, and inspects
the outgoing platform method. A collapsed caret with the availability
mock enabled gives one `captureTextFromCamera` item without a title.
A selected word or unavailable capability omits it.

Incular's shared toolbar already included the eligible action but
dropped it during the final mapping into iOS menu items. The native
wire test reproduced that omission: `selectAll` was the final item
instead of `captureTextFromCamera`. It now verifies the camera item
when eligible, its absence for a selected word or removed capability,
and unchanged editor focus and selection. Showing the menu does not
invoke the editor's camera callback. This is an authored behavioral
comparison, not an additional counted Flutter registration or a claim
that UIKit or the camera was exercised on the Linux host.

## Explicit items and menu lifecycle

The remaining native-Linux compatible originals passed, including the
unsupported-device variants and all six positive-capability platform
variants. The browser-only :65 case is compared separately below.

- **:148:** The runtime now accepts the supplied list for a real focused
  editor. Copy, titled Share, and Live Text go out in exactly that order
  even when the automatic defaults would differ. Empty lists send
  nothing, and a nonempty request without a text input client errors.
- **:439:** An unrelated rebuild of the mounted focused editor retains
  its selection and controller. Requesting the unchanged menu does
  not issue a duplicate show.
- **:780/:979:** Copy and two custom items keep their display order and
  distinct opaque IDs. Inbound platform method bytes invoke the
  nominated action only.
- **:907/:1054:** Two mounted editors publish separate selection
  rectangles and custom actions. The platform's separate dismiss
  message clears the active owner and invalidates its callbacks;
  IDs from the first field cannot dispatch into the second.
- **:113/:227/:478** remain partial. The separate Flutter widget
  can mount with a supplied item list, including an empty one, and
  coordinates the identities of multiple widget instances. Incular
  has a runtime-owned toolbar for the focused editor and lower-level
  explicit commands, not that standalone widget lifecycle.
- **:295** remains partial for the separate mounted toolbar widget.
  The original iOS variant passed unchanged. The checked native editor
  now resolves a requested default title for explicitly chosen Look Up,
  Search Web, and Share items against the mounted field's localizations.
  In the English test, the observed wire list is Copy (no title key)
  followed by Share (title "Share"), like the original. A French
  control proves that ordered defaults come from the closest catalog,
  an explicit empty title stays empty, and showing and hiding does not
  move focus or change the selection or input connection.
- **:35/:750** now compare a real checked activation; see
  [native editor capability guard](#native-editor-capability-guard).

The protocols were replayed on Linux; these are not actual UIKit
rendering or gesture tests.


## Automatic selection anchor updates

The exact pinned original `:375` passed in iOS mode. Incular's mounted
runtime now opens its focused editor toolbar once and observes the
current editing controller while it is open. A controller change
requests a frame and updates the platform command from the laid-out
selection, not from the original caret. The native regression
reproduced both a missing second command and a missing frame request.

The matching native fixture mounts and taps a real editable field. It
decodes one show with width zero, changes the selection to offsets 4–7
without asking to show again, then decodes one updated show with
positive width. The field retains its focus and text input connection.
An unchanged frame sends nothing. Inbound system dismissal does not
echo a hide or allow the next selection to reopen the menu. Hiding the
toolbar or removing the editor sends one hide. Both pinned originals
(`:375` and neighboring `:439`) and 38 focused native tests passed.
This checks Linux runtime and platform bytes, not UIKit presentation.

## Native editor capability guard

All six named :35 platform expansions and the separate :750 regression
passed unchanged. The checked native entry point rejects a mounted
focused editor with an unsupported platform or effective MediaQuery
capability before sending any command or taking menu ownership. Both
default and explicit-item requests preserve the focus and selection.
A supported iOS-host fixture emits the exact explicit items and title
once; an empty list does not claim ownership, a duplicate sends nothing,
and a request with no live text client remains a distinct error.

Both cases are paired mismatches: the Rust editor-facing request
returns a typed error instead of building a Flutter widget that
asserts. The lower-level channel builder remains usable for protocol
replay. These are 28 Linux protocol and mounted runtime tests, not
actual UIKit or browser integration.


## Browser-hosted iOS does not open a native menu

The unchanged web-only :65 case passed in Chromium with the pinned
Flutter SDK. Even after its browser context menu is disabled, an
attempt to use the native iOS menu widget raises an assertion.

An Incular runtime configured for browser text input previously
accepted the native menu if the mounted editor advertised iOS and a
capable MediaQuery. The checked request now rejects the browser
contract before it claims a menu or issues a platform command. The
native control verifies that the same editor becomes eligible when
returned to a native iOS policy. Focus, selection and the active
text client stay intact on rejection. The paired case is a diagnostic
difference: Flutter asserts during widget construction, while
Incular returns typed `Unsupported`.

```sh
CHROME_EXECUTABLE=/path/to/chrome-headless-shell \
  bash audits/flutter-3.50.0-parity/run-reference-linux.sh web-system-context-menu \
  widgets/system_context_menu_test.dart 'asserts when built on web (variant: TargetPlatform.iOS)'
```

The Wasm fixture in Chromium also rejects a capability advertised by
the mounted iOS-policy editor, retaining focus, selection and keyboard
client with no system-menu command. Its neighboring real textarea,
context-menu clipboard, and retired-client cases passed unchanged.
All 24 focused Linux runtime checks passed; no UIKit presentation
is claimed.

### Switching an idle editor to the browser host contract

A native-only lifecycle control opens the iOS menu and settles all
pending frame work first. Switching the same mounted editor to browser
input previously queued no dismissal until some unrelated frame
arrived. The mode setter now queues one hide immediately for the native
host and marks delivery work. Neither focus, selection nor the keyboard
client changes. A second identical switch and later selection updates
send nothing. Switching back does not reopen the old menu, but a new
explicit request works. All 25 focused Linux runtime checks passed.
