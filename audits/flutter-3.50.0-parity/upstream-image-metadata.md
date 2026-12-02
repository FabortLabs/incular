# Decoded image size and one-pixel decode

The pinned `painting/image_info_test.dart:15` original passed.
Incular's public ImageHandle owns the decoded resource and logical
scale, so it now exposes size_bytes on that handle. It measures
decoded RGBA8 storage, not logical dimensions, encoded bytes, or
GPU allocations. The focused native checks match 800, 8,000, and
80,000 bytes, and cloning a handle preserves its reported size
without copying pixels. The cache accounting uses the same accessor.

Pinned `painting/image_decoder_test.dart:16` passed. The native
public decode path returns a transparent 1×1 RGBA8 image with four
bytes. An explicitly selected decoder receives the original bytes,
delegates to the same checked decoder, and sees exactly one call. A
separate cache control uses its own decoder, reuses the successful
frame on a hit, retries after eviction, and does not cache a rejected
image. A second cache using the same bytes keeps its own default result.

The original is a paired mismatch: Flutter calls an overridable global
PaintingBinding codec asynchronously, while Incular's synchronous
direct decoder and byte cache have an explicit decoder scope. No
global replacement of other applications' decoders is implied.
Eleven focused native checks passed.

Seventeen focused native public API and bundled cache tests passed.
