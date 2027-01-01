//! DevTools picture attribution. Owner lookup is lazy, in retained render order.

use incular_core::fast_hash::FastHashMap;
use incular_devtools_protocol::DevWidgetId;
use incular_rendering::LayerId;

// Tiny requests avoid hashing entirely. Large requests first try a short
// linear prefix: early matches (including repeated references to the first
// picture) can finish without allocating an index at all.
const LINEAR_LIMIT: usize = 8;
const PREFIX_RENDERS: usize = 4;

pub(super) fn collect<T: Copy>(
    pictures: &[LayerId],
    mut renders: impl Iterator<Item = (Option<LayerId>, Option<LayerId>, T)>,
    mut owner: impl FnMut(T) -> Option<DevWidgetId>,
    mut probe: impl FnMut(),
) -> Vec<Option<DevWidgetId>> {
    if pictures.len() <= LINEAR_LIMIT {
        return linear(pictures, renders, owner, probe);
    }

    let mut owners = vec![None; pictures.len()];
    let mut found = vec![false; pictures.len()];
    let mut left = pictures.len();
    for _ in 0..PREFIX_RENDERS {
        if left == 0 {
            return owners;
        }
        let Some((picture, foreground, render)) = renders.next() else {
            return owners;
        };
        let mut value = None;
        for (index, requested) in pictures.iter().enumerate() {
            probe();
            if !found[index] && (picture == Some(*requested) || foreground == Some(*requested)) {
                found[index] = true;
                left -= 1;
                owners[index] = *value.get_or_insert_with(|| owner(render));
            }
        }
    }
    if left == 0 {
        return owners;
    }

    // Each key names the head of its output-position chain. A resolved
    // bucket is removed even when its first render has no mounted element.
    // Thus later owners cannot overwrite None, and duplicates are resolved
    // at the original positions without per-key vector allocations.
    let mut pending = FastHashMap::with_capacity_and_hasher(left, Default::default());
    let mut next = vec![usize::MAX; pictures.len()];
    for (index, &requested) in pictures.iter().enumerate() {
        if !found[index] {
            probe();
            if let Some(previous) = pending.insert(requested, index) {
                next[index] = previous;
            }
        }
    }
    drop(found);
    for (picture, foreground, render) in renders {
        let mut value = None;
        for layer in [picture, foreground].into_iter().flatten() {
            probe();
            if let Some(mut index) = pending.remove(&layer) {
                let resolved = *value.get_or_insert_with(|| owner(render));
                loop {
                    owners[index] = resolved;
                    index = next[index];
                    if index == usize::MAX {
                        break;
                    }
                }
            }
            if pending.is_empty() {
                return owners;
            }
        }
    }
    owners
}

// Same allocation and scan as the original small-request path.
fn linear<T: Copy>(
    pictures: &[LayerId],
    renders: impl Iterator<Item = (Option<LayerId>, Option<LayerId>, T)>,
    mut owner: impl FnMut(T) -> Option<DevWidgetId>,
    mut probe: impl FnMut(),
) -> Vec<Option<DevWidgetId>> {
    let mut owners = vec![None; pictures.len()];
    let mut found = vec![false; pictures.len()];
    let mut left = pictures.len();
    for (picture, foreground, render) in renders {
        if left == 0 {
            break;
        }
        for (index, requested) in pictures.iter().enumerate() {
            probe();
            if !found[index] && (picture == Some(*requested) || foreground == Some(*requested)) {
                found[index] = true;
                left -= 1;
                owners[index] = owner(render);
            }
        }
    }
    owners
}
