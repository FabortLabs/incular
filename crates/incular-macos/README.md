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

Text from the emoji viewer and from dictation arrives without a key press, and
Winit's view drops it unless an input method composes. `text_input` wraps the
view's `keyDown:` and `insertText:replacementRange:` and delivers that text as
an input method's commit.

The `media` feature plays videos and sounds with `AVPlayer`.

The `permission-*` features answer `incular::permissions` with the code shared
with iOS. macOS shows prompts only to an app bundle whose `Info.plist` has the
text; settings open at the page of the permission.

`links::open` goes through `NSWorkspace`. `incular::share` opens the share menu at
the pointer.

`incular::network` shares its code with iOS (`incular_host::install_network`).

`incular::icon_shortcuts` are in the Dock menu, which the application delegate
makes each time it opens. `incular::badge` labels the Dock tile.

`incular::notifications` needs `permission-notifications` and an app bundle. It
shares its code with iOS (`incular_host::install_notifications`).

`incular::background` runs tasks while the app does, and keeps their schedules
under the bundle's identifier; outside a bundle they last as long as the app.

The adapter intentionally does not duplicate or source-include another
platform crate's implementation.
