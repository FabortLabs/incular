# Spell-check toolbar replacement and deletion

The two pinned `widgets/editable_text_test.dart` originals at :16757
and :16820 passed. The Incular comparison uses the same text and two
caret policies through neutral toolbar builders, not either design
system's painter.

Both native toolbars show the actual `sets` button. A pointer tap
replaces `tset test test` with `sets test test`. The move-to-end policy
collapses the caret at offset 4; the preserve policy keeps the
selection base at zero. The latter starts with composing range 0..4,
and a second pointer tap on its opt-in Delete action yields
` test test` with the caret at zero. Native also checks that the
focused editor is not detached or replaced. All eight focused
spell-check toolbar tests passed.
