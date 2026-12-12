# List and custom-scroll motion through a geometry change

The pinned `widgets/scroll_view_test.dart:890,916` scenarios passed
on Linux and in the native tree.

- Shrinking a ListView from 30 to 15 rows while its fling starts
  settles on the new 2,400px boundary. The native regression uses the
  same 50 nonzero pointer steps at 20ms intervals, releases at 4,000px
  with the ballistic activity live, then replaces the descriptor.
- A CustomScrollView's first tap reaches Alabama. A 4,000px touch drag
  then places Massachusetts at (400, 100), and the next tap reaches
  that row rather than the previously materialized one. The native
  scroll previously jumped to 4,760px during measurement.

The explicit SliverChildListDelegate now lets agreed leading-row
measurements set the provisional coordinate scale for deep seeks.
This reuses the existing measured estimate without prescanning the
whole list. It does not impose that policy on an arbitrary standalone
builder, whose varying extents still retain their own corrections.

Both exact original cases and all 41 focused native notification and
group controls passed. The wider list and transfer targets retained
the same 31 and six older failed assertions, with no new failures.
