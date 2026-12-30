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
   readers. Still missing: nested and generic stores, field names in DevTools,
   and memos cached in nested builders (`INCULAR-GAPS.md`).
2. **Server data.** Every Flutter app rebuilds caching, retries, refresh and
   "loading, error, data" by hand or with a package. Add a `Query`: a key, an
   async loader and a policy, with shared results, refetch on focus, retry with
   backoff, pagination and optimistic updates. It can stand on the runtime's
   tasks, which already cancel with their owner. Keep server data out of
   `Store`: a cache of its own, passed down with the same `provide` and `of`,
   holds one signal per key. A store's fields can then be part of a key.
3. **Local storage.** `shared_preferences`, `path_provider`, secure storage and
   a database are four plugins in Flutter. Incular saves only restoration data
   today. Add a typed `Preferences` value that is a signal, and a
   keychain-backed `Secrets`. `Store` covers the state: a `StoreState` that is
   also `Serialize` and `Deserialize` can load through `Store::new`, and one
   effect that reads `store.get()` can save it after a change.
4. **Pixel tests that agree everywhere.** Flutter goldens differ per system, so
   teams run them on one machine in CI. Incular can render offscreen with
   bundled fonts, and accepts a software adapter. Ship `assert_matches_image` with a
   perceptual tolerance, a diff picture and a `cargo incular test --update`.
5. **Skip unchanged subtrees.** Flutter relies on `const`; Incular has no
   counterpart, which `INCULAR-GAPS.md` records. Add `Keep::new(inputs, build)`,
   which keeps the subtree while its inputs compare equal, and a lint in
   DevTools that names builders rebuilding with equal output.

## Desktop, where Flutter is weakest

6. **A real data table.** Flutter's `DataTable` builds every row, and
   `TableView` is bare. Build one on the two-dimensional viewport: virtual rows
   and columns, sticky headers, resizing, sorting, range selection, keyboard
   navigation, copy as text and inline editing.
7. **A tree view** with virtual rows, keyboard navigation and drag and drop.
   DevTools already contains a private one to start from.
8. **Dockable panes and tabs that tear off** into windows. Satellite windows,
   parents and cross-window placement now exist; Flutter cannot do this without
   native code.
9. **Installers and updates.** Flutter stops at a folder of files on desktop.
   `cargo incular` builds and runs apps; add `package` for signed MSIX, DMG,
   AppImage and Flatpak files, then an updater with rollback.
10. **Printing and PDF.** Replay the same paint commands into a PDF.

## Everyday friction

11. **Forms.** Validation in Flutter is strings and callbacks, and async checks
    are manual. Derive a form from a struct: typed errors, async validators,
    dirty tracking and focus on the first error.
12. **Typed routes.** `go_router` needs code generation for typed parameters.
    Incular has `#[derive(Routes)]`, which parses and prints the paths of an enum
    and checks them at compile time, and `AppRouter`, which shows their pages.
    Still missing: transitions between the pages, a result from a pushed page,
    and tabs that each keep a stack.
13. **Layout errors that explain themselves.** "RenderFlex overflowed" and
    "unbounded height" are the classic Flutter questions. Name the widget and
    its source line, show the constraints it received and suggest the fix.
14. **Translations checked at compile time.** Missing keys and wrong arguments
    should not compile, and one language should load at a time.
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
frames that skip unchanged work down to the GPU, native windows of every kind,
single-instance launch, tray icons and global shortcuts without plugins.
