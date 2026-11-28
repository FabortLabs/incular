# Selection handles in a right-aligned overflowing editor

The exact pinned `widgets/editable_text_test.dart:7186` registration
passed. Its name says RTL, but the fixture right-aligns Latin text in
an LTR context. A neutral WidgetsApp probe retains that distinction,
the same string, a 100-pixel viewport, and the tap at (20, 10), using
unadorned selection handles. The collapsed tap followed by word
selection keeps the field focused, selects offsets 0 through 5, shows
both handles, and puts their endpoints at logical x = 0 and x = 70.

The mounted Incular control reaches the same result through real touch
tap and hold events. It verifies focus, the selection, both handle
directions, and the exact endpoint coordinates with the pinned
Flutter Ahem font. It compares the editor's geometry and interaction,
not the Material handle artwork. Scrolling individual handles out of
view is checked separately from this initial placement.
