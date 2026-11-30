# Hosted window view and inherited media metrics

The pinned `widgets/windowing_test.dart:418` test supplies a native
test view with a device-pixel ratio of 2.75 and checks that both
`View.of` and the window's inherited MediaQuery use that view.

The native test delivers actual platform metrics to an application
window without inserting a view or MediaQuery widget. Its underlying
view and inherited MediaQuery observe DPR 2.75 and logical extent
400 × 200 for the 1,100 × 550 native size. A width-only update changes
the full snapshot to 500 × 200 without rebuilding an independent DPR
reader; a later DPR update rebuilds it. A nested explicit MediaQuery
stays at its own 1.25 through both native updates.

The host now publishes the root MediaQuery from the same snapshot as
the implicit hosted view. Its fields remain independently observed.
An unhosted tree still does not fabricate a MediaQuery, and explicit
view or MediaQuery descendants remain nearer than the root snapshot.
