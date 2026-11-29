# Idle nested overlap resize

Both mounted fixtures keep the same body while a pinned outer strip
changes from 56 to 80 and back to 56 px. The inner header keeps its
56 px paint extent and gains the new paint origin on the very next
frame. A tap at y=70 changes target from inner to outer and back.
The native body element, controller attachment, and exact 400 px
scroll position remain unchanged.

The native probes caught two distinct failures. The reported inner
paint origin was 56 px, but the actual pinned child was placed at y=0
and did not receive the first tap. After fixing placement, resizing
the outer strip left the retained inner paint origin at 56 px for
the current frame. Pinned placement now preserves the producer's
paint-space origin. When an absorber publishes a changed value during
layout, only stale retained injector layouts are refreshed before paint
and hit testing. No extra layout pass runs when nothing publishes.

All 81 focused native checks passed. This authored probe does not
change the original registration coverage count.
