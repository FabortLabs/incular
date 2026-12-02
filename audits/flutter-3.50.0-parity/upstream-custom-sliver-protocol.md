# Custom sliver paint positions after an overshooting drive

The exact `widgets/slivers_protocol_test.dart:20` passed. The
native comparison implements the original custom RenderSliver laws,
rather than substituting persistent headers. Normal slivers report
a 550 px scroll extent; the two overlapping slivers each report
200 px and may paint at least 100 px without advancing layout
by that amount. A nonpainting keyed mount in each native sliver
lets the test read its actual layout placement independently
of the local child offset.

The same 600 px viewport starts at 0 and has range 0 through 1,450.
A linear request to reach 10,000 px over 60 seconds stops at 1,450
without extending the range or leaving the drive active. The final
viewport paint positions are exactly 0, 0, 0, 0, and 50 px.
This pairs the original range and physical parent-data behavior
with actual retained geometry, not merely a check of trait names.
