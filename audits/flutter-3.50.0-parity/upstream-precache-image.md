# Provider image precaching

The unchanged registrations from `widgets/image_test.dart:789,816,853,
2424,2482,2540` passed on the pinned Flutter runner. The public native
`precache_image` uses the same inherited configuration and size as a
mounted image. Completion means the first frame or the first failure,
not that the cache promises to retain decoded bytes.

- **789, 816:** A real decoded asset can be resolved synchronously
  without a second load. Additional frames do not finish the operation
  or release its lease twice; the first successful image is held
  through the next post-frame callback.
- **853:** Failure resolves the future and first detaches its observer,
  then calls the provided handler with the original typed error. The
  configured framework report is suppressed when that handler exists.
  The cold and already-failed paths are both covered; without a
  handler the framework reports once. The original stack metadata
  asserts a separate field that the native image stream does not
  transmit, so this is a compared mismatch for that diagnostic.
- **2424, 2482:** With zero retained capacity there is one live-only
  cache entry until the frame commits, then none. A second observer
  attached before post-frame cleanup keeps the same image and live
  cache entry; releasing that observer leaves only the normal retained
  entry when capacity permits.
- **2540:** Evicting while a bundle decode is pending removes the old
  key's active cache entry. The next precache starts new I/O; both
  futures settle, and only the replacement can remain in cache.
  Post-frame cleanup releases the last live observer.

The tests process the actual post-frame queue and record stream leases,
cache status, decode dimensions, and source request counts.
