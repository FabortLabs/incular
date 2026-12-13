# Finding the mounted two-dimensional scroll positions

All 24 pinned reference expansions passed across six platforms for each of
the four originals in `widgets/two_dimensional_viewport_test.dart`.

| Line | Native result |
| --- | --- |
| 786 | A mounted descendant resolves the same live grid state with `of` and `maybe_of`. Outside a grid, the optional lookup returns none and the required lookup reports the missing ancestor. |
| 828 | The descendant's horizontal and vertical getters return the same actual attached controllers as the mounted grid. Both start at zero; moving each changes only its own reported position. |
| 848 | Default construction installs two non-null, independently attached controllers with separate identities. A compatible view rebuild may replace both controllers without leaving an old attachment or stale lookup result. |
| 873 | Checked configuration rejects a vertical direction for the horizontal axis, a horizontal direction for the vertical axis, or both, without changing valid stored directions. Native errors identify the invalid axis. |

The scope is inherited through retained build and render contexts without
inserting additional grid child elements. The native Rust model exposes
the two positions directly instead of constructing two nested framework
widgets. Focused scope, restoration, resize, wheel and retained advanced
scrolling tests passed using one offline build job and serial tests.

## Keyboard scroll ownership inside a nested grid

The authored pinned `two_dimensional_keyboard_owner_test.dart` uses
real Flutter shortcuts with an inner two-axis scrollable inside a
separately controlled vertical list. Right moves the grid's
horizontal position 50 px. Page Down from the same focused cell
moves neither axis nor the outer list: the nearest position is
horizontal before the action checks the intent's axis. Focus stays
on the cell. From a focused sibling outside the grid, Page Down
moves the outer list 480 px, leaving grid offsets alone.

The mounted native grid previously skipped its two-dimensional
ancestor when resolving a keyboard scroll action. Its Right intent
left all positions at zero. The action now finds the grid's inner
horizontal position without changing pointer, selection-scroll,
or drag arbitration. The native check invokes the live action for
Right, sends actual Page Down events, and compares all three
controller offsets plus focus ownership. The authored probe does
not add an upstream registration or claim parity for a custom
two-dimensional increment calculator.

## Custom keyboard increments use the live position

The authored pinned `two_dimensional_keyboard_increment_test.dart` changes
the same mounted grid's calculator and invokes its horizontal line
action. The first callback receives Right, Line, offset zero and an
800 px viewport and moves by exactly 37.5 px. The perpendicular page
action does not call it. After rebuilding with a calculator that
returns zero, the callback receives the current 37.5 px offset and
does not scroll. Removing the calculator restores the default
50 px increment, ending at 87.5 without losing focus.

The native `TwoDimensionalScrollView::increment_calculator` now exposes
the same option on the retained view. All 21 focused native keyboard,
primary-position and pointer-contact tests passed, including retention
of the focused cell at each replacement. This is authored evidence
for one customization in the upstream :1047 fixture; the combined
registration remains partial.
