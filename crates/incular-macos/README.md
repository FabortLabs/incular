# incular-macos

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | macOS desktop entry and native services over the shared desktop host. |
| API class | backend; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Desktop adapter; macOS runtime behavior requires macOS validation. |

macOS adapter for Incular's shared desktop shell. `incular-desktop` owns the
common Winit/WGPU/AccessKit runner; this crate is the ownership boundary for
AppKit-specific lifecycle, menus, titlebar behavior, and native services.

The display service derives physical usable bounds from `NSScreen.visibleFrame`
as per-monitor insets relative to Winit's physical monitor rectangle. This
preserves Winit's top-left coordinate convention while respecting the menu bar
and Dock, including side-mounted Docks.

Native transient hosts remain Winit/WGPU windows but AppKit establishes the
real ownership relationship with `NSWindow::addChildWindow:ordered:` and removes
it before teardown. This keeps popup z-order/movement tied to the owning native
window without leaking `NSWindow` into the shared desktop shell.

An `AppKitView` widget shows a view from `native_views::register_view_factory`,
or of the AppKit class its type names. One transparent layer per window holds
them above the Metal layer and clips each to its slot. AppKit gives them the
mouse and the keyboard.

The `media` feature plays videos and sounds with `AVPlayer`.

The `permission-*` features answer `incular::permissions` with the code shared
with iOS. macOS shows prompts only to an app bundle whose `Info.plist` has the
text; settings open at the page of the permission.

`links::open` goes through `NSWorkspace`.

`incular::notifications` needs `permission-notifications` and an app bundle. It
shares its code with iOS (`incular_host::install_notifications`).

`incular::background` runs tasks while the app does, and keeps their schedules
under the bundle's identifier; outside a bundle they last as long as the app.

The adapter intentionally does not duplicate or source-include another
platform crate's implementation.

## Native document input

Normal editable fields take AppKit's emoji viewer, dictation, long-press
variants, system text replacement and marked-text composition through the
same text controller as the keyboard. The native client reports the current
UTF-16 selection/marked range and bounded requested document substrings.
Invalid surrogate boundaries and stale client/edit snapshots are rejected.
Plain keyboard text and commands are forwarded through Winit exactly once;
a native replacement/composition consumes the key that produced it. The
framework still applies formatting, selection, undo and change notifications.

The bridge extends **only the window's own Winit content view**, and restores
its original class before teardown; embedded native views keep their own
input. Disabled/read-only/hidden editors do not expose document context.
Obscured/password fields and fields with personalized IME learning disabled
keep Winit's existing key/IME composition path. They support direct
asynchronous insertion without reading any surrounding text; explicit range
replacement is unavailable. The system can query at most 65,536 UTF-16
units per substring request. The existing screen-space caret rectangle is
used; arbitrary point-to-character geometry is not implemented.

Try a short ordinary editable on macOS (no platform-specific widget needed):

```rust
use incular::prelude::*;
use incular::widgets::{EditableText, internal::TextEditingController};

fn main() {
    let text = TextEditingController::with_text("A🙂 teh");
    let app = Application::new(move |_| {
        EditableText::new(text.clone()).text_direction(TextDirection::Ltr).into()
    }).unwrap();
    incular::run(app).unwrap();
}
```

Alternatively, run `cargo run -p incular-text-field-example` on macOS.
Select a word after an emoji and replace it, type an ordinary character,
use Control-Command-Space to insert an emoji, compose Japanese text, try
dictation, undo and switch fields/windows mid-composition. Verify a plain
character occurs only once and replacement doesn't alter neighboring text.
Native validation requires a Mac with the relevant system input services.
