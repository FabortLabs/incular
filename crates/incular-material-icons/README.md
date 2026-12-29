# incular-material-icons

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | The Material icon set: the outlines and names of Flutter's `Icons`. |
| API class | application; `incular-material` re-exports it, and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available. |

Every icon of Flutter's `Icons`, 8,825 in the filled, outlined, rounded and
sharp styles, under the name it has there in capitals: `Icons.add_outlined`
is `Icons::ADD_OUTLINED`. The outlines are those of the `MaterialIcons` font
that Flutter ships, kept as path constants. An application contains only the
icons it names, so there is no icon font to load or to cut down.

```rust
use incular_material_icons::Icons;
use incular_widgets::{Icon, Widget};

let add: Widget = Icon::new(Icons::ADD).size(18.).into();
// An icon is a widget by itself, 24 px or the size of its `IconTheme`.
let back: Widget = Icons::ARROW_BACK.into();
```

Icons that point along the text, such as `ARROW_BACK`, are mirrored in
right-to-left text, as in Flutter.

`scripts/material-icons.py` generates the constants. The icons are
Copyright Google LLC, under the Apache License 2.0.
