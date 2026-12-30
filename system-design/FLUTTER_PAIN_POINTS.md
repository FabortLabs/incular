# Flutter pain points Incular could solve

Incular follows Flutter's behavior. This page lists places where Flutter's
users struggle and where Incular can do better instead of only the same. Each
entry says what Incular has today, and what is still missing. The order
is a recommendation: impact first, then how well it fits what exists.

## Do first

1. **State without a package war.** Flutter leaves state to `setState` and a
   dozen competing packages. Incular has `#[derive(Store)]`, which gives every
   field of a struct its own signal, `store.provide(child)` to pass one down and
   `Store::<T>::of(context)` to find it. A change to one field rebuilds only its
   readers, and a store can be a field of another. Still missing: generic
   stores, field names in DevTools, and memos cached in nested builders
   (`INCULAR-GAPS.md`).
2. **Server data.** Every Flutter app rebuilds caching, retries, refresh and
   "loading, error, data" by hand or with a package. **Built:** `Query`, a key
   and an async loader with a policy, and `QueryCache`, which shares results,
   loads stale ones again on focus, retries with backoff, pages, and shows
   changes before they are saved. Still missing: loading again when the network
   returns or at an interval, saving the cache to disk, and queries in DevTools.
3. **Local storage.** `shared_preferences`, `path_provider`, secure storage and
   a database are four plugins in Flutter. **Built:** `Preferences`, a `Store`
   that loads before the first frame and saves the fields that change, and
   `Secrets`, small values in each system's own store, which says that a browser
   has none. Still missing: a database, and seeing changes from another tab or
   process while running.
4. **Pixel tests that agree everywhere.** Flutter goldens differ per system, so
   teams run them on one machine in CI. Done: `incular::testing` renders
   offscreen with bundled fonts, a software adapter and a clock the test moves.
   `assert_matches_image` has a perceptual tolerance and a diff picture, and
   `cargo incular test --update` saves what changed.
5. **Point out needless rebuilds.** `Keep` skips a subtree whose inputs are
   unchanged, but nothing says where one is missing. Add a lint in DevTools that
   names builders rebuilding with equal output.

## Desktop, where Flutter is weakest

6. **A real data table.** Done: `DataGrid` in the controls crate draws only the
   cells on screen, over the two-dimensional viewport. Still open: moving
   columns by dragging, several separate ranges, pasting, rows of different
   heights and grouped rows.
7. **A tree view**, done: `TreeView` in `incular-controls` has virtual rows,
   lazy branches, range selection, the usual keys and drag and drop, also
   between trees. DevTools still uses its own private one.
8. **Dockable panes and tabs that tear off** into windows, done: `DockArea` in
   `incular-controls`, with a layout that saves as text. Flutter cannot do this
   without native code. Dragging a window's tab back does not work on Wayland,
   which hides window positions.
9. **Installers and updates.** Flutter stops at a folder of files on desktop.
   `cargo incular package` makes signed MSIX, DMG, AppImage and Flatpak files,
   and `incular::updates` lets the app update itself from a signed feed and go
   back when a version fails.
10. **Printing and PDF.** Flutter needs packages with a widget set of their
    own. **Built:** `incular::pdf` writes ordinary widgets to a file through
    the same paint commands, and `incular::printing` opens each system's print
    window. Still missing: clickable links, a structure for screen readers, and
    a layout that follows the paper chosen in the print window.

## Everyday friction

11. **Forms.** Validation in Flutter is strings and callbacks, and async checks
    are manual. Incular has `#[derive(TypedForm)]`, which makes a form of a
    struct: typed values and errors, checks that wait on a server, unsaved
    changes, and focus on the first error. Still missing: nested structs and
    lists of rows, and restoration of a half-filled form.
12. **Typed routes.** `go_router` needs code generation for typed parameters.
    Incular has `#[derive(Routes)]`, which parses and prints the paths of an enum
    and checks them at compile time, and `AppRouter`, which shows their pages.
    Still missing: transitions between the pages, a result from a pushed page,
    and tabs that each keep a stack.
14. **Translations checked at compile time.** Missing keys and wrong arguments
    should not compile, and one language should load at a time. `translations!`
    does both, and checks plural cases, for the texts of an application. The
    texts that Material widgets bring along are still English.
15. **Embedded native views.** Web views and maps are Flutter's slowest and most
    fragile area. Android, iOS, macOS and browsers place them above everything
    else today; [MOBILE.md](MOBILE.md) section 16.1 describes how to draw over
    them, and Windows and Linux have none.
16. **Long documents.** A Flutter editor lays out its whole text on each change,
    so large files stutter. Lay out by line and keep the text in a rope, then offer a
    code editor and a rich text editor on top.

## Already better than Flutter

Keep these when working on the list above: chained animation (`animate`),
responsive values and utility styling, one language for the app and the engine,
`Keep` for unchanged subtrees, frames that skip unchanged work down to the GPU,
native windows of every kind, single-instance launch, tray icons and global
shortcuts without plugins, layout errors that name the widget, its source line,
its limits and the fix.
