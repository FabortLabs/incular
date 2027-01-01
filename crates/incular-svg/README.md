# incular-svg

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | SVG pictures: reading files and drawing them as paint commands. |
| API class | application; `incular` re-exports it as `incular::svg`, and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Available; text, embedded images, patterns, filters, markers and animation are left out and reported. |

`SvgPicture` reads an SVG file and draws it at any size with the paint
commands everything else in Incular uses, so it is sharp on every platform.
Apps show one with the `Svg` widget of `incular-widgets`.

```rust
use incular_svg::{SvgColors, SvgPicture};

let picture = SvgPicture::parse(
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor">
        <path d="M5 12h14M12 5v14"/>
    </svg>"##,
)?;
assert_eq!(picture.size().width, 24.);
assert!(picture.uses_current_color());
// Three times the size, with curves prepared for it.
let commands = picture.draw(3., SvgColors::default());
assert!(!commands.is_empty());
# Ok::<(), incular_svg::SvgError>(())
```

## What is drawn

- `path`, `rect`, `circle`, `ellipse`, `line`, `polyline` and `polygon`, with
  fills, strokes, dashes, joins, caps and `paint-order`.
- `g`, `a`, `switch`, nested `svg`, `defs`, `symbol` and `use`.
- Linear and radial gradients with every unit, transform and spread method.
- `clip-path`, `mask`, `opacity`, `mix-blend-mode` and `isolation`.
- Presentation attributes, `style` attributes and `<style>` sheets with type,
  class, id, descendant and child selectors.
- `currentColor`, and a tint that draws the whole picture in one color.

`SvgPicture::skipped()` lists what a file uses beyond that, with the line it is
on: text, embedded images, patterns, filters, markers, animation,
`foreignObject`, values that aren't read and references to nothing. Turn text
into outlines when exporting.

## Files from strangers

Nothing outside the file is loaded, scripts are ignored and entities a file
declares are not expanded. Files are limited to 16 MiB, 100,000 elements and
128 levels.

A small file can still ask for a lot, through `<use>`, dashes, clips, style
sheets and gradients. So each picture has one budget, for reading and for
drawing, that everything in it is paid from: text, elements, shapes, segments,
places where outlines cross and layers. It is enough for about 60,000 plain
shapes, or 15,000 detailed ones with a fill and a line. Layers are left
out before shapes are. A picture that uses the budget up is drawn up to there,
and `skipped()` lists `SvgFeature::TooComplex`.
