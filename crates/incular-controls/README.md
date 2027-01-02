# incular-controls

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Themed Incular controls and visual slots over neutral widgets. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available themed controls; shared behavior consolidates in F. |

Platform-neutral, styled, ready-to-use desktop UI controls and design tokens for the Incular framework.

## Overview

`incular-controls` provides a clean, modern, and accessible control palette built on top of `incular-widgets` primitives without introducing coupling or opinionated styling into the core framework.

### Architecture Separation
- `incular-widgets`: Layout primitives, raw gesture recognizers, semantic roles, unstyled rendering mechanics.
- `incular-controls`: Styled buttons, inputs, toggles, sliders, scrollbars, cards, dividers, and cohesive light/dark `ControlTheme` design tokens.
- `incular-material` is the Flutter-shaped application layer built on these
  controls. `incular-cupertino` and `incular-fluent` remain optional future
  sibling design-system packages.

## Quick Start

```rust
use incular::prelude::*;
use incular_controls::prelude::*;

fn build_ui() -> Widget {
    ControlThemeScope::new(ControlTheme::dark(), Column::new([
        Button::new("Standard Button").on_click(|| println!("Clicked")),
        PrimaryButton::new("Primary Action").on_click(|| println!("Primary")),
        TextField::new(TextEditingController::new()).placeholder("Type here..."),
        Checkbox::new(true).on_changed(|v| println!("Checked: {v}")),
    ]).spacing(12.0))
    .into()
}
```

`From<T> for Widget` is deferred: controls read the nearest
`ControlThemeScope` when retained builders materialize, so nested light/dark
scopes work without threading a theme through every constructor. Compound
parts live in the `checkbox`, `switch`, `radio`, `field`, `tabs`, `menu`,
`dialog`, `popover`, `tooltip`, `select`, and `overlay` modules. The repository
README and this crate README are the durable architecture overview.

`menu::Item` runs its `on_press` on a click, Enter or Space, and `disabled(true)`
takes it out of all three and out of the focus order. Put the items of an open
menu in a `menu::Popup`, which carries the menu role; `menu::Group` carries the
group role.

`context_menu::Trigger` is a secondary-button trigger built directly on the
Widgets `Listener` metadata path. It receives the original `RawPointerEvent`
(including local position and button chord) and never converts a right click
into a primary tap. Menu open state and overlay presentation remain owned by the
normal popup/menu model rather than by a second pointer recognizer.

## Data grid

`data_grid::DataGrid` shows tables of any size. It builds only the cells on
screen, keeps its header and frozen columns in place, and has sorting,
resizing, range selection, copying and editing. Describe each column by its
title and the text it shows for a row:

```rust
DataGrid::new(
    rows, // Rc<[Person]>
    [
        GridColumn::new("Name", |person: &Person| person.name.clone()).flex(1.0),
        GridColumn::new("Age", |person: &Person| person.age)
            .number()
            .sort_by_key(|person| person.age),
    ],
)
```

A `DataGridController` holds the selection, sort order, widths and scroll
position. Material's `DataTable` is a separate, Flutter-shaped widget that
builds every row.

## Dockable panes

`dock::DockArea` shows tabs in resizable splits. The user drags tabs to
rearrange them and tears them off into native windows, or into panels inside
the page where the system has no such windows. A `DockController` owns the
layout, which saves as one line of text. The crate depends on
`incular-platform` for the options of those windows; it opens them through the
`WindowRegistry` of `incular-widgets`.

## Tree view

`TreeController` holds keyed `TreeNode`s, the open branches and the selection;
`TreeView` shows them with virtual rows, lazy branches, the usual tree keys and
drag and drop, also between trees that share a `TreeDragGroup`. The controller
never holds a borrow while it calls the application, so callbacks may edit the
tree. Its sizes are the `TreeTheme` in `ControlTheme::tree`.

## Charts

`chart::Chart` draws line, area, bar and scatter series over one pair of axes,
with a legend, values under the pointer, keyboard use and animation. Drawing
follows the pixels, not the points, so a million points are fine:

```rust
Chart::new([
    Series::bar("Sales", [120, 180, 150]),
    Series::line("Goal", [100, 140, 180]),
])
.x_axis(ChartAxis::categories(["May", "June", "July"]))
```

## W7 retained-control contract

Custom/default visuals do not replace action, focus, editing, selection or
semantic ownership. Theme/state resolution is sparse, and the source-derived W7
ledger fails when public fields, fluent setters or generated builders drift.
`ControlTheme::colors` is the canonical semantic color store; use `palette()`
for the compatibility read view and `with_palette(...)` to replace those tokens.
