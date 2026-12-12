# Upstream clip hit testing and hidden focus

Pinned Flutter 3.50.0 `ab2912035e`; Incular production `c647cb85`.

Four exact registrations in `widgets/clip_test.dart` passed on the
original Flutter file. The paired `flutter350_clip_hit_upstream_parity`
target reproduces four differences using runtime pointer down/up,
with a full-area tap child that gives the same hit extent:

- :155 Custom ClipPath: Flutter and Incular get the geometry once,
  and both deliver the center tap. Only Incular delivers the tap
  outside the clipping path.
- :178 and :200 ClipOval: center contact reaches both. A clipped
  corner reaches Incular with and without zero downstream opacity;
  it reaches neither Flutter variant.
- :225 ClipRect: exact callback checkpoints agree on when the
  clipper is consulted (initial, size change, delegate type change,
  ShouldReclip change). Only Incular delivers both outside taps,
  including the tap outside the updated custom rectangle.

These four failures are related manifestations of the raster-only
clip policy in Incular's neutral clips, not four independent renderer
bugs. This batch exercises routing rather than real GPU pixels.

Four original Visibility registrations passed (:406, :434, :461, :625).
The Rust `flutter_visibility_focus_parity` target adapts them using
normalized runtime key delivery and an external focus node rather
than the original Focus/Text adapter and native zero-size test view;
counted as partial. A separate Flutter extension checked key routing.

- Default replace unregisters the focus target and blocks hidden key
  delivery, but the detached Incular node reports focused both before
  and after a fresh request. Flutter reports false in both phases.
- With all five non-focus preservation flags enabled, Incular retains
  component identity as Flutter does, but Incular also retains host
  focus and delivers another key to the hidden child. Flutter does not.
- Visibility.maintain retains focus and delivery in both. A neutral
  zero-area placeholder completes both frames.

## Visibility focusability repair

Hidden Visibility content now loses focus and cannot receive keys unless
maintain_focusability is set. That option is independent of pointer
interactivity. Visibility.maintain enables it and Offstage keeps its
separate preserve-focus behavior. The original six-case runtime target
now covers the earlier reference pair and independent explicit opt-in
and Offstage controls. The pinned authored visibility_focusability probe
checks real keyboard delivery in all three configurations.

## Clip hit-testing repair

Hit testing now reuses the cached raster geometry. Custom rect, rounded
rect and path shapes constrain pointer routing; ovals use their ellipse
under zero opacity and even when paint clipping is off. A custom rect
preserves its shape when toggling Clip.none, resolves it once, and
excludes the right and bottom edges. Both pinned authored policy controls
and all six targeted Rust clip-hit tests passed, including the delegate
call counts. The clip/stack suites and both native Windows wgpu Stack
controls also passed.

## Default and childless ClipPath

Pinned originals :139 and :976 pass. The Rust port now mounts the
same childless ClipPath and updates the original render object from
default AntiAlias to HardEdge to None. It has no child and creates no
paint clip. When there is a child and no explicit path or clipper,
the default outline is the actual laid-out box. A second regression
completes the original zero-area centered Placeholder frame, then
checks the emitted bounds and mode of a nonempty scene through resize
and mode changes.

The earlier :155 custom-path hit test was also rerun against Flutter
and Incular without a redundant fallback path. Both report exactly
one geometry lookup, no outside tap, and one inside tap. This is a
recheck of the already registered mismatch, not another registration.
All 33 focused clip and shape tests pass. Path coverage now reaches
the display list; the general path renderer still uses a binary mask
and needs separate coverage and save-layer verification.

## Shape clip direction and actual layout size

The pinned :741 original and its Rust port match all six rebuild
checkpoints. The same shape resolves once without Directionality,
is reused on an equivalent rebuild, receives LTR and then RTL on
inherited updates, is reused on the identical RTL rebuild, and
resolves again with LTR. Both resolve a rectangle of 800 by 600
under the tight original viewport. A separate loose-constraints
probe observed a 100 by 40 child inside maximum bounds of 300 by
300. The old Incular outlined the entire maximum; the corrected
implementation and pinned Flutter outline the 100 by 40 child.

All 35 focused Rust tests passed. The cache recognizes a shared
shape instance; equality of distinct border values and generalized
path raster coverage were not covered by this recheck.

## Fractional rectangular clip modes

On a fractional 35.5 by 31.5 rectangular clip, pinned Flutter
distinguishes default HardEdge, None, ordinary AntiAlias and
AntiAliasWithSaveLayer. Windows wgpu previously treated both AA
modes as binary and showed zero partial pixels. The corrected
analytic box mask measures coverage in device pixels. The ordinary
mode permits red from an earlier draw at a partially covered edge;
the isolated mode retains partial coverage but does not leak red.
HardEdge and None retain their sampled interior/exterior controls.
The retained-mode test additionally detects an unintended relayout
or child repaint on coverage-only transitions.

All seven pinned authored raster checks, the focused native rounded,
elliptical and rectangular mode checks, seven native path controls,
and 31 retained/input tests pass. This is not an original golden
comparison. Hard-edge snapping at other fractional offsets, rotated
paths and destination-reading effect coverage remain separate.

## Childless rect clips and zero-sized fitted semantics

The pinned :66, :85, and :917 originals pass, with matching Rust
regressions. A ClipRect can now have no child and keeps the same
render object through its default HardEdge, AntiAlias, and None
updates without emitting any clip commands. A childless custom
ClipRect centered in a zero viewport remains size zero even though
its delegate describes a non-empty rectangle. A FittedBox with
zero-size image semantics survives layout, paint, and semantics
under a ClipRect and remains in the retained tree. All 39 focused
clip, input, and shape tests pass.

## Directional rounded clips

Both pinned originals (:826 and :862) and both Rust ports pass. All
four physical corners mirror for the original 15/30 start/end radii.
A tap at the origin changes the inherited direction on the same
render object. The first Rust implementation updated the render
property but still drew the old LTR corners: inherited render
invalidation did not update compositor-only properties. The fix
delivers that invalidation to the retained layer and the regression
now verifies the emitted RTL radii too. All 41 focused widget cases
pass. Elliptical corner radii and direction-required validation
without an ancestor are not covered by these two originals.

## Rotated Canvas hard rectangle

The pinned raw Canvas rect and equivalent path both leave a black
pixel at (12, 12), inside the bounding box but outside the rotated
rectangle. The old native Windows wgpu raw rect leaked white there,
while its path control was already correct. The repair uses the full
affine mask for a rotated or sheared hard rectangle and keeps the
simple scissor path for axis-aligned clips. Both renderer probes now
agree at all three samples, including the white center and the black
exterior. This authored probe does not add to the original count.

## Clip child attachment transitions

An authored Flutter frame sequence inserts, removes, and reinserts a
child for ClipRect, ClipRRect, and ClipPath without replacing the
render object. On the first native retained Rust port, the child was
present but a previously childless ClipRect never installed a clip
stage. Reconciliation now compares the required layer structure even
when the render properties have not changed. All three shapes emit a
clip only with a child and retain their original render IDs through
the full sequence. Both pinned authored and 52 focused Rust tests
pass; the original comparison count is unchanged.

`ClipRSuperellipse` now supports the same optional child. The additional
authored pair keeps a 40×40 render object through empty, attached, empty,
unclipped attachment, and hard-edge attachment states. The retained
typed clip layer exists only while a child is painted and clipping is
enabled; the child still paints in `Clip::None`. All three pinned probes
and 28 focused native clip and layer tests passed, with no change to
the original-registration tally.

## Custom clipper notifications

Pinned original :788 and the Rust port both start with the clip at
(50, 50), width 100, then report pending paint work immediately after
the delegate's notification. The next paint uses width 150 on the
same render object. The Rust path consumes a tracked notification
at the start of the frame without re-laying out the child or
recording its picture again. A separate control replaces the source,
checks that the old source no longer invalidates, and confirms hit
testing sees the newly notified geometry after the frame.
All 54 focused Rust cases pass.

## Visibility ancestor scope and owned focus

Pinned originals :406, :434 and :461 and the Rust ports now use Focus
owning a node around Text, not just a KeyboardListener analogue.
Replacing the hidden branch disposes its focus and refuses a fresh
request. Retaining all flags except focus keeps render identity but
cannot regain focus. Visibility.maintain retains focus and identity.

The pinned :555 and :578 originals and the retained Builder ports
match the default true and nested visibility results. Repeated
identical values do not invalidate the existing reader. The authored
Flutter control also distinguishes an ancestor that was never read
below a hidden child from a previously observed ancestor: only the
latter continues to invalidate this reader. Incular now tracks exactly
those providers until rebind or detach. A replacement sees false but
still paints normally, and Offstage does not supply a Visibility scope.

The :507 and :525 follow-up compares the actual retained topology and
drawing traversal. See [identity placement bypass](#visibility-identity-placement-bypass).
The broad :33 matrix and :495 invalid-flag behavior remain separate.

### Visibility and inherited ticker mode

A retained hidden Visibility without maintainAnimation already muted
physical animation ticks but formerly returned true from TickerMode.of
when the surrounding mode was enabled. Two pinned authored controls
and their native ports follow the same reader from visible to hidden
to an externally disabled parent and back. The newly inherited local
gate preserves its child without adding an offstage layout wrapper.
A disabled parent still overrides maintainAnimation. The two gates
can hand off while the combined value stays false, without an extra
reader build. A core regression confirms watcher cleanup on detach.
These focused controls cover the ticker-mode subcase, not the full :33
matrix.

## Visibility focus-state prerequisite and zero physical size

Pinned :495 and :625 both pass. In a debug build the assembled
Visibility descriptor now rejects maintaining focusability without
retaining the child state, even when initially visible; the builder
can set the two valid options in either order. The visible
Placeholder case receives an actual zero-size host metrics event
and takes the native view's logical constraints. It lays out at
zero and keeps the original element when resized to a nonzero,
scaled host view. The older constraint-only control remains as an
additional check.

## Full visibility transition matrix

The exact :33 original passes. A mounted native sequence exercises
all 20 corresponding checkpoints: replacing the child, filling or
shrinking the layout, switching ticker inheritance, suppressing
paint, and independently preserving pointer and semantics access.
The pinned Ahem control checks 84 by 14 for the centered retained
text; it observes real paint commands, semantic actions, and tap
dispatch rather than descriptor flags.

Changing from a plain child to maintained size, or changing how an
offstage child receives its ticker setting, now replaces local child
state when Flutter does. Changing only visibility, semantics, or
interactivity while the retained arrangement is the same preserves
state. A distinct authored Flutter and native control confirms that
a GlobalKey still carries the original element across those changes
in one build. All 18 focused checks passed.

## Visibility identity placement bypass

Both unchanged `visibility_test.dart:507,525` originals passed. The
visible maintain-size/state/animation fixtures retain one text picture,
no opacity stage, and no extra transform stage in the drawing traversal
relative to the corresponding bare box or sliver. A prior topology check
found two extra identity placements on the box and one on the sliver.
The compositor now bypasses such single-child placements while
recording, without discarding the retained anchors. Hide/show keeps
the same child and bounds, clears its paint while hidden, and restores
the original composition. A direct control verifies that a nonzero
translation resumes normal placement and that sampled transforms and
surface partition markers cannot be bypassed.

The original exact layer counts still differ (Flutter 2 and 6, Incular
4 and 8); the counts are for different retained scene architectures.
These are paired mismatches, not claims of identical raw layer trees.
All 81 focused compositor and widget tests passed.

The required wgpu Vulkan readback also scanned every pixel of four
presented 16×12 frames. The maintained child shows at the original
location, leaves a fully black frame while hidden, and shows at two
new locations without stale pixels or a border. An adjacent fractional
SnapshotWidget test fails with the same 17 channel-level pixel
differences before and after placement bypass; it is tracked separately.


## Capturing an ancestor of hidden retained content

The authored pinned visibility-boundary probe keeps one child mounted
while showing white, hiding it while changing its color to red, and
showing red. Every captured RGBA8 pixel matches the intended frame
at each step. The native boundary originally returned no image on the
hidden frame even though presentation was correctly black. Deferred
paint on the hidden branch kept the visible ancestor permanently
pending. The drawing pass now leaves hidden content's dirty flags for
reveal but clears its pending contribution to this frame.

The native regression records the exact captured display at all three
steps, confirms no extra paint visit on a quiet hidden frame, then
shows the new red rather than stale white. Its companion Vulkan
readback confirms the captured boundary and presented pixels match.
All 16 focused capture/repaint/sliver/visibility-option cases and
eight Vulkan snapshot or visibility cases passed. Five old tests in
the independent Visibility matrix were also red on the unmodified
baseline; their failures and values are identical before and after
this repair. The authored probe adds no upstream registration.

### Existing visibility tests rechecked

The five older failures were confirmed on the baseline, not introduced
by the boundary repair. The matrix now measures the actual keyed
child rather than treating an internal wrapper as the child. Changing
maintain-animation or maintain-size remounts local state as the
reference does; equivalent configuration and semantics-only changes
retain it. A separately keyed wrapper with a statically known child
no longer schedules an unnecessary layout just to return that child.
The regenerated valid-flags matrix still exercises both constructors,
size, focus, paint, hit testing, and semantics. All 24 focused native
checks and the pinned global-key retention probe passed. No new
upstream registration was added.

## The text-input client follows retained editor focus

The pinned authored probe hides the same mounted EditableText with
state retention on. With the default focus policy Flutter clears the
text-input client exactly once, retains the editor state, and does not
open another client when shown again. A fresh focus request opens the
new connection. With focusability explicitly retained, the client
stays attached throughout the hide and show sequence.

The native runtime matches both paths. It checks the unchanged
element, old client ID on the clear, a distinct ID on the next
connection, and real host-supplied editing state afterward. Both
pinned cases and 15 focused native checks passed. These are authored
text-input cases, separate from the original keyboard-listener cases.

## Offstage dry measurement and baseline on reveal

The authored pinned `offstage_dry_layout_test.dart` shows that hidden
Offstage returns the incoming minimum size (5 × 8 here), reports zero
intrinsic dimensions, and exposes no baseline without measuring its
child. A normal real layout still measures the retained hidden child
once. Revealing the same FlutterTest text gives a 16 × 16 size and a
12 px baseline, both absent from the hidden parent; re-hiding clears
the parent's baseline without remounting the text.

The native dry queries now follow that boundary, and a visible
retained wrapper forwards the child's real baseline, including
its baseline policy. Hidden wrappers that explicitly preserve space
continue to measure like a visible box. This is a geometry change;
focus retention, pointer routing and rendering policy are unchanged.
This authored comparison adds no original registration credit.

## Ordinary clips do not change text baselines

The authored pinned `proxy_baselines_test.dart` compares rectangle,
rounded rectangle, oval and path clips using 16 px FlutterTest text.
The measured child remains 16 × 16 with baseline 12 in every clip
mode, including no clip and antialiasing with a save layer. Both live
and dry baseline queries agree, with the same retained clip object
across mode changes.

Incular now forwards the child's real and dry baseline through
these clip proxies. Changing a clip remains a paint/hit policy
rather than a reason to recalculate its text layout. The dry size
and intrinsic queries pass through the same child. This authored
comparison does not add original registration credit.
Both authored pinned checks and 44 focused native checks passed; the
clip baseline test was rerun with all four modes.

## Pointer scopes and repaint boundaries preserve layout metrics

The authored pinned proxy tests show that an empty Listener or
MouseRegion reports the full bounded size (100 × 80), not the
4 × 7 minimum. A real glyph under Listener, MouseRegion,
IgnorePointer, AbsorbPointer or RepaintBoundary measures 16 × 16
with baseline 12 in both dry and actual layout.

Native empty input proxies now share their dry and real sizing
policy. The childed input and repaint wrappers preserve both
baseline metrics. Hit routing, semantics and retained layer ownership
are unchanged. Four authored Flutter checks and 53 focused native
checks passed. No original registration credit was added.

## Opacity does not shift a baseline-aligned row

The authored pinned proxy fixture fades 32 px text beside 16 px
text across alpha 1, 0.5, 0, then 1. The retained row stays
48 × 32 with baseline 24, placing the shorter text 12 px down.
Incular's dry row already agreed, but its live Opacity proxy had
discarded the taller child's baseline and left the sibling at y=0.
The live proxy now preserves the child's baseline across the fade
without changing compositor, hit, or semantics behavior. Five
authored Flutter checks and 54 focused native tests passed. No
original registration credit was added.

Paint-only translation, scaling, rotation, and the corresponding
scale and rotation transitions also retain their child's original
16 × 16 layout and baseline 12. The actual query previously lost the
baseline even when the dry query could find it. Both query paths now
preserve the untransformed baseline; the paint transform still takes
effect independently. Six pinned authored and 58 focused native
checks passed. No original registration was added.

A composed Offstage, clip, transform, opacity and repaint chain also
preserves a custom child's separate alphabetic and ideographic
baselines. Changing the ideographic value 20 → absent → 22 never
changes alphabetic 10 or substitutes it for a missing policy.
Seven pinned authored checks and 20 targeted native cases passed.

ColoredBox, DecoratedBox and BackdropFilter also forward both
baseline policies from the content, not from decoration or filter
geometry. The pinned proxy probe checks a 16 × 40 box with actual
and dry alphabetic 10 and ideographic 20. Incular previously
dropped the colored child's baseline and substituted the
alphabetic value through the decorated and backdrop proxies.
Their actual queries now keep the two measurements distinct.

The same probe now includes image blur, composed image filters and
color filtering. They preserve the unchanged 16 × 40 box and both
text baseline policies without changing the filtering or paint
path. Pinned Flutter and targeted native layout/paint checks passed.
This measures layout and baseline behavior, not filtered pixels.
