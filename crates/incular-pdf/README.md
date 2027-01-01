# incular-pdf

| Contract | Status |
| --- | --- |
| Ownership | PDF export of widgets and scenes, with a CPU rasterizer for what a PDF cannot express. |
| Support | Every platform; it calls none. |
| API class | application; reached as `incular::pdf`. |

Lays widgets out on paper and writes their paint commands to a PDF file. Text
stays text that can be selected, and shapes stay shapes. Apps reach it as
`incular::pdf` with the `pdf` feature of `incular`.

```rust
use incular_pdf::{Document, PageFormat, Pdf, PdfError};
use incular_widgets::Text;

fn report(rows: &[String]) -> Result<Pdf, PdfError> {
    Document::new("Report")
        .footer(|page| Text::new(format!("{} of {}", page.number, page.total)))
        .flow(PageFormat::A4, rows.iter().map(|row| Text::new(row.clone())))
        .build()
}
```

The [`krilla`](https://crates.io/crates/krilla) crate writes the file and embeds
the glyphs of each font that are used. `incular-printing` prints it.

## Inside

- `document` lays out pages, each piece with a `Runtime` of its own.
- `paint` turns a scene's commands into PDF objects.
- `picture` draws the groups that have none, such as a blur, into an image on
  the CPU. It is exact and slow, and only for a part of a page.
- `scope` finds where a group ends, and whether it has to see what is below it.
  On the page itself a picture then includes that; inside another group, the
  whole outer group becomes the picture.
- `font` reads the characters of glyphs back from the font, since a glyph run has
  no text: from its character map, then from the ligatures and joined forms of
  its substitution table.

Not written: frames of external textures, which live on the GPU, color emoji
inside a part that becomes a picture, and a document's structure for screen
readers (tagged PDF). Links are not clickable yet.
