# Image frame-builder numbering and wrapper updates

Pinned Flutter originals `widgets/image_test.dart:1121,1154,1186`
passed. An asynchronous image builder starts with no frame and
reports frame zero with its synchronous flag false when the image
arrives. A builder with a ready first frame starts at zero with the
flag true and retains that flag when a second explicit animation
frame shares the same decoded pixels. Replacing the frame builder
changes the wrapper without remounting the image or resolving the
provider again.

The stream now counts decoded frame events rather than changes in
pixel identity. Explicit frame publication can reuse the same handle;
ordinary publication still deduplicates identical handles. Frames
coalesced into one redraw advance the index by the number of delivered
events. Chunks and errors do not advance it. A new consumer of a
ready stream starts with the latest available frame as its own zero,
including when a deferred follower attaches to a ready sequence.

The focused runtime, decoration and stream targets passed. The
follower count was also tested against a ready source that had
already published two frames before attachment.
