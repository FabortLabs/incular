# Clamping and bouncing at a mounted viewport boundary

All four unchanged cases in `widgets/clamp_overscrolls_test.dart`
passed on the pinned Flutter checkout and have mounted Incular
counterparts in `flutter350_clamp_overscrolls`.

Both fixtures use a 650-pixel column with top and bottom labels in a
600-pixel viewport. Actual touch drags at the two ends show bouncing
content beyond both boundaries. Clamping instead leaves the leading
label at y=0 and the trailing label at y=500, with position exactly
0 or 50, respectively.

An initial position of -400 or 800 has already reached 0 or 50 when
the first frame is published. An attached `jump_to` instead publishes
the requested out-of-range position in the next frame, then settles
at the respective boundary after a one-second frame interval. The
native tests assert actual label origins as well as controller pixels
for both programmatic cases. No implementation change was needed.
