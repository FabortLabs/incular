# Mounted Text media scaling

All five named originals below passed on pinned Flutter
`ab2912035e160d9cad6306df307576da6128ebdb`. Native tests use the font
extracted from the same test engine (`INCULAR_FLUTTER_TEST_FONT_PATH`).

- `widgets/text_test.dart:71`: the mounted paragraph takes the three
  accessibility spacing overrides (line height, letter spacing and word
  spacing), then drops them when removed from the scope.
- `widgets/text_test.dart:176`: equal media clamp bounds set the linear
  1.3 scaler and change the actual mounted style. Leaving the scope
  restores the host's system scaler at 1 and the 70×14 paragraph.
- `widgets/text_test.dart:196`: bare text with default 14 px font
  measures 70×14; legacy scale 1.5 measures 105×21 in the same mounted
  paragraph and paints at 21 px.
- `widgets/text_test.dart:218`: explicit 20 px measures 100×20; legacy
  scale 1.3 measures 130×26 and paints at 26 px.
- `widgets/text_test.dart:251`: mounting Text without a direction or
  Directionality returns the specific typed error identifying Text.

Additional native tests change a host scale under a ranged clamp, check
that an explicit TextScaler wins both legacy and ambient values, and
verify that MediaQuery.fromView preserves a view's system policy unless
an enclosing MediaQuery supplies its own. The adjacent environment,
media flags and retained-view tests also passed: 29 native cases total.
