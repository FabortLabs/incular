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
