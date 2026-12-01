# RichText inherited defaults and span behavior

## Device pixel ratio

The three upstream `widgets/rich_text_test.dart` ratio originals
(:240, :268, :293) passed. A mounted native paragraph takes its
MediaQuery's 3× then 4× ratios ahead of the view's 2× value. The
paragraph keeps its element. Without MediaQuery, the visible view
itself provides 3× and updates it to 4× on the same paragraph.

The new `View::without_media_query` mode preserves view identity
and metrics without synthesizing its own MediaQuery, mirroring the
raw-view fixture. LookupBoundary hides that view from the fallback
query, so a raw view under an ambient 3× runtime gets 1×. A separate
control keeps the usual inheritance across LookupBoundary: an
explicit ancestor MediaQuery still supplies 4×.
