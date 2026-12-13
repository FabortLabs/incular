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

## Handlerless spans and pronunciation

The pinned :11, :50, and :114 registrations passed. Rust's
`TextSpanGesture::without_handler` keeps the literal span boundaries:
the semantic children are `root`, `one`, `two`, `three` with no
activation or long-press actions. A tap over a passive span still
reaches the enclosing gesture instead of entering the arena for a
callback that does not exist. The declared recognizer still supplies
Flutter's default click cursor.

With an actual zero-size inline child between literal spans,
the three spoken labels `root`, `one`, and `three` retain their
separate UTF-16 ranges (0..4, 0..3, 0..5), including their inherited
es-MX language or spell-out flag. Twelve focused native tests
passed; the neighboring live tap, long-press, and double-tap
handlers still expose and execute their proper actions.

## Paragraph diagnostics and typography

Pinned :195 passed. The native paragraph exposes the same twelve
explicit diagnostic properties: centered alignment, RTL, disabled
soft wrapping, ellipsis, 1.3× linear scale, one line,
longest-line width, literal text, zh-HK locale, 16-point strut,
first-ascent/last-descent behavior, and hidden hyphens.

The test also inspects the actual retained render configuration.
It carries zh-HK into shaping, honors the height behavior, and scales
the 16-point strut to 20.8 logical units without changing the declared
diagnostic size. A second control verifies that a span's explicit
ja-JP shaping locale takes precedence only for that span.
Nineteen focused native checks passed.
