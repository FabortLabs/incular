# Image constructors and logical cache dimensions

The unchanged widget registrations at `widgets/image_test.dart:2909,
2925, 2941, 2953` passed. They check the logical cache size flag reaches
Flutter's resize provider from the network, asset, memory, and file
constructors.

Native tests mount the corresponding public conveniences under a DPR of
2 and actually decode the same 50 × 50 PNG. An absent or false flag
produces a 12 × 15 texture; a true flag makes the requested size logical
and produces a 24 × 30 texture. Switching back restores the physical
size. Every form paints at the same 75 × 60 widget size. In addition, the
network case verifies two distinct cache variants rather than a refetch
on each reconfiguration. It uses the application's shared HTTP loader
and a deterministic test HTTP response, not the public Internet. The
asset case resolves the PNG through the selected asset bundle and the
file case reads it through the filesystem provider.

## Native and web file availability

The unchanged registration at `widgets/image_test.dart:2893` passed on
the reference Linux runner. The native file constructor is also shown
to mount and decode in Incular. The constructor rejects browser file
paths with guidance toward asset or network images, but this batch did
not run the browser branch of the upstream case or its native equivalent.

The native HTTP-loader convenience constructor is target gated to match its
native-only argument types. The web library now builds, and the linked
WebAssembly browser-history probe runs in Chromium. This does not claim
that native HTTP loading provides Flutter's web image transport.
