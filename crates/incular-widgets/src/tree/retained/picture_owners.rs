//! DevTools picture attribution. Owner lookup is lazy, in retained render order.

use incular_devtools_protocol::DevWidgetId;
use incular_rendering::LayerId;

pub(super) fn collect<T: Copy>(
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
