# Auxiliary windows and Flutter controller boundaries

All remaining original registrations in Flutter's
`widgets/windowing_test.dart` ran on the pinned SDK. The native test
opens four independent side views through the actual application
window registry and adapter creation commands. It does not substitute
a Flutter subtype with a test-only Rust enum.

## Common window state

Each side view resolves its own retained window ID and its own
optionally-present scope. The required and optional readers agree on
title, content size, activation, min/max/fullscreen, and destruction.
Content size starts at zero before the host publishes metrics. Titles
are explicit: the two empty-title configurations remain empty. A
metrics acknowledgment for one side view produces a real logical
72 × 50 viewport for that window alone. A native focus acknowledgment
activates that same window; closing it does not update a sibling.

Flutter supplies separate regular, dialog, tooltip, popup, and
satellite controller classes. Incular windows carry the same choice as
`WindowOptions::kind` (`WindowKind::{Regular, Dialog, Tooltip, Popup,
Satellite}`), which the scope reports and the desktop host styles:
popups and tooltips are borderless and fixed-size, and a tooltip floats
above its owner and opens without focus. Mounting a dialog (:467) or
satellite (:2248) window builds its content in its own native window.
Some pinned stub controllers are already activated; the native scope
reports the activation its host confirms.

## Disabled windowing and missing scope

A standalone native anchor on an unsupported host retains its local
child, reports typed `AuxiliaryViewError::Unsupported`, and never
mounts or allocates a side view. A required `WindowScope.of` lookup
outside a native window fails with an explicit diagnostic; the optional
lookup returns no snapshot. Flutter's global experimental feature
switch instead throws an `UnsupportedError` even at the required
lookup and at the class-specific constructors. That distinction is
recorded as a mismatch where it was exercised.

`WindowRegistry` is the counterpart of Flutter's `WindowingOwner`: a
widget reads it with `WindowRegistry::of` and opens a window of any kind
with it. Without a native host there is no registry, and on a host that
cannot place a kind of window `open` returns
`WindowOpenError::Unsupported`. Flutter's default owner exists even
while windowing is off and throws `UnsupportedError` from
`createWindowController` and `createDialogWindowController`.
`WindowRegistry::default()` is that owner: it exists without a native
host, `open` returns `WindowOpenError::Unsupported` for a regular window
and for a dialog, and it still lists no window afterwards. The native
test `the_default_registry_exists_without_windowing_and_opens_nothing`
checks all three, so :341 matches, and :346 and :354 match under the
[error-shape decision](upstream-error-shape.md).
`crates/incular-runtime/tests/flutter350_window_controllers.rs` covers
these, along with ownership, modality, placement and close vetoes.
`harness/windows` checks the same behavior on real native windows.

The original native scope tests separately cover regular windows,
hosted metrics and a confirmed destruction notification in
[upstream-native-window-scope.md](upstream-native-window-scope.md).


## Required and optional auxiliary scope identity

The eight unchanged registrations :496/:516/:536/:556 and
:598/:618/:640/:660 passed. Flutter's required and optional getters
return its corresponding dialog, tooltip, popup or satellite controller.
This is a type contract, not evidence that a regular window may
substitute for each specialized controller.

Four actual side-window records are created through application host
requests, one per kind, and the host receives a create command with
that kind. Each attached subtree resolves its own live window ID and
equal required/optional scope snapshots, and `WindowScope::kind_of`
and `maybe_kind_of` report its own `Dialog`, `Tooltip`, `Popup` or
`Satellite` kind, the counterpart of Flutter's controller type.
Ownership, individual metrics, focus acknowledgment and close are
tracked against that same ID rather than the parent's ID. An unhosted
lookup does not invent a view. All eight registrations match
(`flutter350_window_kinds`).

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
prefix='Windowing isWindowingEnabled is true'
for getter in of maybeOf; do
  bash "$r" upstream widgets/windowing_test.dart \
    "$prefix Can access WindowScope.$getter for dialog windows" \
    "$prefix Can access WindowScope.$getter for tooltip windows" \
    "$prefix Can access WindowScope.$getter for popup windows" \
    "$prefix Can access WindowScope.$getter for satellite windows"
done
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_auxiliary_window_scope --test flutter350_view_anchor_native_host \
  -- --test-threads=1
```


## Auxiliary activation defaults

All eight required/optional references passed unchanged. Flutter's
stub dialog, popup and satellite controllers initially report true.
Its tooltip controller reports false in both getters.

Incular's scopes report the activation their native host confirms.
With focus confirmed for each side window, the dialog, popup and
satellite scopes report true from both getters, and only that window's
readers rebuild. A tooltip window cannot activate: it opens without
focus, ignores focus requests from its content, and reports false
even when a host reports focus anyway, without rebuilding its readers.
The focused runtime tests also check that a request alone does not set
activation, that blur does not discard the independent retained focus
of the parent, and that hide/minimize and restore respect the latest
actual host state. All eight registrations match.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
prefix='Windowing isWindowingEnabled is true'
for getter in isActivatedOf maybeIsActivatedOf; do
  bash "$r" upstream widgets/windowing_test.dart \
    "$prefix Can access WindowScope.$getter for dialog windows" \
    "$prefix Can access WindowScope.$getter for tooltip windows" \
    "$prefix Can access WindowScope.$getter for popup windows" \
    "$prefix Can access WindowScope.$getter for satellite windows"
done
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_auxiliary_window_scope --test flutter350_view_anchor_native_host \
  --test flutter350_window_scope -- --test-threads=1
```

## Auxiliary destruction defaults

The eight unchanged Flutter registrations at :2003/:2025/:2047/:2069
and :2113/:2135/:2157/:2179 all passed. A newly hosted dialog, tooltip,
popup or satellite returns present false from both destruction getters.
The paired Incular scopes also return false from the required and
optional getters while attached. Seventeen focused native tests
passed; closure detaches the correct scope only after host
acknowledgment and does not destroy its siblings. This pairs the
observed boolean behavior, not the independently compared specialized
window controller types.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
prefix='Windowing isWindowingEnabled is true'
for getter in isDestroyedOf maybeIsDestroyedOf; do
  bash "$r" upstream widgets/windowing_test.dart \
    "$prefix Can access WindowScope.$getter for dialog windows" \
    "$prefix Can access WindowScope.$getter for tooltip windows" \
    "$prefix Can access WindowScope.$getter for popup windows" \
    "$prefix Can access WindowScope.$getter for satellite windows"
done
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_auxiliary_window_scope --test flutter350_view_anchor_native_host \
  --test flutter350_window_scope -- --test-threads=1
```

## Auxiliary window title reads

Eight unchanged pinned auxiliary-window title registrations passed:
:924, :944, :966, :986 and :1030, :1052, :1074, :1096. The required
and optional Flutter getters expose the dialog and satellite titles,
and produce an empty but present string for the tooltip and popup.
Four actual Incular auxiliary-window records report the same strings
through their mounted required and optional readers; the empty title
never becomes an absent scope.

The focused native test also sends title operations for one auxiliary
window. Updating and then clearing its title emits exactly one
command per change for that window ID. Only the intended view
rebuilds, and both readers still agree after clearing the title.
All 18 focused native checks passed. This pairs title value behavior,
not the separately documented specialized controller type contract.

## Auxiliary window mode reads

All 22 unchanged pinned auxiliary-window mode registrations passed.
The required getters return false at mount; the optional getters
return a present false. This covers six minimized cases for dialog,
tooltip and popup windows and eight each for maximized and fullscreen,
including the satellite window. There is no satellite minimized
registration in this group.

The same mounted native readers return those values in four actual
application-owned auxiliary views. Host-state events then set and
clear each covered mode independently. Only the intended window's
scope rebuilds, all three flags are checked after each update, and
repeating the same acknowledged state produces no rebuild. Eighteen
focused native checks passed. These pair the getter behavior, not
Flutter's specialized controller types or physical window-manager
capabilities.

## Auxiliary window content size reads

The eight unchanged pinned auxiliary-window size registrations passed
(:704, :726, :748, :770 and :814, :836, :858, :880). Both required and
optional getters expose a present zero size before metrics. The actual
four mounted native auxiliary views return those same values, not
their creation options and not an absent optional result.

The native test also feeds each window a different acknowledged
physical size and scale. Only its scope reader rebuilds, and the
required and optional getters agree on the resulting logical size,
including 98.5 × 60.5 and 177.5 × 105. Those values come from the host
measurements, not the frame constraints used by the test. A different
DPI with unchanged logical dimensions does not republish the size.
All 18 focused native checks passed. This pairs the size value
behavior, not the separately compared controller subtype API.
