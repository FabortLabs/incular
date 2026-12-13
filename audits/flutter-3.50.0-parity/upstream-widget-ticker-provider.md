# Widget ticker scheduling and lifetime

All 11 pinned registrations in `widgets/ticker_provider_test.dart`
ran unchanged on the Flutter Linux tester. Incular exposes the same
single-use and multi-ticker lifetime behavior through an owned Rust
provider rather than inheritance. These comparisons exercise real
controllers, scheduled callbacks, mounted policy and diagnostics.

| Original | Evidence |
| --- | --- |
| :12 TickerMode | Exact pending transient callback counts 0 → 1 → 0 for the same mounted repeating controller. Disabled mode also stops changing the value and stops requesting frames. Formatting the descriptor succeeds. |
| :29 navigation | A real animated route produces two transient callbacks during both transitions, zero after it covers the old route, and one after it is popped. The old ticker stops producing values while covered and resumes when uncovered. Flutter reports 2 immediately after push and 1 immediately after pop; native reports 1 and 0 until the outlet presents the next frame. This is a measured timing difference. |
| :51, :249, :258 unused/late lifetime | The mounted single provider can be formatted and unmounted unused. In the single and multi fixtures, an actual provider-backed controller is lazily created during owner disposal and immediately disposed, then the provider closes. No transient callback or retained owner survives. |
| :63 single capacity | A second controller allocation fails with all three original diagnostics, Hint level, and exact deep text. A supplemental control drops the first ticker and still rejects a second allocation. |
| :102, :145, :188 active disposal | A live controller in each mounted provider produces the original four diagnostic parts with the offending ticker property. The full asserted debug text prefix matches after normalizing the identity hash. The rejected disposal leaves the ticking controller and its callback intact; closing it and retrying succeeds. :102 and :145 are identical original registrations. |
| :233, :240 formatting | Mounted owners have deliberately observable display implementations. Allocating one or two real controllers through their type-named provider does not call application owner formatting. |

The mounted owner follows inherited TickerMode changes without replacing
its controller. A muted active ticker still blocks disposal and resumes
after unmuting; a successful provider resync transfers the timeline and
does not retain the replaced ticker. The nine new original comparisons,
19 runtime tests and seven animation and ticker controls passed.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_widget_ticker_provider --test flutter350_ticker_regressions \
  --test flutter350_visibility_ticker_mode -- --test-threads=1
```

## An idle route outlet requests a presentation

The pinned `idle_route_frame_request_test.dart` reports frame demand
immediately after both push and pop. Before the native fix, the route
stack changed but an idle attached outlet did not tell its runtime that
it needed another frame. A newly admitted revision now requests one
presentation from the owning runtime, not from another runtime on the
UI thread. After the transition settles it idles again. A rejected
presentation does not spin; a later valid revision can request a frame.

This does not queue a fake ticker. As documented for :29, the native
transition controller starts on the next presentation, not at the
navigation call. The authored demand check adds no upstream credit.
Twenty-two focused native checks passed. The larger RouteOutlet module
had the same 98 passes and nine failures at the unchanged parent and
with the fix, including the same failure locations.

## Raw ticker takeover preserves both runs on rejection

The pinned authored probe starts two raw tickers, runs their first
two frames, and attempts to absorb the donor into the active
destination. Flutter rejects this before touching either run. Both
tick again at 32 ms and normally complete their original futures.

Before the Incular fix the donor stopped, the pending callback count
fell from two to one, and the destination's original future never
completed. The public raw method now guards the destination before
touching either run, with a debug assertion and a checked Rust entry
point. The native regression inspects completion rather than awaiting
a potentially lost future. A separate successful transfer keeps the
donor timestamp and original future, moves the 32 ms callback to the
recipient, and resolves the future when that recipient stops.
These are supplemental checks and do not add original registrations.

## Named-route ticker admission timing

The unchanged :29 original and the authored idle-route probe passed
again. The native replay now resolves "/test" through its real
registered route factory. Push requests presentation before the new
element exists; reverse playback wakes an idle outlet before the
popped element is retired. Both transitions retain the original home
element. Its ticker stays muted after the named route covers it and
resumes after that route finishes popping.

The six callback counts after push, first presented frame, settled
push, pop, first reverse frame and settled pop are Flutter
[2, 2, 0, 1, 2, 1] versus Incular [1, 2, 0, 0, 2, 1]. This is a
paired scheduling difference: native queues presentation immediately
but does not start the transition ticker before admitting the frame.
No synthetic callback was added. Twenty focused native tests passed.
