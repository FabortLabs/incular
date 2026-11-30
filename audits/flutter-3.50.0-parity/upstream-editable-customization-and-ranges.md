# Editable customization, graphemes, and composing ranges

Five selected originals passed in pinned `widgets/editable_text_test.dart`.
The focused native editing, composing, and keyboard-channel suites passed.

- **:6037 (match):** The mounted rendering for `Hello World` uses the
  custom italic style rather than the default, verified on the retained
  editor's actual typography. Incular composes and styles an editor
  instead of subclassing an editable widget.
- **:11471 (match):** A real input event and change callback preserve
  the family emoji as one extended grapheme, not three emoji code
  points. The public count uses the same ICU segmentation as the
  editor's caret boundaries.
- **:11607 (match):** Debug controller construction and assignment both
  reject reversed and past-end composing ranges and report a composing
  diagnostic. A failed assignment preserves the current value.
  An absent range is expressed as `None` instead of negative indices.
  The inbound platform range validation remains tested separately.
- **:11088 (partial):** An editor built from a mounted context reads
  the inherited RGB (1, 2, 3) accent and emits that actual glyph
  color, but there is no native controller-owned `buildTextSpan`
  callback accepting the live context.
- **:18492 (open):** Flutter accepts an application-defined
  implementation of its controller interface. Incular takes a concrete
  shared Rust controller; an application wrapper can hold it, but an
  alternate implementation is not tested or claimed.
