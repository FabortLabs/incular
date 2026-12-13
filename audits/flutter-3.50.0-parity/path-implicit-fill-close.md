# Open path fill and hit testing

Pinned Flutter 3.50.0 (ab2912035e) fills and hit-tests an open contour with
an implicit closing chord, but does not stroke that chord. The Incular
endpoint-arc probe isolated a real mismatch: the painted semicircle
contained (90, 65), while CPU containment rejected it. An open triangle
also needs the chord to accept interior taps and reject taps past the
opposite edge. These are authored probes, not new upstream registrations.

The CPU fill test now caches the implicit ray-crossing edges with each
unique outline. It handles each contour separately under nonzero or
even-odd winding and leaves the original commands, transforms, bounds,
and wgpu renderer unchanged. Closed paths allocate no extra edges.
The mounted custom ClipPath now accepts taps inside and on the tested
diagonal and rejects taps on either exterior side. A trailing move does
not create a region; opposite winding and doubled even-odd contours
cancel their interior.

A required wgpu Vulkan readback matches all 324 pixels of the open and
explicitly closed antialiased clips. A stroke on the open path leaves the
diagonal clear, while the explicitly closed stroke draws it. Four pinned
Flutter probes, 39 rendering tests, 41 mounted widget tests and nine wgpu
tests passed. The samples do not claim exact boundary handling for all
possible self-intersecting curves.
