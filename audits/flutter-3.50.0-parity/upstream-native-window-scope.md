# Native WindowScope properties

Ten pinned regular-window originals passed in
`widgets/windowing_test.dart`. Eight pair: required and optional
content size and title (:682, :792, :902, :1008), the three observed
window mode defaults (:1338, :1514, :1734), and selective activation
rebuild (:1954). A mounted reader sees content size zero before native
metrics, then 320×200 after a 640×400 / 2× acknowledgment. The actual
window title arrives and changes through the native command queue.

Programmatic minimize requests are not reported as achieved state.
The widget sees the confirmed mode only after the platform reports
it. A real native activation rebuilds its subscriber from false to
true without rebuilding the title reader. The subsequent title
operation rebuilds only the title reader. An unhosted widget's
optional lookup returns no fake window. All 20 focused native tests
passed.

:476 and :1118 remain partial: Incular returns retained window data
with a live identity, rather than Dart's controller type; the native
view also starts unactivated until the host confirms it, unlike the
reference stub's initial true.

## Optional window mode lookups

The unchanged regular-window originals :1426, :1624 and :1844 return a
present false value for minimized, maximized and fullscreen, respectively.
The native retained readers also return `Some(false)` in a mounted host
and `None` without a host. Confirming each mode in a complete native
snapshot changes only that mode's reader, leaving the other builders
untouched. Requests and missing platform observations aren't treated as
confirmed changes. The three focused targets passed 12 native tests.
