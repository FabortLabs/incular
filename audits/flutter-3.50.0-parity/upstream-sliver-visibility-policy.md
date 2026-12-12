# Sliver visibility, hit testing, and semantics

All seven selected `widgets/slivers_test.dart` originals passed
with the pinned engine. The mounted native target is
`incular-widgets --test flutter350_sliver_visibility_policy`.

- :731 and :750: an offstage sliver offers no text paint or
  semantics and contributes no extent; toggling it visible
  exposes the text and moves the next sliver down exactly 14 px.
- :773: the full seven-case opacity/alwaysIncludeSemantics
  sequence distinguishes actual glyph paint commands from
  semantic exposure. A zero-alpha child can be retained in
  semantics without emitting glyph paint.
- :902, :929 and :948: a real tap and the semantic activation
  action are blocked when ignoring, but the label stays present.
  Toggling the policy back makes the same child interactive.
- :978: a trailing label far beyond the viewport's +/-250 px
  cache is present once in the published semantic tree under
  SliverEnsureSemantics. The content remains outside the visible
  and hit-test regions.
