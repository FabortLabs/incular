# Flutter restoration at the runtime frame boundary

Both original pinned Flutter cases in `services/restoration_test.dart`
passed. The native probes mount an Incular runtime, use its actual
scheduler, and capture and decode the binary messages sent through
the optional compatibility binding.

- :238: A scheduled frame defers the put until the post-frame callback.
  A write made at idle does not request a frame and an explicit flush
  sends immediately. The complete saved tree is compared after both
  writes. This strengthens an existing paired disposition.
- :279: Initial data does not mark replacement. Pushing an enabled
  generation synchronously publishes a distinct root and marks both it
  and the channel as replacing. Keeping the runtime idle does not clear
  the flag or request a frame; running an actual frame does clear it.
  Disabling restoration immediately withdraws the root and flag.

Two supplemental controls verify the send order when a previously
queued save was already flushed, and that a duplicate claim produces
an observable error rather than partial engine data. The failed pending
write can be retried explicitly once ownership is resolved. The binding
does not replace Incular's native application restoration or choose a
platform transport; it hands the binary payload to the embedder.

All four focused runtime controls, ten root-channel controls and
nineteen writable-bucket controls passed.
