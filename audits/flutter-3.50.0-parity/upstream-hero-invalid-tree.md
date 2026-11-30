# Invalid mounted Hero trees

The four pinned `heroes_test.dart` cases :2641, :2738, :2753 and
:2772 passed. Incular now rejects a Hero anywhere below another
Hero with the same assertion message, regardless of tag. The
mounted native variants cover direct children, an intermediate
container, a context Builder, and a constraints LayoutBuilder.
The check runs at actual child build, so delayed construction
cannot bypass it. Sibling Heroes with different tags still build
normally. The guard is debug-only, as it is in Flutter.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart \
  'Hero within a Hero, throws' \
  'Hero within a Hero subtree, throws' \
  'Hero within a Hero subtree with Builder, throws' \
  'Hero within a Hero subtree with LayoutBuilder, throws'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_regression --test flutter350_navigator_hero_scope \
  -- --test-threads=1
```

## Duplicate tags collected for a flight

Pinned `heroes_test.dart:1005` passed. Multiple enabled Heroes may
mount on an otherwise stationary route, but trying to collect its
flight endpoints reports one structured FlutterError. This works
with a duplicate in either route, and a disabled HeroMode subtree
does not cause a false error. The focused mounted test checks the
three diagnostic parts, the real shared tag, and the dense
`# Here is the subtree for one of the offending heroes: Hero`
property. The framework error handler retains the structured
exception instead of flattening its diagnostic node to text.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/heroes_test.dart 'One route, two heroes, same tag, throws'
cargo test --locked --offline -j1 -p incular-core \
  --test flutter350_diagnostic_tree --test flutter350_framework_errors \
  --test flutter350_framework_console -- --test-threads=1
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_hero_regression --test flutter350_hero_interruption \
  -- --test-threads=1
```
