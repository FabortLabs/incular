//! What a renderer draws from a display list, for paint assertions.
//!
//! Shared by the `incular-widgets` and `incular-runtime` tests (the latter
//! includes this file with `#[path]`).

use incular_core::{Offset, Rect};
use incular_rendering::{DisplayList, PaintCommand};

/// `list` as a renderer draws it: slots placed (`DisplayList::expanded`) and
/// rects, rounded rects and hard-edge rects that lie wholly outside the
/// active clip dropped. A scene records content around a moving slot's clip
/// so it can scroll in without recording again; this removes that margin.
/// Clips under a transform other than a translation are not tracked.
pub fn visible(list: &DisplayList) -> DisplayList {
    let expanded = list.expanded();
    // World offsets; `None` below a transform other than a translation.
    let mut offsets = vec![Some(Offset::ZERO)];
    // World-space clips; `None` where a clip cannot be placed exactly.
    let mut clips: Vec<Option<Rect>> = Vec::new();
    let mut out = DisplayList::new();
    for command in expanded.commands() {
        let offset = *offsets.last().unwrap();
        let place = |rect: Rect| {
            offset.map(|offset| Rect::from_origin_size(rect.origin + offset, rect.size))
        };
        let bounds = match command {
            PaintCommand::PushTransform { transform } => {
                offsets.push(
                    offset
                        .filter(|_| transform.is_translation())
                        .map(|offset| offset + transform.translation_offset()),
                );
                None
            }
            PaintCommand::PopTransform => {
                offsets.pop();
                None
            }
            PaintCommand::PushClip { rect } => {
                clips.push(place(*rect));
                None
            }
            PaintCommand::PushClipRRect { rrect, .. } => {
                clips.push(place(rrect.rect));
                None
            }
            PaintCommand::PushClipOval { .. } | PaintCommand::PushClipPath { .. } => {
                clips.push(None);
                None
            }
            PaintCommand::PopClip => {
                clips.pop();
                None
            }
            PaintCommand::Rect { rect, .. } | PaintCommand::HardEdgeRect { rect, .. } => {
                place(*rect)
            }
            PaintCommand::RRect { rrect, .. } => place(rrect.rect),
            _ => None,
        };
        let clip = clips.iter().rev().find_map(|clip| *clip);
        if let (Some(bounds), Some(clip)) = (bounds, clip)
            && !bounds.intersects(clip)
        {
            continue;
        }
        out.push(command.clone());
    }
    out
}
