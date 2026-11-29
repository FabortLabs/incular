# SliverList materialization and placement without a cache

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`. All five original registrations in `rendering/slivers_block_test.dart` passed.

The two basic list cases now pair the actual retained viewport in both vertical directions. An 800×600 viewport has five variable-list children whose requested sizes are 100×400, with cache extent zero. The native tests check every mounted child and its global origin at the first layout, after an actual relayout, and at offsets 200, 600, 900, then 200 again. Offscreen children are absent from the retained arena, not just hidden from hit tests or eliminated from a picture. Both focused native tests passed.

The other three registrations remain open on Incular. Two manipulate the raw parent-data offset of an existing row and check for corrections once it is out of view and then returns. These are not paid off by the ordinary offset and eviction cases. The third checks the text from a nullable-index, mutable render parent-data record; Incular's retained row and extent protocols do not expose that record.
