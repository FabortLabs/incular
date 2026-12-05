# Fit, overlays, scrolling, notifications, clipboard, and color effects

Pinned Flutter 3.50.0 `ab2912035e`; Incular production `c647cb85`.

- FittedBox contain, unclipped cover paint, and transformed pointer
  delivery match (:41, :71, :396). Updating the same mounted
  FittedBox from ScaleDown to Contain and back gives heights
  [50,100,50] in Flutter and [50,50,50] in Rust (:487).
  The Rust layout branch does not use fit. This related C32
  regression tests a retained update with finite width and loose
  height. No claim about Rust's absent public clipBehavior option.
  See `flutter_fitted_box_geometry_parity`.
- FractionallySizedBox nested fractions and absolute top-right
  alignment under RTL match (:9, :32). The zero-size host case
  (:100) matches under equivalent layout constraints, not actual
  native viewport resize. Tight OverflowBox (:10) matches;
  it does not resolve C31's loose maximum constraint gap.
  See `flutter_fractional_overflow_geometry_parity`.
- OverlayPortal show/hide (:765) and inherited declaration-local
  directionality (:104) match. First builder evaluation and the
  pointer hit in moved overlay (:810, :893) match with an explicit
  Rust Builder and zero-margin anchored mount. The later controller
  audit pairs both cases using the retained controller and overlay-local
  positioned content. See [OverlayPortal](upstream-overlay-portal-controller.md).
- All five exact scrolling physics behaviors match: unchanged
  initial release velocity, increasing resistance, easier easing,
  fast physics's zero easing resistance, and independence from
  content length. The gesture/scroll coordinate sign is normalized.
  See `flutter350_upstream_overscroll_offsets`.
- Manual custom notification dispatch and cancellation (:15, :43)
  match synchronous bubbling, same payload identity, and inner
  listener consumption. Flutter subtype matching is not equivalent
  to Rust's exact-type handlers and was not counted. See
  `flutter_notification_upstream_parity`.
- EditableText's clipboard gating now pairs for empty clipboard, read-only
  and obscured states; see [the mounted toolbar replay](#mounted-clipboard-and-explicit-toolbar-flags).
  Read-only obscured Select All (:3235) initially disagreed on selection. The original
  uses programmatic selection; the independently verified
  `select_all_read_only_obscured_reference_test.dart` also compares
  the actual same Ctrl+A path with a non-obscured positive control.
  Flutter leaves the caret collapsed, Incular selects all 0..9.
  See `flutter350_clipboard_menu_gating_parity`.
- Original ColorFiltered sepia and zero area report passes
  (:33, :119). The custom pair tests other matrix values and
  actual presented zero-area pixels, not original golden
  equivalence. Opacity order and all paints inside the child
  match. A matrix that makes transparent black opaque should
  produce [0,32,0,255] through the enclosing clip; Windows wgpu
  only filters the child's own bounds. This is one scoped
  bounds discrepancy, not separate defects per nesting case.
  See `flutter350_color_filter_alpha_order_raster` and
  `color_filter_alpha_order_raster_test.dart`.

### Color filter bounds recheck

Windows wgpu now matches all pixels in the authored color filter probe.
When the matrix maps transparent black to a nontransparent color, that
color covers the current clip beyond the child texture. The child still
shows its own filtered pixels, and a larger offset clip correctly shows
both the translucent matte and the untouched background. Parent opacity,
zero-area content, and alpha-preserving matrices retain their controls.
The fix extends the composite quad only; it does not enlarge the cached
GPU source or effect textures. The pinned Flutter probe passes all three
registrations. That probe does not compare the original sepia golden; see the full sepia replay below.

The original layer-reuse and zero-area cases (:97 and :119) both
pass on the pinned SDK. Incular's `paint_options` ports verify that
changing the color updates the emitted filter without replacing
its layer ID, and that a zero-area filter lays out at zero size
and paints without error. These ports initially used Screen because
BlendMode.color was missing.

### Nonseparable color blends and original layer identity

Hue, Saturation, Color and Luminosity now run on the CPU and on wgpu
through a shared WGSL implementation for ColorFiltered and direct
destination blending. The pinned Flutter and native readbacks agree
within one byte per channel for all four modes, using both opaque and
translucent destinations. The Rust test reconciles one retained tree
through these cases so layer IDs do not alias between independent trees.

The original layer-reuse port now uses the same Color blend over a
Placeholder and asserts that changing red to green keeps the same
layer identity; it is fully paired. The zero-area case was partial
at this point because Flutter omitted the child. These tests are
not the original red golden.

### ColorFilter.saturation

The pinned factory leaves alpha alone and uses its saturation argument
unclamped in the matrix. The authored pinned and Windows wgpu tests
agree for -1, 0, 1, 2 and 8, including negative extrapolation, identity,
and channel clipping at strong saturation. CPU tests also check
transparent input and preserved half alpha. This verifies the factory
and raster values but not the original FlutterLogo golden (:85).

### Clear and destination-only blending

Clear and Dst are available as matrices for ColorFiltered and as
fixed-function wgpu blends. Clear discards both colors in the painted
region; Dst keeps the original destination, including its alpha. They
do not require a copied destination texture or renumber any existing
blend code. The paired pixel checks cover both modes as isolated color
filters and direct blends over opaque and translucent destinations.

### Childless ColorFiltered

An optional child now stays genuinely absent in the retained tree.
The original zero-area case (:119) is fully paired using the same
blue Color blend and no child. Rust also verifies the smallest size
under zero, loose, and tight constraints, and reconciles a child in
and out. Pinned Flutter and Windows wgpu both leave the background
unchanged for an absent child even when the matrix would color
transparent black in a populated filter.

### Keyboard Select All honors EditableText selection policy

The pinned Windows Ctrl+A probe and Rust controls now agree: a
read-only obscured field keeps its selection unchanged by default,
an explicit false disables the shortcut in a plain editor, and
an explicit true permits the keyboard action in a read-only
obscured editor. The latter still does not enable pointer handles
or keyboard-platform selection. The focused editor can adopt the
option on rebuild without replacing its focus. Clipboard menus
and native input controls remain green. The :3235 case is still a
partial port: the pinned original calls the programmatic setter,
not the keyboard action.
## FittedBox actual baselines

An authored probe queries baselines during parent layout, as Flutter's
render API requires. A tightly sized 200 by 200 FittedBox scales its
visible child but reports the child's untransformed actual baseline.
The old Incular returned None for a visible text child with a real
baseline. Both now report the actual metric, then None when replacing
the child with a baseline-free box, then the real baseline again on the
same FittedBox render object. This does not compare font metrics between
renderers or claim a public dry-baseline API.

## FittedBox layout aspect ratio

The pinned :10, :434 and :487 originals pass. Old Incular always
clamped width and height independently. In the original 200-wide
case its default box stayed 50 high instead of 100. A larger
scaleDown child kept 200 height instead of shrinking to 100.
The corrected box adjusts the size in the same bounds order as
Flutter, using loosened minimums for scaleDown, and only then
applies the paint fit. In addition to the sizes, the permanent
Rust tests check the original world-space edge and both scaleDown
offsets, and the 50→100→50 sequence on one retained render object.
All 43 selected layout and semantics regressions pass. :487 is
a historical pair; this adds only the two new full comparisons.

## Childless FittedBox and zero area

The four pinned originals :102, :524, :537 and :559 pass. A genuinely
childless FittedBox can now be constructed. It shrinks in loose bounds
and handles a down/up input sequence safely in a tight frame. A zero
child completes both tight scaleDown and loose contain frames; a
nonempty child completes a zero viewport without giving it area.
A retained control inserts, removes, and reinserts a drawable child
on the same wrapper and observes draw submission follow its presence.
All 18 targeted Rust layout, baseline and semantics tests passed.

## FittedBox clips only overflow

Pinned :423 observes the default Clip.none and then changes the mode
on the same render object. The Rust port also verifies emitted hard,
antialiased and isolated coverage on actual overflowing content,
without relayout. Four other pinned layer tests pass. The Rust
adaptation checks contain and cover on both axes and all 81 size
combinations for BoxFit.none with a hard clip. Matching clip presence
does not equate Flutter's engine layer types to Incular's retained
commands. Those four registrations are paired with a known difference
in layer topology, not in the tested clip behavior. All 19 targeted
Rust checks passed.

The unchanged Flutter layer registrations :305, :320, :341 and :362
passed. A complementary pinned Flutter probe and a mounted Incular
Vulkan/wgpu readback replaced the placeholder with a red retained
boundary at the same sizes. Both independently matched all 2,176,000
expected RGBA pixels across 85 scenes: contain, cover on both axes,
cover with Clip.none, and all 81 BoxFit.none size combinations.
The unclipped control paints past the fitted box. The sampling probe
compares observable clipping, not the engine's private layer types,
and adds no upstream registration count of its own.

## FittedBox directional alignment

Pinned :115 and the Rust port agree at all five checkpoints. Bottom-end
starts on the left in RTL and moves to the right in LTR. Centering,
replacing the child size, and changing to fill match both projected
corners and the raw layout size. The wrapper keeps its render identity.
All 41 focused Rust checks passed. Every registration in
`widgets/fitted_box_test.dart` now has a disposition, including the
four paired engine-layer differences above.

## Explicit selection

Pinned original :3235 and the direct retained EditableText port now
match. The explicit Select All command does not move a read-only
obscured editor's caret or acquire focus, even when keyboard selection
has explicitly been enabled. For an ordinary read-only or editable
obscured field the explicit command selects the full text and focuses
the field even when its interactive shortcut is disabled. The toolbar
button uses this direct path; keyboard availability remains separate.

All four pinned authored cases, both native direct selection checks,
six keyboard/menu regressions, and five editor-focus controls passed.
The Unicode control selects the same logical string with Incular's
UTF-8 offsets without changing the committed text.

## Direct editor commands and clipboard shortcuts

The pinned :3192 and :18708 registrations passed. A mounted neutral
editable with a selected password still offers Paste and Select All
but no Copy or Cut, and calling either command directly leaves the
clipboard, text and selection unchanged. A separate editor with
interactive selection disabled still accepts typing but cannot use
Select All, Copy, Cut or Paste through keyboard shortcuts. Before this
fix Paste replaced its text despite the flag. Direct commands and menu
buttons are not blocked by the shortcut policy; ordinary direct Copy
and Cut still work when shortcut selection is disabled.

## Copy preserves selection on desktop and iOS

All four pinned :2891 platform variants and both pinned :2937 variants
passed. Native checks invoke an actual retained editor toolbar button
with a reversed selection. Copy writes the selected substring and
closes the toolbar without editing the text. It preserves the selection
on desktop and iOS; on Android it collapses at the logical end rather
than the active endpoint and hides the handles. The Android/Fuchsia
policy is shared, not a claim about a Fuchsia clipboard backend. The
Android collapse failed before the fix. All 25 focused native clipboard,
retained menu and autofill tests passed.

## Editor clipboard errors preserve backend context

Pinned :5916 and :2834 passed. Calling native Copy on the exact selected
substring now reports the backend's error with the editor and the copying
operation instead of silently swallowing it. It does not change the text,
selection or focus. Native paste reports read failures through the same
observer and does not mistake a missing plain-text representation for a
failure. Existing clipboard and toolbar checks still pass (33 focused
native tests total).

The paste original now pairs at the clipboard channel and editor
boundary. The direct native toolbar-cause operation on an unfocused
editor sends the mock host `Clipboard.getData("text/plain")`. The same
JSON error envelope is decoded and reported once to the caller, including
the exact pinned `CLIPBOARD_ERROR` code and message. Text, selection,
focus, and the input connection stay unchanged. A platform codec control
also checks structured details and stacktrace survive the conversion.
Eight focused native tests passed. The backend is a mock Flutter host,
not a test of an asynchronously failing OS clipboard.

## Mounted clipboard and explicit toolbar flags

Pinned `widgets/editable_text_test.dart:2788,3021,3084,3118,3152` all
passed on Linux. The first now puts actual nonempty clipboard text
behind the mounted Paste item, hides the overlay, clears the clipboard,
and opens the same editor's overlay again with no Paste instruction.
An empty list is checked in the mounted builder, not inferred from
failure to open the menu.

The native test also opens real overlays with the exact four explicit
`ToolbarOptions` configurations. A partial selection offers Copy and
Select All, or Copy only, as configured. Flags cannot grant Cut or
Paste to a read-only editor, nor Cut or Copy to an obscured editor.
Each case retains the original value and focus. The 14 focused native
checks cover behavior and action items, not Material/Cupertino artwork,
localized label strings or a browser-owned menu.

## Notification descriptions and unconsumed delivery

The three unchanged registrations in `notification_test.dart` at :11, :71
and :92 all passed. The optional native `Notification` trait formats a
custom event as one clean line, including the no-fields case, with Flutter's
generic release label. Plain Rust payloads remain dispatchable without it.

The first of the two identically titled upstream cases explicitly returns
false from both callbacks. The native test verifies both listeners see
the same borrowed payload in child-to-parent order and consumption remains
false. The second case is actually a fixed scroll metrics conversion:
the exact out-of-range offset of 3 with bounds 1 and 2 survives unchanged
together with the axis, extent, viewport size, and pixel ratio. It becomes
a non-drag scroll update. All five focused native notification checks passed.


## Original sepia color-filter capture

The unchanged pinned :33 scenario generated a local 800 × 600
golden and passed a second run with golden assertions enabled.
The mounted native wgpu port retains the original 4 × 5 matrix,
white background, 56 px blue header, white title and action text,
circular control, and checked-mode ribbon. It uses the unmodified
embedded FlutterTest font.

477,375 of 480,000 RGBA pixels matched exactly. The white and
blue fills are exactly (255, 255, 239, 255) and (174, 155, 121, 255).
The remaining difference is confined to the checked-mode ribbon
and its shadow (1,835 pixels), title glyph edges (560), and circle or
action-glyph fringes (230). The regression bounds both the affected
positions and their counts. No other pixel is exempt.

A second capture disables the matrix without replacing the mounted
source. From those measured source pixels the original scalar
matrix predicts all 480,000 actual filtered colors within one byte
per channel, with no alpha drift. The original remains a paired
raster difference, rather than an exact image match. The default
native test exercises both readbacks. Set INCULAR_SEPIA_REQUIRE_EXACT
to expose the known full-scene differences directly.

```sh
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py \
  .tmp/flutter .tmp/FlutterTest.ttf
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 \
  -p incular --features vulkan --test flutter350_color_filter_sepia_raster \
  -- --test-threads=1
```

## Non-mutating FittedBox size and baseline

The authored `fitted_box_dry_layout_test.dart` measures a 100 × 50
unconstrained child. With width tight at 200, ScaleDown gives 200 × 50;
all other fits give 200 × 100. Under an 80 px maximum width all seven
give 80 × 40. A 16 px FlutterTest glyph has a dry baseline of 12 even
when the FittedBox is forced to 100 × 70; paint scaling is not part of
its baseline calculation.

The native dry path previously had no result for FittedBox. Dry and
normal layout now use the same fit sizing calculation, and dry baseline
uses the child's untransformed metric. Requests leave the child and
parent geometry unchanged until actual layout. This authored comparison
adds no original registration credit.

The intrinsic queries are separate from the fitted dry layout.
Both ScaleDown and Cover forward the cross extent to their child:
an aspect-ratio child gives intrinsic width 60 at height 30,
height 40 at width 80, and width 25 with an unbounded height.
This also makes an intrinsic FittedBox reject a LayoutBuilder before
running its callback, instead of laying it out to guess a size.
All four authored Flutter checks and 23 focused native cases passed.

## FittedBox clips its hit area separately from its paint

Three authored pinned fixtures use real Listener events in a stack.
An 80 × 40 child cover-fitted into a 40 × 40 box may paint beyond it
with no clip, but all input outside the fitted box goes to the
listener behind it. The leading edge is included and the trailing
edge is excluded for both Clip.none and Clip.hardEdge.

A containment fit leaves space around a narrow child. An inner
Transform translates that child into the space, so two points inside
the fitted box but outside the child's untransformed rectangle must
still hit. The callbacks receive local x positions 0 and 3. The former
native code did the opposite in these cases: it allowed cover-fit
overflow to steal taps and rejected the inner translated listener.

Both native retained hit paths now enforce the fitted box bounds and
then defer to the child's own transformed hit. The native fixtures
dispatch actual raw pointer events and assert listener order and local
coordinates, not just paint bounds. The three pinned and eight focused native tests passed. The existing paint clipping path
is unchanged. The authored cases add no original registration credit.
