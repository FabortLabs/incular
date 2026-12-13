# Captured inherited widget themes

All three pinned `widgets/inherited_theme_test.dart` originals
(:31, :147, :207) passed. A real native tap pushes a new route:
its text and icon do not inherit the old route's styles by default.
Popping and pushing the captured child again produces the closest
green 32 px text and blue 48 px icon; the outer values do not leak.
The separate nested-theme cases verify the closest icon style applies
to both icons and a closest text style with no font size does not
restore the outer 48 px size. Native tests inspect the actual mounted
paragraph styles, including whether the size was explicitly supplied.

`InheritedTheme::capture` takes the nearest marked scope of each type,
without subscribing or copying the source subtree. It can capture
built-in neutral widget themes or a custom value published by
`InheritedTheme::scope`. A supplemental pinned probe changes the
source value from 2 to 3 and later recaptures a wrapped snapshot;
the target still sees 2 and does not see an unmarked inherited value.
The four native cases and nineteen adjacent text, icon, and inherited
scope tests passed. The authored reference adds no original-case credit.
