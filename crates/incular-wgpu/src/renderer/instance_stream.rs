//! The known prefix of one instance buffer across submissions. Each
//! pass reserves its complete range even when little or none is written.

use std::ops::Range;

/// Update the shadow and return the absolute byte range to upload from it.
/// Passes are packed contiguously from zero. A later submission may split
/// the same stream into different passes; only the byte offset matters.
pub(super) fn update(known: &mut Vec<u8>, offset: usize, data: &mut Vec<u8>) -> Range<usize> {
    let dirty = instance_write_range(&known[offset..], data);
    if dirty.is_empty() {
        return 0..0;
    }
    if offset == 0 && data.len() >= known.len() {
        // The common single-pass case can take ownership without losing a tail.
        std::mem::swap(known, data);
        data.clear();
        return dirty;
    }
    // A short pass leaves the rest intact. Only copy the dirty span,
    // extending directly from the packed bytes without zero-filling.
    let split = dirty.end.min(known.len() - offset);
    known[offset + dirty.start..offset + split].copy_from_slice(&data[dirty.start..split]);
    known.extend_from_slice(&data[split..dirty.end]);
    offset + dirty.start..offset + dirty.end
}

/// One queue-write range spanning every changed word. Only the start of
/// the buffer is known: trimming can discard the rest of the shadow. If
/// the incoming stream extends beyond that prefix, write through its end.
fn instance_write_range(known: &[u8], data: &[u8]) -> Range<usize> {
    debug_assert!(known.len().is_multiple_of(4) && data.len().is_multiple_of(4));
    let shared = known.len().min(data.len());
    let mut start = 0;
    let mut end = data.len();
    // Compare large equal runs in blocks, narrowing to queue alignment
    // only at a mismatch. Dense edits need only check the two edges.
    for block in [16384, 1024, 64, 4] {
        while shared.min(end) - start >= block
            && known[start..start + block] == data[start..start + block]
        {
            start += block;
        }
        while end <= shared
            && end - start >= block
            && known[end - block..end] == data[end - block..end]
        {
            end -= block;
        }
    }
    start..end
}
