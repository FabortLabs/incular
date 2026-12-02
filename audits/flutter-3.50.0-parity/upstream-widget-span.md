# Inline widget offsets and scaling

Pinned `widgets/widget_span_test.dart:9` passed. A bare widget supplies
the single UTF-16 object replacement code unit U+FFFC at index zero.
A nested span after AAA supplies placeholders at indices 3 and 4, and
negative and past-end indices return no unit.

The new native query follows the actual text and widget leaves without
allocating a flattened string. An extra native capture checks both
surrogates of an astral character, a nested empty wrapper, a Unicode
accented character, and that accessibility speech labels do not change
stored text offsets. All 14 focused text span and layout placeholder
tests passed. This does not change grapheme-based cursor movement.
