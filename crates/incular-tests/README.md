# incular-tests

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | The workspace test binary: every crate's integration tests and the examples' tests, linked once. |
| API class | application; this package only hosts tests and is never published. |
| Support | Development only. Run all integration and private unit tests with `cargo test-all`. |

Each crate keeps its integration tests in `crates/<crate>/tests/`, next to
the code they exercise. Every crate sets `autotests = false` and lists its
test files in `tests/mod.rs`; [`tests/main.rs`](tests/main.rs) mounts those
directories as modules. The workspace compiles and links one test binary
instead of one per test file (about 2,400 before this crate existed).

## Running tests

```text
cargo test-all                                                       # integrations and private units
cargo nextest run -p incular-tests                                  # shared integration suite
cargo nextest run -p incular-tests -E 'test(/^incular_widgets::/)'  # one crate
cargo nextest run -p incular-tests -E 'test(/^incular_runtime::undo_memory::/)'  # one file
cargo test -p incular-tests -- incular_text::label_memory          # without nextest
```

Tests with exact text geometry use Flutter's test fonts, which are not in
this repository. Get them once per checkout, before running the tests:

```text
python scripts/fetch-test-fixtures.py
```

The script puts three files of the pinned Flutter release under
`.tmp/flutter`. In a git worktree it copies them from the main checkout, and
otherwise it downloads them. The Linux CI job runs it before `cargo test-all`.
A test that needs a font fails without it and names the script; it never
returns early, which would pass without checking anything.

On pushes and pull requests, the Linux job reruns failing tests at the
previous branch tip or PR base on the same runner. It lists identical
assertion failures in the job summary. New or changed failures, crashes,
timeouts and build errors fail the job. A manual Build run and local
`cargo test-all` require every executed test to pass.

Tests are named `<crate>::<file>::<test>`, with the crate name in
snake case (`incular_widgets`) and `examples::<example>` for the examples.

Prefer nextest. It runs every test in its own process, as the separate
binaries used to, so process-wide state such as the heap counters, the
environment, Winit's one event loop per process and a crashing GPU driver
stays isolated. `cargo test` runs them in one process, one at a time
(`RUST_TEST_THREADS=1` in `.cargo/config.toml`).

## Adding a test file

Prefer integration tests. When a check needs private implementation state,
keep it in the owner's `tests/unit/` and use a test-gated `#[path]` module
declaration in the owning Rust module. Cargo compiles those files in the
owner's unit target. Include that package in the `test-all` alias. This
keeps private renderer buffers and cache internals out of the public API.

1. Create `crates/<crate>/tests/<file>.rs`.
2. Add `#[path = "<file>.rs"] mod <file>;` to that crate's `tests/mod.rs`.

`tests/registration.rs` fails when a file is missing from its `mod.rs`.
A new crate's `tests/mod.rs` also needs a line in `tests/main.rs`.

Inside a test file:

- Use `incular_tests::alloc` for allocation counts. The binary installs one
  global allocator, so test files must not declare their own.
- Take fonts from `incular_tests::fonts`. The system's default font differs
  between machines, so a test whose result depends on text size registers
  one of these: `flutter_test()` and `ahem()` for exact squares,
  `flutter_test_with(characters)` for other scripts and emoji, `inter()` for
  real letter shapes, and `roboto_slab()` for a variable font.
- Use `concat!(env!("CARGO_MANIFEST_DIR"), "/../<crate>")` for the tested
  crate's directory; `CARGO_MANIFEST_DIR` itself is this crate's.
- `#[cfg(feature = "...")]` checks this crate's features, which mirror the
  tested crates' features of the same name (see `Cargo.toml`).

## Features

The default features match what a workspace-wide `cargo test` used to
enable. `--no-default-features` plus a selection runs the tests that check
behavior without a feature, for example the `cfg(not(feature = "devtools"))`
ones. `vulkan`, `gl`, `preview-watch` and `preview-discovery` are opt-in, as
they were.

## Live window tests

Tests that open native windows still skip unless
`INCULAR_DESKTOP_LIVE_TESTS=1` is set. Run them with nextest: Winit allows
one event loop per process. On macOS they cannot run under the test harness,
which runs tests off the main thread that AppKit requires.
