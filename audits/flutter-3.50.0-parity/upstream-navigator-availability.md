# Mounted navigator availability notifications

The exact `routes_test.dart:2674` Flutter original and native counterpart
both deliver exactly one false notification for one unguarded initial
route. The native outlet bubbles it through actual mounted listeners
after a successful frame commit; the inner listener can consume it.
Additional cases exercise real Back with push/pop, quiet frames and
a synchronous listener that starts another navigation without seeing
a half-committed tree.

A retained PopScope that switches from allowing to blocking and back
changes the observed availability to true then false without adding a
route. Both the authored pinned Flutter probe and mounted native
counterpart verify the actual Back outcomes. Four direct tests and
eleven mounted PopScope and nested Back controls passed.

The exact legacy `routes_test.dart:2705` WillPopScope original also
passed on Flutter. The native PopScope equivalent only verifies the
observable capability change; deprecated asynchronous WillPopScope and
its initial same-frame notification sequence remain open. Host delivery
of the Android SystemNavigator ownership bit is also separate.
