# Mouse cursor for selectable Text

The two exact Flutter originals in `widgets/text_test.dart:1768,1832`
passed. The mounted Incular mouse sees the I-beam only over Text
accepted by its selection boundary. A disabled boundary and a label
outside the region do not opt in. Per-glyph TextSpan cursors retain
priority, and an enclosing MouseRegion does not mask the text cursor.

The nearest DefaultSelectionStyle now provides its mouse cursor alongside
the color properties. The merge operation keeps a parent's cursor when
only a color is changed. Updating that parent while the mouse is still
over the same label refreshes its per-device cursor without pointer
movement. This doesn't change the editing insertion caret.

Eight focused native span-cursor checks and four adjacent selection
painting checks passed. The three existing exact text hyphen-forwarding
cases passed again and did not add coverage.
