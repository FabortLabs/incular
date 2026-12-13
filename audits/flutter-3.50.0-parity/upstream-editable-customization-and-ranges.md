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
- **:11088 (match):** An application-owned controller builds the
  editor's literal span with its live mounted context. It reads the
  inherited RGB (1, 2, 3) accent and the display list paints exactly that
  glyph color. The native regression then changes both the inherited
  accent and text and observes the new color on the same editor.
- **:18492 (match for the delegating controller case):** An
  application-defined adapter forwarding to shared editing state mounts
  without error, autofocuses, and accepts actual input. Incular uses a
  Rust controller adapter rather than exposing every internal editor
  method as a virtual function.

The span hook cannot substitute different plaintext or inline objects
for the controller's current text. Obscured editors never send their
plaintext through this hook. Toggling obscuring retains the same
editor and focus and does not invoke the custom callback while concealed.
A separate paint probe covers the uniform-style path where shaping
omits per-range colors.

Both pinned Flutter originals and 51 focused native checks passed.
