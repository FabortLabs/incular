# WidgetsApp diagnostic overrides

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/app_overrides_test.dart`.

## Debug banner

The unchanged control and banner cases (:22, :52, :64) passed. The native
`flutter350_debug_visual_controls` fixture builds an actual `WidgetsApp`,
lays out and paints its current route, and examines the emitted fills.
It also checks the performance overlay mount point is absent in these
cases. The default enables the debug banner; setting the app-wide override
to false removes its paint without hiding the route; restoring the override
restores the banner. An individual app that opts out stays banner-free
regardless of the global setting.

The policy is thread-local to the UI thread (Flutter's equivalent is
isolate-local). It applies when WidgetsApp builds the shell, does not
schedule a rebuild by itself, does not suppress a standalone
`CheckedModeBanner`, and never adds banner paint in release builds.

## Performance overlay

The original override-on and override-off cases (:30, :41) passed unchanged.
Incular's default remains off. The UI-thread override enables the overlay
for a WidgetsApp that did not opt in; restoring it to false suppresses
the overlay unless that app requested it. In both states the app's route
renders and the debug banner keeps its independent policy.

An opted-in app paints one live panel through the normal retained runtime
without a manual installation call. The native fixture observes real
presented-renderer metrics through the performance hub in Normal profiler
mode. Without an overlay the hub does not publish renderer snapshots.
Removing the panel releases its inherited observation, and restoring it
reattaches without another window. The explicit, manually installed
overlay continues to follow its original profiler-mode contract; its
retained relocation test also passes.

The comparison concerns the overlay switch, independent debug banner, and
the presence of a live overlay. It does not claim that the diagnostic UI
draws the same graphs or type as Flutter's performance overlay.
