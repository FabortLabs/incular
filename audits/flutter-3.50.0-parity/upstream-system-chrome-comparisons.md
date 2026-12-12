# System chrome

Flutter reference: pinned Flutter 3.50.0 checkout.

## System UI overlay style values

Five exact `services/system_chrome_test.dart` registrations (:235, :250,
:289, :312, :331) pair eight unset fields, populated diagnostics and their
ordering, equality/hash relations, and copy overrides. Tests compare sRGB
components and diagnostic field labels, not the numeric debug identifier
or exact hashes across runtimes. Rust also checks explicit false overrides.
Eight focused Rust tests and five Flutter originals passed. This value slice
does not verify native bar drawing or non-sRGB colors.

## Detach resets the delivery cache

The exact `services/system_chrome_test.dart:363` case pairs the sequence
at the host boundary: one initial delivery, no duplicate while attached,
and a new delivery of the same style after detachment and a new request.
The mobile adapter invalidates the delivered-value cache on surface loss
and replacement. Another Rust control verifies that a queued request
survives invalidation. Five focused runtime tests, five headless mobile
engine tests, and the exact Flutter original passed. No physical device
bar rendering was tested.

## Imperative delivery and remaining platform commands

Pinned :14 verifies one deferred light-style delivery after dark,
complete nullable payload, no duplicate, and a two-field contrast
override. The corresponding Rust test checks all eight typed fields
and the drain order. Runtime now requests a frame for a new style
on an otherwise idle root, which it previously did not. Repeating an
already delivered style leaves the root idle, and replacing a pending
change with the delivered style does not issue a redundant draw command.
This is partial because Flutter uses a microtask and a serialized
method call; Incular's host drains a typed value in its update.

The eight other selected originals (:88, :111, :136, :154, :174,
:189, :215, :393) passed only on Flutter. The orientation lock,
application-switcher metadata, overlay mode/manual overlay list,
visibility callback registration, and returned platform-error callback
have no corresponding Runtime service in this checkout. A fullscreen
window is not a substitute for a platform overlay policy, and successful
typed delivery does not verify the asynchronous error callback.

Ten focused Rust runtime controls passed. No native bar pixels, Android
phone, or iOS view controller were exercised.

## System chrome JSON commands

Seven previously open originals now pair: `:88, :111, :136,
:154, :174, :189, :215`. The service sends one JSON command to
flutter/platform with the ordered orientation enum strings,
nullable task-switcher metadata and unsigned ARGB, or the
specific mode/overlay arguments. Missing optional-platform plugins
complete successfully. A manual mode with an absent overlay list
is rejected before transport; an empty but supplied list is legal.
Clearing the visibility callback sends nothing; installing one
sends the one listener-registration command.

Native controls also decode real inbound visibility messages,
check both booleans and a malformed payload, and make sure a
removed callback no longer sees messages. All 19 selected native
checks passed. These are host messages, not proof of OS-level
orientation or bar drawing. Deferred overlay style and its
error-reporting original `:393` are separate from this command set.

## Deferred style messages and failure reports

Pinned `:393` pairs. The service dispatches the exact platform JSON
method, waits for a deferred error envelope, then reports one typed
PlatformException with its original message and the context
"while setting the system UI overlay style". No report occurs while
the reply is still pending. Repeating the attempted style does not
send or report again, as on Flutter.

Pinned :14 now pairs at the scheduled wire boundary. The setter
enqueues one task on the embedder's microtask queue, emits nothing
before it runs, sends the exact eight nullable fields in one
message, and does not schedule a task for an already attempted
style. A pending update returning to the last style sends nothing.
The Rust caller no longer needs to infer whether to schedule a
flush itself. The explicit queue-and-flush API remains available.

A focused control stalls the first reply, sends a later style
through the same host, and then delivers the first failure once.
The error handler can enqueue another style without borrowing the
service across the asynchronous reply. The unchanged Flutter
original and all 25 focused native style, event, and method-channel
checks passed. No system-bar pixels or physical OS hookup are claimed.

## RenderView selects Android navigation style at the physical edge

Pinned `rendering/view_chrome_style_test.dart:48,55,112,127,136,151,172`
passed, including the Android, iOS, and Fuchsia status-bar variants.
The retained native tests observe the style sent to the host: no style
from an unannotated view, the expected status color from a full region,
and no Android navigation fields on iOS or Fuchsia. Android's navigation
color comes from the lower region only when that region reaches the
sampling point. The prior native code incorrectly included four
navigation fields on iOS and missed the true device-pixel boundary.

A paired authored probe checks both sides of the edge and exact
inclusion at DPR 1, 2, and 4. Flutter subtracts one physical pixel,
not one logical pixel. The view's current padding is used, including
when the keyboard covers the bottom edge and persistent view padding
is still nonzero. Thirteen focused native tests passed. The imperative
setter still forwards all requested fields; this is a comparison of
annotation lookup and emitted styles, not native system bar rasterization.

## One region supplies both Android style groups

Pinned `rendering/view_chrome_style_test.dart:68,89,194,230,258` now
pair with the retained runtime. A top annotation ending at 11.5 logical
pixels misses the 12.5-pixel sample; 13.5 reaches it on Android, iOS,
and Fuchsia. With Android's upper and lower samples both present, the
top and bottom independently supply their own color. If only one
sample has an annotation, the one region supplies both status and
navigation fields, whether it is on top or bottom.

All nine selected Flutter variants and the seven targeted Rust cases
passed. These originals inspect the selected/emitted value, not a
hardware system-bar readback. Native parity is recorded at the typed
host boundary, without a claim about an installed OS.
