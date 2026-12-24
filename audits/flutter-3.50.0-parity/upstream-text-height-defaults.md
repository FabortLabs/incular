# Inherited text height behavior

Three pinned `widgets/default_text_height_behavior_test.dart` registrations
are paired. The retained paragraph now uses Flutter's precedence: explicit
`Text`, nearest `DefaultTextStyle`, then `DefaultTextHeightBehavior` and the
built-in default. Either order of nested scope wrappers gives the same
precedence. An unset inner style leaves the separate ambient scope in
control, not a more distant style.

The original propagation test accidentally gives both providers equal
values. A supplemental Flutter probe verifies that equal providers do not
rebuild a subscribed child, while a real change rebuilds once and updates
the laid-out line height. Native tests verify matching resolved values,
measured heights, and retention of the existing text element.
`AnimatedDefaultTextStyle` also applies the new height behavior immediately
on its update frame, while letter spacing still interpolates.

The previous pass ran four pinned Flutter, three supplemental Flutter,
and six named native cases.

## No-provider defaults in measured text

The exact :99 case passed unchanged. Both public lookups return no
ambient value without a provider. An authored mounted Ahem probe now
compares explicit and unresolved behavior with 10 px letters and a
30 px requested line height. The relative alphabetic baseline is
18 px in one and two lines, and measured heights are 30 and 60 px.
Turning off the first and last height adjustments yields baseline
8 px and heights of 10 and 40 px. Flutter uses an actual Baseline
parent to verify placement; the native render tree reads the actual
retained text baseline. The longest run is exactly 50 px in native
layout and 49.999924 px in the pinned engine.

The default case is paired with a representation difference:
Flutter's generated RichText stores null, whereas the native
retained paragraph stores the concrete default. Explicit trimming
shows that the comparison measures actual layout, not just the
descriptor value. The original, the authored probe, and seven
focused native checks passed with the pinned Ahem face.

The registration at :99 is recorded as a match: without a provider the
lookup returns nothing, and the text widget's own optional setting stays
`None` (read from the code: `Text` has no getter for it). The concrete default
appears only in the retained paragraph, where layout resolves it, as the
engine does for Flutter's null.
