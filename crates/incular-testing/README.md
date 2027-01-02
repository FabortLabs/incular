# incular-testing

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Headless application tests and picture tests that agree on every system. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Tests run on Windows, macOS and Linux and can show the app as any platform does; elsewhere pictures compare in memory, and browsers cannot read frames back. |

Tests for Incular apps that need no window. Applications use it as
`incular::testing`, behind the facade's `testing` feature:

```toml
[dev-dependencies]
incular = { version = "0.1", features = ["testing"] }
```

`TestApp` runs an app inside a `#[test]` function. `assert_matches_image`
compares what it shows with `tests/pictures/<name>.png`, and
`cargo incular test --update` saves the pictures that are missing or changed.

```rust,no_run
use incular_testing::{TestApp, assert_matches_image};
use incular_widgets::Text;

let mut app = TestApp::new(|_| Text::new("Hello").into()).size(320., 200.);
assert_matches_image(&mut app, "hello");
```

## Why one picture fits every system

- **Fonts:** text uses the bundled Inter and the fonts a test adds, never the
  system's. A character without a font fails the test.
- **Renderer:** frames come from the system's software renderer (WARP on
  Windows, Mesa's lavapipe on Linux), and from the GPU on macOS, which has
  none. Linux needs Mesa's Vulkan drivers (`mesa-vulkan-drivers` on Debian and
  Ubuntu).
- **Platform:** widgets follow Linux conventions unless the test picks another
  platform, whichever system runs it.
- **Time:** the app's clock stands still except when the test moves it, so an
  animation is always at the same point.
- **Tolerance:** colors may be off by a shade, and an edge may cover a little
  more or less of the pixels it crosses. An edge that moved by a pixel, or a
  thin line that vanished, does not match.

Framework timers (`incular::runtime::sleep`) in tasks started by a TestApp
follow its own clock. `advance` visits each timer deadline; settling is
bounded even with a repeating timer. External I/O, Tokio timers used
directly, and blocking work keep real time. Give the app a stand-in for its
services.

Pointer actions use the retained input pipeline: `drag`, `fling`,
`long_press`, `double_tap`, `right_click`, `pinch` and their coordinate
forms. A plain string finds exact text or a semantic label. Duplicate
best matches are errors; use `Finder::key("id")`, `Finder::contains_text("part")`,
`Finder::role(role)` or `Finder::text("Add").nth(1)`. `assert_accessible`
checks the semantic tree's tap target size, labels and important leaf
descriptions. It is a limited guideline check, not a full accessibility audit.

`cargo incular test` reads the outcome of each check from the file named by
`INCULAR_PICTURE_LOG`. Without the tool, `INCULAR_UPDATE_PICTURES=1 cargo test`
saves pictures.
