# Browser and framework selection menus do not compete

* `widgets/selectable_region_test.dart:6522`: when the browser menu is
  disabled, a programmatic toolbar Select All builds the framework
  Copy control; hiding the toolbar removes it without clearing the
  selected text.
* `widgets/selectable_region_test.dart:6552`: the original mobile-web
  long press builds the framework menu. The mounted WASM comparison
  checks both Android and iOS, including when the browser menu toggle
  is otherwise enabled.

The Chrome Incular fixture also right-clicks a known Linux-web word and
checks that exactly `are` reaches the real DOM selection, with no
framework toolbar. Outside page text remains owned by the page. The
host's ordinary event defaults are restored after a single allowed
context-menu event; unrelated or disabled events remain prevented.
The probe models Winit's event order; the actual WASM browser host was
also compiled with its existing wgpu renderer.

The pinned Flutter Chrome originals and the Incular WASM probe passed.
The WASM web host check and 41 focused native selection/context-menu
tests passed without a workspace-wide run.
