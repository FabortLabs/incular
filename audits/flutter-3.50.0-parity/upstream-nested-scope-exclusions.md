# Material-specific nested scroll registrations

The audit targets Flutter's framework behavior, not its optional
design systems. These three registrations live in `widgets` but
require Material-specific output, so they are accounted for without
credit as framework matches.

- :906 tests the output of Material's AppBar, including the physical
  elevation animation and exact fractional elevation. The neutral
  header callback, nested pointer/drag routing, overlap, and body
  state are covered by the independent framework tests. Material
  shadow appearance and its transition are outside this audit.
- :2790 and :2875 assert the specific collapse geometry and title
  presentation of the Material 3 medium and large top app bars.
  Neutral resizing, floating, and pinned header behavior is verified
  separately. The Material variants are not required Incular widgets.

The raw audit denominator remains the original Flutter inventory so
published and local progress stay comparable. Scope exclusions are
reported separately and never counted as verified matches.
