# SelectionListener tracks offsets across an inline widget

`widgets/selectable_region_test.dart:5939` combines a 13-unit literal
prefix with a shaped WidgetSpan child. A forward drag reports
`0→1`, `0→10`, and `0→23`; a click in the child collapses at `16→16`.
A backward drag reports `17→0` through release, and clicking the
literal start collapses at `0→0`. The child contributes its visible
text; a synthetic object replacement character contributes no offset.

The pinned Flutter test and the native SelectionListenerNotifier
regression passed.
