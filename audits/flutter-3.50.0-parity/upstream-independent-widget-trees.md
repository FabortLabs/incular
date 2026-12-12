# Independent widget trees

The four unchanged originals in
`widgets/independent_widget_layout_test.dart` passed. Four retained
Rust tests exercise the same isolation at the local Runtime boundary;
they do not present the offscreen display list to an OS window.

- Constructing and framing the offscreen tree produces no wake or
  new frame request on the already-settled visible runtime.
- The two instrumented builders pass the original counter sequence
  in both pump orders. Marking each dirty does not rebuild it
  immediately, and pumping one tree leaves the other's pending work.
- After both have pumped for autofocus, each root has its own
  primary focus. Dropping the offscreen runtime does not clear the
  other root's focus.
- Clearing an offscreen parent's content drops the mounted state
  once and leaves the same root with no children.

The adapter API and state destruction idiom differ: Flutter uses
RenderObjectToWidgetAdapter and a dispose hook, while Incular uses a
separate local Runtime and drops the mounted state. These are four
behavioral comparisons, not claims that Dart's adapter API exists.
