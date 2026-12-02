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
