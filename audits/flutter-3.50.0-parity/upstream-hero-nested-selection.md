# Selecting Heroes under nested Navigators

Pinned :2483, :2559, and :2656 passed. The first native regression
keeps two same-tag Heroes mounted on a child stack, covers that
entire stack from the outer Navigator, and then restores it. Only
the nested top participates in the outer scan. Before the change,
the covered nested route was erroneously registered twice across
the push/pop sequence and produced two duplicate-tag errors.

A separate authored Flutter probe really mounts a second Navigator
with its own HeroController under the destination. This is stronger
than :2559, whose name mentions a nested Navigator but whose fixture
only pushes another route directly. With an 80-pixel nested inset,
both Flutter and native measure the starting outer shuttle at
(15, 25), 200×200, and at half time at (107.5, 25), 150×150. The
hidden large Hero in the lower nested route is not selected even
though it shares the tag.

Two simultaneously mounted nested branches can also reuse the
tag. The inactive branch in the neutral test uses HeroMode and
Offstage, the same eligibility mechanism as the pinned tab case,
without recreating its Cupertino design. The active branch flies
and returns without an exception or an unmount of its neighbor.

Fifteen focused native checks passed, including controller scope
handoff, route layouts, and non-fullscreen coordinates.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/heroes_test.dart \
  'Can push/pop on outer Navigator if nested Navigator contains Heroes' \
  'Can hero from route in root Navigator to route in nested Navigator' \
  'Can push/pop on outer Navigator if nested Navigators contains same Heroes'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe hero_nested_scope_geometry_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_nested_selection --test flutter350_navigator_hero_scope \
  --test flutter350_hero_rect_tween_coords --test flutter350_hero_layout_lifetime \
  -- --test-threads=1
```
