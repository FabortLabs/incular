# incular-window-harness

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Opens native windows of every kind and checks where they go and how they behave. |
| API class | application; this package is a tool, not a framework re-export surface. |
| Support | Development tool; needs a desktop session. CI runs it on Windows, macOS and Linux (X11). |

## Usage

Opens real native windows and checks what the window system made of them:
modal dialogs, satellites that follow their parent, popups and tooltips at
their anchor, content-sized windows, fullscreen on a chosen display, and on
macOS a native view inside a window.

```sh
cargo run -p incular-window-harness
```

It takes about ten seconds, prints one line per check and exits with 1 when
one fails. Leave the mouse and keyboard alone while it runs: some checks are
about which window is active. CI runs it on Windows, macOS and Linux (X11
under Xvfb with a window manager).

What a window should do in a given situation is covered by unit tests, in
`crates/incular-runtime/tests/flutter350_window_controllers.rs`. This tool
covers only what a window system has to answer.
