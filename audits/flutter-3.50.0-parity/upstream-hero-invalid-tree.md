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
