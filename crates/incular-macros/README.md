# incular-macros

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Derives, `asset!` and `translations!`, which check an app's files, for the facade. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; applications use the macros through `incular`. |

Rust requires procedural macros to live in a crate of their own. Applications use
them through the `incular` facade, whose paths the generated code names, so a
crate that uses them needs `incular` as a dependency under that name.

- `#[derive(Store)]` turns a struct with named fields into shared application
  state with one signal per field. See `Store` in `incular-runtime`.
- `#[derive(TypedForm)]` turns one into a form with typed values and errors.
  See `TypedForm` in `incular-runtime`.
- `#[derive(Routes)]` reads the paths in `#[route("/notes/{id}")]` into an enum
  and prints them, and `#[derive(RouteParam)]` lets a field-less enum stand in
  one. See `Routes` and `AppRouter` in `incular-navigation`.
- `asset!("assets/logo.png")` is that path, and a compile error when the app
  has no such file.
- `translations!` reads one file of texts per language and writes a struct with
  a method for each message. It does not compile when a language lacks a message
  or uses other arguments. `incular-messages` parses the texts, here and when
  the application runs.
